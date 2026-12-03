use anyhow::Result;
use sqlx::{Postgres, Transaction};

use crate::{
    datetime::Timestamp,
    scheduler::recurring::{RecurringKind, RunOutcome, run_due_kind},
};

use super::Storage;

impl Storage {
    /// Run one due snapshot through the same supervisor used by the bot.
    pub async fn run_due_noctis_xp_snapshot(&self, now: Timestamp) -> Result<bool> {
        let Self::Postgres(store) = self else {
            return Ok(false);
        };
        Ok(
            run_due_kind(store.pool(), RecurringKind::MemberXpSnapshot, now).await?
                == RunOutcome::Completed,
        )
    }

    /// The supervisor owns the transaction and commits the snapshot and schedule together.
    pub(crate) async fn write_noctis_xp_snapshot(
        tx: &mut Transaction<'_, Postgres>,
        now: Timestamp,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO public.member_xp_snapshots
                    (guild_id, user_id, snapshot_date, text_xp, voice_xp, level, message_count, voice_seconds)
             SELECT guild_id, user_id, ($1::timestamptz AT TIME ZONE 'UTC')::date,
                    text_xp, voice_xp, level, message_count, voice_seconds
             FROM public.member_xp_details
             ON CONFLICT (guild_id, snapshot_date, user_id) DO NOTHING",
        )
        .bind(now)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}
