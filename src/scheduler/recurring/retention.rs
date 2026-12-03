use anyhow::{Result, ensure};
use sqlx::{Postgres, Transaction};

use crate::datetime::Timestamp;

const BACKLOG_DELAY: i64 = 3600;

#[derive(sqlx::FromRow)]
pub(super) struct RetentionPolicy {
    interval_seconds: Option<i32>,
    batch_size: Option<i32>,
    modmail_days: Option<i32>,
    automod_events_days: Option<i32>,
    voice_state_days: Option<i32>,
    error_history_days: Option<i32>,
    voice_affinity_days: Option<i32>,
    archived_attachments_days: Option<i32>,
}

impl RetentionPolicy {
    pub(super) async fn load(tx: &mut Transaction<'_, Postgres>) -> Result<Self> {
        Ok(sqlx::query_as(
            "SELECT interval_seconds, batch_size, modmail_days, automod_events_days,
                    voice_state_days, error_history_days, voice_affinity_days, archived_attachments_days
             FROM public.noctis_recurring_schedules WHERE job_kind = 'data_retention'",
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    pub(super) fn validate(&self) -> Result<()> {
        // These targets need explicit attribution or a deletion adapter.
        // Gateway events and terminal legacy schedules were excluded from import.
        let unresolved: Vec<_> = [
            ("modmail_days", self.modmail_days),
            ("automod_events_days", self.automod_events_days),
            ("voice_state_days", self.voice_state_days),
            ("error_history_days", self.error_history_days),
            ("voice_affinity_days", self.voice_affinity_days),
            ("archived_attachments_days", self.archived_attachments_days),
        ]
        .into_iter()
        .filter_map(|(field, days)| (days.unwrap_or(0) > 0).then_some(field))
        .collect();
        ensure!(
            unresolved.is_empty(),
            "retention requires deletion contracts for {}",
            unresolved.join(", ")
        );
        Ok(())
    }

    pub(super) async fn sweep(
        self,
        tx: &mut Transaction<'_, Postgres>,
        now: Timestamp,
    ) -> Result<i64> {
        let batch = i64::from(self.batch_size.unwrap_or(500).clamp(1, 10_000));
        // Replay materializes the source deadlines. The imported archive query
        // does not tag guild messages, so M-05 retains ownership of that table.
        let mut backlog = false;
        for query in [
            "DELETE FROM public.noctis_unscoped_archive
             WHERE message_id IN (
                 SELECT message_id FROM public.noctis_unscoped_archive WHERE expires_at <= $1
                 ORDER BY expires_at, message_id LIMIT $2 FOR UPDATE
             )",
            "DELETE FROM public.noctis_guild_message_cache
             WHERE (guild_id, channel_id, message_id) IN (
                 SELECT guild_id, channel_id, message_id FROM public.noctis_guild_message_cache
                 WHERE expires_at <= $1 ORDER BY expires_at, guild_id, channel_id, message_id
                 LIMIT $2 FOR UPDATE
             )",
            "DELETE FROM public.dashboard_sessions
             WHERE session_hash IN (
                 SELECT session_hash FROM public.dashboard_sessions WHERE expires_at <= $1
                 ORDER BY expires_at, session_hash LIMIT $2 FOR UPDATE
             )",
        ] {
            let deleted = sqlx::query(query)
                .bind(now)
                .bind(batch)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            // A full batch may leave more eligible rows. Bound the next pass.
            backlog |= deleted == batch as u64;
        }
        Ok(if backlog {
            BACKLOG_DELAY
        } else {
            i64::from(self.interval_seconds.unwrap_or(86_400)).max(BACKLOG_DELAY)
        })
    }
}
