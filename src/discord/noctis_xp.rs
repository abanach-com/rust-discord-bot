use std::collections::BTreeMap;

use anyhow::Result;
use serenity::all::{Context, GuildId};
use sqlx::PgPool;

pub(super) type Occupants = BTreeMap<String, Vec<String>>;

pub(super) async fn tick(ctx: &Context, pool: &PgPool, scope: Option<GuildId>) -> Result<()> {
    for guild in super::noctis_community::guilds(ctx, scope) {
        let guild_key = guild.to_string();
        let rate = voice_rate(pool, &guild_key).await?;
        let Some(rate) = rate.filter(|rate| *rate > 0) else {
            continue;
        };
        let occupants = occupants(ctx, guild);
        if occupants.is_empty() {
            continue;
        }
        match record_minute(pool, &guild_key, rate, &occupants).await {
            Ok(()) => {
                let users = occupants
                    .values()
                    .flatten()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                if let Err(error) = super::noctis_tiers::reconcile(ctx, pool, guild, &users).await {
                    tracing::warn!(guild_id = %guild, %error, "Noctis voice tier reconciliation failed");
                }
            }
            Err(error) => tracing::warn!(guild_id = %guild, %error, "Noctis voice XP tick failed"),
        }
    }
    Ok(())
}

pub(super) async fn voice_rate<'a>(
    executor: impl sqlx::PgExecutor<'a>,
    guild_key: &str,
) -> Result<Option<i64>> {
    let rate: Option<i64> = sqlx::query_scalar(
        "SELECT CASE WHEN config->>'voice_xp_per_minute' ~ '^[0-9]{1,5}$'
                         THEN LEAST((config->>'voice_xp_per_minute')::BIGINT, 10000)
                         ELSE 0 END
             FROM guild_module_settings
             WHERE guild_id = $1 AND module_id IN ('progression', 'levels') AND enabled
               AND config ? 'voice_xp_per_minute'
             ORDER BY (module_id = 'progression') DESC LIMIT 1",
    )
    .bind(guild_key)
    .fetch_optional(executor)
    .await?;
    Ok(rate)
}

fn occupants(ctx: &Context, guild_id: GuildId) -> Occupants {
    ctx.cache
        .guild(guild_id)
        .map_or_else(BTreeMap::new, |guild| live_occupants(&guild))
}

pub(super) fn live_occupants(guild: &serenity::all::Guild) -> Occupants {
    let afk = guild
        .afk_metadata
        .as_ref()
        .map(|settings| settings.afk_channel_id);
    let mut occupants = BTreeMap::<_, Vec<_>>::new();
    for state in guild.voice_states.values() {
        let Some(channel) = state.channel_id.filter(|id| Some(*id) != afk) else {
            continue;
        };
        let member = state
            .member
            .as_ref()
            .or_else(|| guild.members.get(&state.user_id));
        if member.is_some_and(|member| !member.user.bot) {
            occupants
                .entry(channel.to_string())
                .or_default()
                .push(state.user_id.to_string());
        }
    }
    occupants
}

fn pairs(occupants: &Occupants) -> (Vec<String>, Vec<String>) {
    let mut first = Vec::new();
    let mut second = Vec::new();
    for users in occupants.values() {
        let mut users = users.iter().collect::<Vec<_>>();
        users.sort_unstable();
        // M-03 stores both IDs as text and orders pairs with COLLATE "C".
        for (index, user) in users.iter().enumerate() {
            for other in &users[index + 1..] {
                first.push((*user).clone());
                second.push((*other).clone());
            }
        }
    }
    (first, second)
}

