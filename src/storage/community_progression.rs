use anyhow::Result;
use sqlx::{Postgres, Transaction};

pub(crate) fn enabled() -> bool {
    std::env::var("NOCTIS_COMMUNITY_ENABLED")
        .is_ok_and(|value| matches!(value.as_str(), "true" | "1"))
}

pub(crate) fn enabled_for_guild(guild: &str) -> bool {
    enabled()
        && std::env::var("DISCORD_DEV_GUILD_ID")
            .ok()
            .is_none_or(|dev_guild| dev_guild == guild)
}

pub(crate) async fn boosted_amount(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    scope: &str,
    amount: i64,
) -> Result<i64> {
    let percent: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(multiplier_pct), 100)
         FROM noctis_xp_boost_windows
         WHERE guild_id = $1 AND enabled AND scope IN ($2, 'both')
            AND starts_at <= NOW() AND ends_at >= NOW()",
    )
    .bind(guild)
    .bind(scope)
    .fetch_one(&mut **tx)
    .await?;
    Ok(i64::try_from(i128::from(amount) * i128::from(percent) / 100).unwrap_or(i64::MAX))
}

pub(crate) async fn cubic_enabled<'a>(
    executor: impl sqlx::PgExecutor<'a>,
    guild: &str,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM guild_module_settings WHERE guild_id = $1 AND enabled
             AND module_id = 'progression' AND config->'noctis_xp_curve' = 'true'::JSONB)",
    )
    .bind(guild)
    .fetch_one(executor)
    .await?)
}

pub(crate) fn cubic_threshold(level: i32) -> i64 {
    i64::from(level.max(0)).saturating_pow(3)
}

pub(crate) fn cubic_level(xp: i64) -> i32 {
    let xp = xp.max(0);
    let approx = ((xp as f64).cbrt() + 0.000001).floor() as i32;
    if i128::from(approx).pow(3) > i128::from(xp) {
        approx - 1
    } else {
        approx
    }
}

pub(super) async fn record_text_award(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    user: &str,
    awarded: i64,
) -> Result<()> {
    // Programmatic stores can be used without the M-03 migrations. The normal
    // Discord startup checks for these tables before enabling the community worker.
    let ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('member_xp_details') IS NOT NULL AND to_regclass('member_xp_snapshots') IS NOT NULL",
    )
    .fetch_one(&mut **tx)
    .await?;
    if !ready {
        return Ok(());
    }

    sqlx::query(
        "INSERT INTO member_xp_details (guild_id, user_id, text_xp, message_count, level)
         VALUES ($1, $2, $3::BIGINT, 1, noctis_xp_level($3::BIGINT))
         ON CONFLICT (guild_id, user_id) DO UPDATE SET
             text_xp = LEAST(member_xp_details.text_xp::NUMERIC + EXCLUDED.text_xp, 9223372036854775807)::BIGINT,
             message_count = LEAST(member_xp_details.message_count::NUMERIC + 1, 9223372036854775807)::BIGINT,
             level = GREATEST(member_xp_details.level,
                 noctis_xp_level(LEAST(member_xp_details.text_xp::NUMERIC + member_xp_details.voice_xp
                             + EXCLUDED.text_xp, 9223372036854775807)::BIGINT)),
             updated_at = NOW()",
    )
    .bind(guild)
    .bind(user)
    .bind(awarded)
    .execute(&mut **tx)
    .await?;
    snapshot(tx, guild, &[user]).await
}

pub(crate) async fn snapshot(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    users: &[&str],
) -> Result<()> {
    sqlx::query(
        "INSERT INTO member_xp_snapshots
           (guild_id, user_id, snapshot_date, text_xp, voice_xp, level, message_count, voice_seconds)
         SELECT guild_id, user_id, (NOW() AT TIME ZONE 'UTC')::DATE,
                text_xp, voice_xp, level, message_count, voice_seconds
         FROM member_xp_details WHERE guild_id = $1 AND user_id = ANY($2)
         ON CONFLICT (guild_id, snapshot_date, user_id) DO UPDATE SET
             text_xp = EXCLUDED.text_xp, voice_xp = EXCLUDED.voice_xp, level = EXCLUDED.level,
             message_count = EXCLUDED.message_count, voice_seconds = EXCLUDED.voice_seconds",
    )
    .bind(guild)
    .bind(users)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
