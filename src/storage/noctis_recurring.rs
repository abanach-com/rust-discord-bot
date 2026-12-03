use anyhow::Result;

use crate::datetime::Timestamp;

use super::Storage;

impl Storage {
    /// Run the imported XP snapshot only after the cutover operator activates it.
    /// PostgreSQL commits both the snapshot and schedule advancement or neither.
    pub async fn run_due_noctis_xp_snapshot(&self, now: Timestamp) -> Result<bool> {
        let Self::Postgres(store) = self else {
            return Ok(false);
        };
        let mut tx = store.pool().begin().await?;
        let due: Option<bool> = sqlx::query_scalar(
            "SELECT TRUE FROM public.noctis_recurring_runtime
             WHERE job_kind = 'member_xp_snapshot' AND next_run_at <= $1
             FOR UPDATE",
        )
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?;
        if due.is_none() {
            return Ok(false);
        }

        sqlx::query(
            "INSERT INTO public.member_xp_snapshots
                    (guild_id, user_id, snapshot_date, text_xp, voice_xp, level, message_count, voice_seconds)
             SELECT guild_id, user_id, ($1::timestamptz AT TIME ZONE 'UTC')::date,
                    text_xp, voice_xp, level, message_count, voice_seconds
             FROM public.member_xp_details
             ON CONFLICT (guild_id, snapshot_date, user_id) DO NOTHING",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE public.noctis_recurring_runtime
             SET next_run_at = $1::timestamptz + interval '86400 seconds',
                 completed_runs = completed_runs + 1
             WHERE job_kind = 'member_xp_snapshot'",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }
}