async fn record_minute(
    pool: &PgPool,
    guild_id: &str,
    rate: i64,
    occupants: &Occupants,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let native_xp =
        super::noctis_recurring::native_owns(&mut *tx, "voice_xp_tick", guild_id).await?;
    let native_affinity =
        super::noctis_recurring::native_owns(&mut *tx, "voice_affinity_tick", guild_id).await?;
    if !(native_xp || native_affinity) {
        return Ok(());
    }
    let claim = sqlx::query(
        "INSERT INTO module_kv (guild_id, module_id, key, value, updated_at)
         VALUES ($1, 'noctis_community', 'voice_minute', '{}'::JSONB, NOW())
         ON CONFLICT (guild_id, module_id, key) DO UPDATE SET updated_at = NOW()
         WHERE date_trunc('minute', module_kv.updated_at) < date_trunc('minute', NOW())",
    )
    .bind(guild_id)
    .execute(&mut *tx)
    .await?;
    if claim.rows_affected() == 0 {
        return Ok(());
    }

    if native_xp {
        apply_xp(&mut tx, guild_id, rate, occupants).await?;
    }
    if native_affinity {
        apply_affinity(&mut tx, guild_id, occupants).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn apply_xp(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    guild_id: &str,
    rate: i64,
    occupants: &Occupants,
) -> Result<()> {
    let rate =
        crate::storage::community_progression::boosted_amount(tx, guild_id, "voice", rate).await?;
    let mut users = occupants
        .values()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>();
    users.sort_unstable();
    let cubic = crate::storage::community_progression::cubic_enabled(&mut **tx, guild_id).await?;
    sqlx::query(
        "INSERT INTO member_progress (guild_id, user_id, xp, level)
         SELECT $1, user_id, $3::BIGINT,
             CASE WHEN $4::BOOLEAN THEN noctis_xp_level($3::BIGINT)
                  ELSE floor((sqrt($3::NUMERIC * 8 + 100) - 10) / 20)::INTEGER END
         FROM unnest($2::TEXT[]) AS member(user_id)
         ON CONFLICT (guild_id, user_id) DO UPDATE SET
             xp = LEAST(member_progress.xp::NUMERIC + EXCLUDED.xp, $5::BIGINT)::BIGINT,
             level = CASE WHEN $4::BOOLEAN THEN noctis_xp_level(LEAST(member_progress.xp::NUMERIC + EXCLUDED.xp, $5::BIGINT)::BIGINT)
                 ELSE floor((sqrt(
                 LEAST(member_progress.xp::NUMERIC + EXCLUDED.xp, $5::BIGINT) * 8
                 + 100) - 10) / 20)::INTEGER END,
             updated_at = NOW()",
    )
    .bind(guild_id)
    .bind(&users)
    .bind(rate)
    .bind(cubic)
    .bind(i64::MAX)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        "INSERT INTO member_xp_details (guild_id, user_id, voice_xp, voice_seconds, level)
         SELECT $1, user_id, $3::BIGINT, 60, noctis_xp_level($3::BIGINT)
         FROM unnest($2::TEXT[]) AS member(user_id)
         ON CONFLICT (guild_id, user_id) DO UPDATE SET
             voice_xp = LEAST(member_xp_details.voice_xp::NUMERIC + EXCLUDED.voice_xp, $4::BIGINT)::BIGINT,
             voice_seconds = LEAST(member_xp_details.voice_seconds::NUMERIC + 60, $4::BIGINT)::BIGINT,
             level = GREATEST(member_xp_details.level,
                 noctis_xp_level(LEAST(member_xp_details.text_xp::NUMERIC + member_xp_details.voice_xp
                             + EXCLUDED.voice_xp, $4::BIGINT)::BIGINT)),
             updated_at = NOW()",
    )
    .bind(guild_id)
    .bind(&users)
    .bind(rate)
    .bind(i64::MAX)
    .execute(&mut **tx)
    .await?;

    crate::storage::community_progression::snapshot(tx, guild_id, &users).await
}

pub(super) async fn apply_affinity(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    guild_id: &str,
    occupants: &Occupants,
) -> Result<()> {
    let (first, second) = pairs(occupants);
    sqlx::query(
        "INSERT INTO voice_affinity (guild_id, first_user_id, second_user_id, shared_seconds)
         SELECT $1, first_user_id, second_user_id, 60
         FROM unnest($2::TEXT[], $3::TEXT[]) AS pair(first_user_id, second_user_id)
         ON CONFLICT (guild_id, first_user_id, second_user_id) DO UPDATE SET
             shared_seconds = LEAST(voice_affinity.shared_seconds::NUMERIC + 60, $4::BIGINT)::BIGINT,
             updated_at = NOW()",
    )
    .bind(guild_id)
    .bind(&first)
    .bind(&second)
    .bind(i64::MAX)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_voice_tick_is_idempotent_and_updates_details_rank_and_snapshots() {
        let pool = super::super::noctis_community::test_pool().await;
        let guild = "5101";

        sqlx::query(
            "INSERT INTO noctis_xp_boost_windows
                (guild_id, legacy_id, name, scope, multiplier_pct, starts_at, ends_at)
             VALUES ($1, 1, 'Voice fixture', 'voice', 200, NOW() - INTERVAL '1 hour', NOW() + INTERVAL '1 hour'),
                    ($1, 2, 'Shared fixture', 'both', 150, NOW() - INTERVAL '1 hour', NOW() + INTERVAL '1 hour'),
                    ($1, 3, 'Expired fixture', 'both', 500, NOW() - INTERVAL '2 hours', NOW() - INTERVAL '1 hour')",
        ).bind(guild).execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            crate::storage::community_progression::boosted_amount(&mut tx, guild, "text", 20)
                .await
                .unwrap(),
            30
        );
        assert_eq!(
            crate::storage::community_progression::boosted_amount(&mut tx, guild, "voice", 20)
                .await
                .unwrap(),
            40
        );
        tx.commit().await.unwrap();

        let occupants = BTreeMap::from([
            ("11".into(), vec!["100".into(), "8".into()]),
            ("12".into(), vec!["92".into()]),
        ]);
        record_minute(&pool, guild, 100, &occupants).await.unwrap();
        record_minute(&pool, guild, 100, &occupants).await.unwrap();
        let rank: (i64, i32) = sqlx::query_as(
            "SELECT xp, level FROM member_progress WHERE guild_id = $1 AND user_id = '8'",
        )
        .bind(guild)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(rank, (200, 1));
        let snapshot: (i64, i64, i32) = sqlx::query_as(
            "SELECT voice_xp, voice_seconds, level FROM member_xp_snapshots
             WHERE guild_id = $1 AND user_id = '8'",
        )
        .bind(guild)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(snapshot, (200, 60, 5));
        let pairs: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT first_user_id, second_user_id, shared_seconds FROM voice_affinity WHERE guild_id = $1",
        )
        .bind(guild).fetch_all(&pool).await.unwrap();
        assert_eq!(pairs, [("100".into(), "8".into(), 60)]);
    }

    #[test]
    fn splits_pairs_by_channel_and_uses_target_schema_order() {
        let occupants = BTreeMap::from([
            ("1".into(), vec!["100".into(), "8".into(), "92".into()]),
            ("2".into(), vec!["99".into()]),
        ]);
        assert_eq!(
            pairs(&occupants),
            (
                vec!["100".to_owned(), "100".into(), "8".into()],
                vec!["8".to_owned(), "92".into(), "92".into()]
            )
        );
    }
}
