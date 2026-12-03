use anyhow::{Context as _, Result, ensure};
use jiff::{civil::Date, tz::TimeZone};
use serenity::all::{
    ChannelType, CreateAllowedMentions, CreateEmbed, CreateEmbedFooter, CreateMessage, Http,
    Message, MessageId, Nonce, UserId,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::datetime::Timestamp;

use super::{CommunityDiscord, noctis_xp, snowflake};

#[derive(Debug, Eq, PartialEq)]
pub enum BlessingOutcome {
    Complete { next_run_at: Timestamp },
    NeedsReconciliation,
}

#[derive(sqlx::FromRow)]
struct Schedule {
    guild_id: String,
    channel_id: String,
    local_time: jiff_sqlx::Time,
    timezone: String,
}

#[derive(sqlx::FromRow)]
struct Pending {
    guild_id: String,
    channel_id: String,
    receipt_key: Uuid,
    bot_user_id: Option<String>,
}

fn calendar(config: &Schedule, now: Timestamp) -> Result<(Date, Timestamp, Timestamp)> {
    let tz = TimeZone::get(&config.timezone)?;
    let today = tz.to_datetime(now.to_jiff()).date();
    let at = |day: Date| -> Result<Timestamp> {
        let local = day.to_datetime(config.local_time.to_jiff());
        let timestamp = tz.to_ambiguous_timestamp(local).compatible()?;
        Ok(Timestamp::from_second(timestamp.as_second())?)
    };
    Ok((today, at(today)?, at(today.tomorrow()?)?))
}

async fn pending(pool: &PgPool) -> Result<Option<Pending>> {
    Ok(sqlx::query_as(
        "SELECT guild_id, channel_id, receipt_key, bot_user_id FROM noctis_blessing_pending_delivery WHERE sent_at IS NULL",
    )
    .fetch_optional(pool)
    .await?)
}

async fn prior_outcome<'a>(
    db: impl sqlx::PgExecutor<'a>,
    guild: &str,
    due_at: Timestamp,
) -> Result<Option<BlessingOutcome>> {
    let state: Option<(Option<Timestamp>, Timestamp)> = sqlx::query_as(
        "SELECT sent_at, next_run_at FROM noctis_blessing_pending_delivery
         WHERE sent_at IS NULL OR (scheduled_for = $1 AND guild_id = $2)",
    )
    .bind(due_at)
    .bind(guild)
    .fetch_optional(db)
    .await?;
    Ok(state.map(|(sent_at, next_run_at)| match sent_at {
        None => BlessingOutcome::NeedsReconciliation,
        Some(_) => BlessingOutcome::Complete { next_run_at },
    }))
}

pub(super) async fn run(
    discord: &CommunityDiscord<'_>,
    pool: &PgPool,
    guild: &str,
    due_at: Timestamp,
    now: Timestamp,
) -> Result<BlessingOutcome> {
    ensure!(due_at <= now, "Daily Blessing occurrence is not due");
    if let Some(outcome) = prior_outcome(pool, guild, due_at).await? {
        return Ok(outcome);
    }
    let config = sqlx::query_as::<_, Schedule>(
        "SELECT guild_id, channel_id, local_time, timezone FROM daily_blessing_config
         WHERE guild_id = $1 AND enabled AND channel_id IS NOT NULL
           AND settings->'use_global_catalog' = 'true'",
    )
    .bind(guild)
    .fetch_optional(pool)
    .await?
    .context("enable the global Daily Blessing catalog in the assigned guild")?;
    let config = &config;
    let (day, today_at, tomorrow_at) = calendar(config, now)?;
    if now < today_at {
        return Ok(BlessingOutcome::Complete {
            next_run_at: today_at,
        });
    }
    let completed = BlessingOutcome::Complete {
        next_run_at: tomorrow_at,
    };

    let already_delivered: bool = sqlx::query_scalar(
        "SELECT COALESCE(settings->>'last_post_on', '') >= $2 FROM daily_blessing_config
         WHERE guild_id = $1",
    )
    .bind(&config.guild_id)
    .bind(day.to_string())
    .fetch_one(pool)
    .await?;
    if already_delivered {
        return Ok(completed);
    }
    discord.ensure_ready().await?;
    let channel = discord
        .channel(&config.guild_id, &config.channel_id)
        .await?;
    ensure!(
        matches!(channel.kind, ChannelType::Text | ChannelType::News),
        "Daily Blessing requires a text or announcement channel"
    );
    let (active, members) = {
        let live = discord
            .cache
            .guild(channel.guild_id)
            .context("Daily Blessing guild is unavailable")?;
        let active = noctis_xp::live_occupants(&live)
            .into_values()
            .flatten()
            .collect::<Vec<_>>();
        let mut members = live
            .members
            .values()
            .filter(|member| !member.user.bot)
            .map(|member| member.user.id.to_string())
            .collect::<Vec<_>>();
        members.extend(active.iter().cloned());
        members.sort_unstable();
        members.dedup();
        (active, members)
    };

    let bot_id = discord.cache.current_user().id;
    let occurrence = Occurrence {
        bot_id,
        due_at,
        day,
        now,
        next_run_at: tomorrow_at,
    };
    dispatch(
        pool,
        config,
        &occurrence,
        &members,
        &active,
        |message, key| async move {
            let receipt = channel.id.send_message(discord.http, message).await.ok()?;
            verify_receipt(bot_id, &receipt, &config.channel_id, key).ok()?;
            Timestamp::from_second(receipt.timestamp.unix_timestamp()).ok()
        },
    )
    .await
}

