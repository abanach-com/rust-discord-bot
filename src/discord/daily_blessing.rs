use anyhow::{Result, ensure};
use jiff::{Timestamp, civil::Time, tz::TimeZone};
use serenity::all::{ChannelType, Context, CreateAllowedMentions, CreateMessage, GuildId, UserId};
use sqlx::PgPool;

use super::noctis_community::{discord_channel, guilds, snowflake};

#[derive(sqlx::FromRow)]
struct Schedule {
    guild_id: String,
    channel_id: String,
    local_time: jiff_sqlx::Time,
    timezone: String,
}

fn due(now: Timestamp, time: Time, timezone: &str) -> Result<Option<String>> {
    let local = TimeZone::get(timezone)?.to_datetime(now);
    Ok((local.time() >= time).then(|| local.date().to_string()))
}

pub(super) async fn tick(ctx: &Context, pool: &PgPool, scope: Option<GuildId>) -> Result<()> {
    for guild in guilds(ctx, scope) {
        let mut takeover = pool.begin().await?;
        if !super::noctis_recurring::native_gate(
            &mut takeover,
            "daily_blessing",
            &guild.to_string(),
        )
        .await?
        {
            continue;
        }
        let config: Option<Schedule> = sqlx::query_as(
            "SELECT guild_id, channel_id, local_time, timezone
             FROM daily_blessing_config WHERE guild_id = $1 AND enabled AND channel_id IS NOT NULL
               AND settings->'use_global_catalog' IS DISTINCT FROM 'true'::JSONB",
        )
        .bind(guild.to_string())
        .fetch_optional(pool)
        .await?;

        if let Some(config) = config
            && let Err(error) = send_if_due(ctx, pool, &config, guild).await
        {
            tracing::warn!(guild_id = %guild, %error, "Daily Blessing failed");
        }
        takeover.commit().await?;
    }
    Ok(())
}

