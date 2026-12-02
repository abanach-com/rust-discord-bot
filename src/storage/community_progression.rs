use anyhow::Result;
use sqlx::{Postgres, Transaction};

pub(crate) fn enabled() -> bool {
    std::env::var("NOCTIS_COMMUNITY_ENABLED")
        .is_ok_and(|value| matches!(value.as_str(), "true" | "1"))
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
         VALUES ($1, $2, $3::BIGINT, 1, floor(cbrt($3::BIGINT::DOUBLE PRECISION) + 0.000001)::INTEGER)
         ON CONFLICT (guild_id, user_id) DO UPDATE SET
             text_xp = LEAST(member_xp_details.text_xp::NUMERIC + EXCLUDED.text_xp, 9223372036854775807)::BIGINT,
             message_count = LEAST(member_xp_details.message_count::NUMERIC + 1, 9223372036854775807)::BIGINT,
             level = GREATEST(member_xp_details.level,
                 floor(cbrt((member_xp_details.text_xp::NUMERIC + member_xp_details.voice_xp
                             + EXCLUDED.text_xp)::DOUBLE PRECISION) + 0.000001)::INTEGER),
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