async fn dispatch(
    pool: &PgPool,
    config: &Schedule,
    occurrence: &Occurrence,
    members: &[String],
    active: &[String],
    send: impl AsyncFnOnce(CreateMessage, Uuid) -> Option<Timestamp>,
) -> Result<BlessingOutcome> {
    let (body, recipient, key) = match prepare(pool, config, occurrence, members, active).await? {
        Prepared::Send {
            body,
            recipient,
            key,
        } => (body, recipient, key),
        Prepared::Existing(outcome) => return Ok(outcome),
        Prepared::NoPost => {
            return Ok(BlessingOutcome::Complete {
                next_run_at: occurrence.next_run_at,
            });
        }
    };
    let message = build_message(body, recipient.as_deref(), key)?;
    // The reservation is already durable. A timeout or process exit cannot
    // cause a second send, even after Discord's nonce window expires.
    let Some(sent_at) = send(message, key).await else {
        return Ok(BlessingOutcome::NeedsReconciliation);
    };
    finalize(pool, key, sent_at).await?;
    Ok(BlessingOutcome::Complete {
        next_run_at: occurrence.next_run_at,
    })
}

#[derive(Debug)]
enum Prepared {
    NoPost,
    Send {
        body: String,
        recipient: Option<String>,
        key: Uuid,
    },
    Existing(BlessingOutcome),
}

struct Occurrence {
    bot_id: UserId,
    due_at: Timestamp,
    day: Date,
    now: Timestamp,
    next_run_at: Timestamp,
}

async fn prepare(
    pool: &PgPool,
    config: &Schedule,
    occurrence: &Occurrence,
    members: &[String],
    active: &[String],
) -> Result<Prepared> {
    let mut tx = pool.begin().await?;
    let valid: Option<bool> = sqlx::query_scalar(
        "SELECT TRUE FROM daily_blessing_config
         WHERE guild_id = $1 AND enabled AND channel_id = $2 AND local_time = $3
           AND timezone = $4 AND settings->'use_global_catalog' = 'true'
           AND COALESCE(settings->>'last_post_on', '') < $5
         FOR UPDATE",
    )
    .bind(&config.guild_id)
    .bind(&config.channel_id)
    .bind(config.local_time)
    .bind(&config.timezone)
    .bind(occurrence.day.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    if valid.is_none() {
        return Ok(Prepared::NoPost);
    }
    if let Some(outcome) = prior_outcome(&mut *tx, &config.guild_id, occurrence.due_at).await? {
        return Ok(Prepared::Existing(outcome));
    }
    let item: Option<(String, String)> = sqlx::query_as(
        "SELECT legacy_id::TEXT, body FROM noctis_global_blessing_messages
         WHERE enabled AND BTRIM(body) <> ''
         ORDER BY last_sent_at NULLS FIRST, legacy_id LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, body)) = item else {
        return Ok(Prepared::NoPost);
    };
    let recipient =
        choose_recipient(&mut tx, &config.guild_id, occurrence.now, members, active).await?;
    let key = Uuid::new_v4();
    let claim = sqlx::query(
        "INSERT INTO noctis_blessing_pending_delivery
            (guild_id, channel_id, scheduled_for, civil_day, catalog_id,
             recipient_id, receipt_key, next_run_at, bot_user_id)
         VALUES ($1, $2, $3, $4, $5::TEXT::NUMERIC, $6, $7, $8, $9)
         ON CONFLICT (singleton) DO UPDATE SET
             guild_id = EXCLUDED.guild_id, channel_id = EXCLUDED.channel_id,
             scheduled_for = EXCLUDED.scheduled_for, civil_day = EXCLUDED.civil_day,
             catalog_id = EXCLUDED.catalog_id, recipient_id = EXCLUDED.recipient_id,
             receipt_key = EXCLUDED.receipt_key, next_run_at = EXCLUDED.next_run_at,
             bot_user_id = EXCLUDED.bot_user_id, sent_at = NULL, created_at = NOW()
         WHERE noctis_blessing_pending_delivery.sent_at IS NOT NULL
           AND noctis_blessing_pending_delivery.scheduled_for < EXCLUDED.scheduled_for",
    )
    .bind(&config.guild_id)
    .bind(&config.channel_id)
    .bind(occurrence.due_at)
    .bind(jiff_sqlx::Date::from(occurrence.day))
    .bind(id)
    .bind(&recipient)
    .bind(key)
    .bind(occurrence.next_run_at)
    .bind(occurrence.bot_id.to_string())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if claim.rows_affected() == 0 {
        let outcome = prior_outcome(pool, &config.guild_id, occurrence.due_at)
            .await?
            .context("Daily Blessing reservation belongs to a later occurrence")?;
        return Ok(Prepared::Existing(outcome));
    }
    Ok(Prepared::Send {
        body,
        recipient,
        key,
    })
}