async fn send_if_due(
    ctx: &Context,
    pool: &PgPool,
    config: &Schedule,
    guild: GuildId,
) -> Result<()> {
    let Some(day) = due(
        Timestamp::now(),
        config.local_time.to_jiff(),
        &config.timezone,
    )?
    else {
        return Ok(());
    };

    let already_claimed: bool = sqlx::query_scalar(
        "SELECT COALESCE(settings->>'last_post_on' = $2, false)
         FROM daily_blessing_config WHERE guild_id = $1",
    )
    .bind(&config.guild_id)
    .bind(&day)
    .fetch_optional(pool)
    .await?
    .unwrap_or(true);
    if already_claimed {
        return Ok(());
    }

    let channel = discord_channel(ctx, &config.guild_id, &config.channel_id).await?;
    ensure!(
        matches!(channel.kind, ChannelType::Text | ChannelType::News),
        "Daily Blessing requires a text or announcement channel"
    );
    let (active_voice, known_members) = match ctx.cache.guild(guild) {
        Some(guild) => {
            let afk = guild
                .afk_metadata
                .as_ref()
                .map(|settings| settings.afk_channel_id);
            let active = guild
                .voice_states
                .values()
                .filter(|voice| voice.channel_id.is_some() && voice.channel_id != afk)
                .map(|voice| voice.user_id.to_string())
                .collect::<Vec<_>>();
            let members = guild
                .members
                .values()
                .filter(|member| !member.user.bot)
                .map(|member| member.user.id.to_string())
                .collect::<Vec<_>>();
            (active, members)
        }
        None => return Ok(()),
    };
    let recipient = choose_recipient(pool, &config.guild_id, &active_voice, &known_members).await?;
    let Some((id, body)): Option<(i64, String)> = sqlx::query_as(
        "SELECT m.legacy_id, m.body
         FROM daily_blessing_messages m
         LEFT JOIN daily_blessing_recipients r
           ON r.guild_id = m.guild_id AND r.message_id = m.legacy_id
         WHERE m.guild_id = $1 AND m.enabled
         GROUP BY m.legacy_id, m.body
         ORDER BY MAX(r.delivered_at) NULLS FIRST, random() LIMIT 1",
    )
    .bind(&config.guild_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(());
    };
    let mut mentions = CreateAllowedMentions::new();
    let mut message = body.chars().take(1850).collect::<String>();
    if let Some(recipient) = recipient.as_deref() {
        let user = UserId::new(snowflake(recipient)?);
        mentions = mentions.users([user]);
        message = format!("<@{user}>\n{message}");
    }
    ensure!(
        !message.trim().is_empty(),
        "Daily Blessing message is empty"
    );

    // Claim before Discord I/O. A timed-out send is ambiguous and must not replay all day.
    if !claim_day(pool, config, &day).await? {
        return Ok(());
    }
    channel
        .id
        .send_message(
            &ctx.http,
            CreateMessage::new()
                .content(message)
                .allowed_mentions(mentions),
        )
        .await?;

    if let Some(recipient) = recipient {
        sqlx::query(
            "INSERT INTO daily_blessing_recipients (guild_id, user_id, message_id, delivered_at)
             VALUES ($1, $2, $3, NOW())",
        )
        .bind(&config.guild_id)
        .bind(recipient)
        .bind(id)
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn claim_day(pool: &PgPool, config: &Schedule, day: &str) -> Result<bool> {
    let claimed = sqlx::query(
        "UPDATE daily_blessing_config
         SET settings = jsonb_set(settings, '{last_post_on}', to_jsonb($2::TEXT), true)
         WHERE guild_id = $1 AND enabled AND channel_id = $3 AND local_time = $4
            AND timezone = $5 AND COALESCE(settings->>'last_post_on', '') < $2
            AND settings->'use_global_catalog' IS DISTINCT FROM 'true'::JSONB",
    )
    .bind(&config.guild_id)
    .bind(day)
    .bind(&config.channel_id)
    .bind(config.local_time)
    .bind(&config.timezone)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(claimed == 1)
}

async fn choose_recipient(
    pool: &PgPool,
    guild_id: &str,
    active_voice: &[String],
    known_members: &[String],
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT candidate.user_id
         FROM unnest($2::TEXT[]) AS candidate(user_id)
         LEFT JOIN member_progress p
           ON p.guild_id = $1 AND p.user_id = candidate.user_id
         LEFT JOIN LATERAL (
             SELECT COUNT(*) AS times_blessed, MAX(delivered_at) AS last_blessed
             FROM daily_blessing_recipients
             WHERE guild_id = $1 AND user_id = candidate.user_id
         ) history ON true
         ORDER BY
           (candidate.user_id = ANY($3) OR
            COALESCE(p.last_xp_at >= NOW() - INTERVAL '30 days', false)) DESC,
           history.times_blessed, history.last_blessed NULLS FIRST,
           (candidate.user_id = ANY($3)) DESC,
           (p.last_xp_at >= NOW() - INTERVAL '30 minutes') DESC NULLS LAST,
           random()
         LIMIT 1",
    )
    .bind(guild_id)
    .bind(known_members)
    .bind(active_voice)
    .fetch_optional(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_blessing_prefers_a_live_recipient_and_claims_a_day_once() {
        let pool = super::super::noctis_community::test_pool().await;
        let guild = "5102";
        sqlx::query(
            "INSERT INTO daily_blessing_config (guild_id, channel_id, local_time, timezone)
             VALUES ($1, '12', '21:37', 'Europe/Warsaw')",
        )
        .bind(guild)
        .execute(&pool)
        .await
        .unwrap();
        let config: Schedule = sqlx::query_as(
            "SELECT guild_id, channel_id, local_time, timezone FROM daily_blessing_config WHERE guild_id = $1",
        ).bind(guild).fetch_one(&pool).await.unwrap();
        let members = vec!["10".to_owned(), "11".to_owned()];
        let in_voice = vec!["11".to_owned(), "12".to_owned()];
        assert_eq!(
            choose_recipient(&pool, guild, &in_voice, &members)
                .await
                .unwrap()
                .as_deref(),
            Some("11")
        );
        assert!(claim_day(&pool, &config, "2026-03-29").await.unwrap());
        assert!(!claim_day(&pool, &config, "2026-03-29").await.unwrap());
        assert!(claim_day(&pool, &config, "2026-03-30").await.unwrap());
        assert!(!claim_day(&pool, &config, "2026-03-29").await.unwrap());
    }

    #[test]
    fn uses_warsaw_civil_time_and_survives_dst_change() {
        let local_time = "21:37".parse().unwrap();
        let warsaw = "Europe/Warsaw";
        assert_eq!(
            due("2026-03-29T19:36:59Z".parse().unwrap(), local_time, warsaw).unwrap(),
            None
        );
        assert_eq!(
            due("2026-03-29T19:37:00Z".parse().unwrap(), local_time, warsaw)
                .unwrap()
                .as_deref(),
            Some("2026-03-29")
        );
        assert_eq!(
            due("2026-10-25T19:37:00Z".parse().unwrap(), local_time, warsaw).unwrap(),
            None
        );
        assert!(
            due("2026-10-25T20:37:00Z".parse().unwrap(), local_time, warsaw)
                .unwrap()
                .is_some()
        );
        assert!(due(Timestamp::now(), local_time, "invalid-timezone").is_err());
    }
}