async fn choose_recipient(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    now: Timestamp,
    members: &[String],
    active: &[String],
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT candidate.user_id FROM unnest($2::TEXT[]) AS candidate(user_id)
         LEFT JOIN guild_roster_members roster
           ON roster.guild_id = $1 AND roster.user_id = candidate.user_id
         LEFT JOIN member_progress p
           ON p.guild_id = $1 AND p.user_id = candidate.user_id
         LEFT JOIN noctis_global_blessing_recipients r ON r.user_id = candidate.user_id
         ORDER BY (candidate.user_id = ANY($3) OR
                    COALESCE(GREATEST(roster.last_seen_at, p.last_xp_at) >= $4::TIMESTAMPTZ - INTERVAL '30 days', FALSE)) DESC,
                  COALESCE(r.times_blessed, 0), r.last_blessed_at NULLS FIRST,
                  (candidate.user_id = ANY($3)) DESC,
                  (GREATEST(roster.last_seen_at, p.last_xp_at) >= $4::TIMESTAMPTZ - INTERVAL '30 minutes') DESC NULLS LAST,
                  random() LIMIT 1",
    )
    .bind(guild).bind(members).bind(active).bind(now)
    .fetch_optional(&mut **tx).await?)
}

fn footer(key: Uuid) -> String {
    format!("Daily Blessing · {}", key.simple())
}

fn build_message(body: String, recipient: Option<&str>, key: Uuid) -> Result<CreateMessage> {
    let mut mentions = CreateAllowedMentions::new();
    let content = match recipient {
        Some(id) => {
            let user = UserId::new(snowflake(id)?);
            mentions = mentions.users([user]);
            format!("<@{user}>\n{body}")
        }
        None => body,
    };
    Ok(CreateMessage::new()
        .content(content)
        .allowed_mentions(mentions)
        .embed(CreateEmbed::new().footer(CreateEmbedFooter::new(footer(key))))
        .nonce(Nonce::String(key.simple().to_string()[..25].to_owned()))
        .enforce_nonce(true))
}

fn verify_receipt(bot_id: UserId, message: &Message, channel: &str, key: Uuid) -> Result<()> {
    ensure!(
        message.channel_id.get() == snowflake(channel)?
            && message.author.id == bot_id
            && message
                .embeds
                .iter()
                .filter_map(|embed| embed.footer.as_ref())
                .any(|value| value.text == footer(key)),
        "Discord message does not match the reserved Daily Blessing delivery"
    );
    Ok(())
}

/// Settle an ambiguous send only with a message from the recorded channel
/// and active bot, containing this reservation's unique receipt key.
pub async fn reconcile_blessing(
    discord: &CommunityDiscord<'_>,
    pool: &PgPool,
    message_id: MessageId,
) -> Result<bool> {
    let Some(delivery) = pending(pool).await? else {
        return Ok(false);
    };
    discord.ensure_ready().await?;
    let channel = discord
        .channel(&delivery.guild_id, &delivery.channel_id)
        .await?;
    let message = channel.id.message(discord.http, message_id).await?;
    let bot = discord.cache.current_user().id;
    ensure!(
        delivery.bot_user_id.as_deref() == Some(&bot.to_string()),
        "this application did not reserve the delivery"
    );
    ensure!(message.id == message_id, "unexpected Discord message ID");
    verify_receipt(bot, &message, &delivery.channel_id, delivery.receipt_key)?;
    let sent_at = Timestamp::from_second(message.timestamp.unix_timestamp())?;
    finalize(pool, delivery.receipt_key, sent_at).await
}

pub(crate) async fn confirm_blessing(
    tx: &mut Transaction<'_, Postgres>,
    http: &Http,
    guild: &str,
    due_at: Timestamp,
    message_id: MessageId,
) -> Result<Timestamp> {
    let (channel, key, next_run_at, origin_bot): (String, Uuid, Timestamp, Option<String>) = sqlx::query_as(
        "SELECT channel_id, receipt_key, next_run_at, bot_user_id FROM noctis_blessing_pending_delivery
         WHERE guild_id = $1 AND scheduled_for = $2 AND sent_at IS NULL FOR UPDATE",
    )
    .bind(guild)
    .bind(due_at)
    .fetch_optional(&mut **tx)
    .await?
    .context("no unresolved Blessing receipt for this guild and occurrence")?;
    let channel = super::verified_channel(http, guild, &channel).await?;
    let bot = http.get_current_user().await?;
    ensure!(
        origin_bot.as_deref() == Some(&bot.id.to_string()),
        "this application did not reserve the delivery"
    );
    let message = channel.id.message(http, message_id).await?;
    ensure!(message.id == message_id, "unexpected Discord message ID");
    verify_receipt(bot.id, &message, &channel.id.to_string(), key)?;
    let sent_at = Timestamp::from_second(message.timestamp.unix_timestamp())?;
    ensure!(
        finalize_in(tx, key, sent_at).await?,
        "Blessing receipt already settled"
    );
    Ok(next_run_at)
}

async fn finalize(pool: &PgPool, key: Uuid, at: Timestamp) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let settled = finalize_in(&mut tx, key, at).await?;
    tx.commit().await?;
    Ok(settled)
}

async fn finalize_in(tx: &mut Transaction<'_, Postgres>, key: Uuid, at: Timestamp) -> Result<bool> {
    let info: Option<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT guild_id, civil_day::TEXT, catalog_id::TEXT, recipient_id
         FROM noctis_blessing_pending_delivery WHERE receipt_key = $1 AND sent_at IS NULL
         FOR UPDATE",
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((guild, day, catalog, recipient)) = info else {
        return Ok(false);
    };
    sqlx::query(
        "UPDATE noctis_global_blessing_messages SET
            times_sent = LEAST(times_sent::NUMERIC + 1, $3::BIGINT)::BIGINT,
            last_sent_at = GREATEST(last_sent_at, $2)
         WHERE legacy_id = $1::TEXT::NUMERIC",
    )
    .bind(catalog)
    .bind(at)
    .bind(i64::MAX)
    .execute(&mut **tx)
    .await?;
    if let Some(user) = recipient {
        sqlx::query(
            "INSERT INTO noctis_global_blessing_recipients(user_id, times_blessed, last_blessed_at)
             VALUES ($1, 1, $2)
             ON CONFLICT (user_id) DO UPDATE SET
                 times_blessed = LEAST(noctis_global_blessing_recipients.times_blessed::NUMERIC + 1, $3::BIGINT)::BIGINT,
                 last_blessed_at = GREATEST(noctis_global_blessing_recipients.last_blessed_at, $2)",
        )
        .bind(user).bind(at).bind(i64::MAX).execute(&mut **tx).await?;
    }
    sqlx::query(
        "UPDATE daily_blessing_config SET settings = jsonb_set(settings, '{last_post_on}', to_jsonb($2::TEXT))
         WHERE guild_id = $1 AND COALESCE(settings->>'last_post_on', '') < $2",
    )
    .bind(guild).bind(day).execute(&mut **tx).await?;
    sqlx::query("UPDATE noctis_blessing_pending_delivery SET sent_at = $2, recipient_id = NULL WHERE receipt_key = $1")
        .bind(key).bind(at).execute(&mut **tx).await?;
    Ok(true)
}

#[cfg(test)]
mod tests;
