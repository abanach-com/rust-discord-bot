use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sqlx::{Postgres, Transaction};

use crate::{datetime::Timestamp, session::SessionStore};

use super::{Storage, validate_snowflake};

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisArchiveReply {
    pub message_id: String,
    pub content: Option<String>,
}

impl Storage {
    /// Fetch one attachment for export to its authenticated author.
    /// The caller must handle the result as a private download, not inline content.
    pub async fn export_noctis_archive_attachment(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        guild_id: &str,
        attachment_id: &str,
    ) -> Result<Option<Vec<u8>>> {
        validate_snowflake("guild_id", guild_id)?;
        validate_snowflake("attachment_id", attachment_id)?;
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        validate_snowflake("author_user_id", &session.user.id)?;
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_scalar(
            "SELECT a.media_bytes FROM public.archived_attachments a
             JOIN public.archived_messages m ON m.guild_id = a.guild_id AND m.channel_id = a.channel_id
                 AND m.message_id = a.message_id AND m.author_user_id = a.author_user_id
             WHERE a.guild_id = $1 AND a.attachment_id = $2 AND a.author_user_id = $3
                 AND a.source_stored AND a.media_bytes IS NOT NULL
                 AND (a.expires_at IS NULL OR a.expires_at > NOW())
                 AND (m.expires_at IS NULL OR m.expires_at > NOW())",
        )
        .bind(guild_id)
        .bind(attachment_id)
        .bind(&session.user.id)
        .fetch_optional(store.pool())
        .await?)
    }

    /// An owner export may resolve a reply only when the viewer also owns the referenced message.
    /// Guild and channel scope come from the stored relationship.
    pub async fn export_noctis_archive_reply(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        guild_id: &str,
        message_id: &str,
    ) -> Result<Option<NoctisArchiveReply>> {
        validate_snowflake("guild_id", guild_id)?;
        validate_snowflake("message_id", message_id)?;
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        validate_snowflake("author_user_id", &session.user.id)?;
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_as(
            "SELECT original.message_id, original.content FROM public.archived_messages reply
             JOIN public.archived_messages original ON original.guild_id = reply.guild_id
                AND original.channel_id = reply.channel_id AND original.message_id = reply.reply_message_id
             WHERE reply.guild_id = $1 AND reply.message_id = $2
                AND reply.author_user_id = $3 AND original.author_user_id = $3
                AND (reply.expires_at IS NULL OR reply.expires_at > NOW())
                AND (original.expires_at IS NULL OR original.expires_at > NOW())",
        )
        .bind(guild_id)
        .bind(message_id)
        .bind(&session.user.id)
        .fetch_optional(store.pool())
        .await?)
    }

    /// Delete one bounded batch of due messages and attachments, using their original deadlines.
    /// The runtime retention worker can compose the same sweep with its transaction.
    pub async fn expire_noctis_guild_archive(&self, as_of: Timestamp, batch: i64) -> Result<bool> {
        ensure!(
            (1..=10_000).contains(&batch),
            "invalid archive retention batch size"
        );
        let Self::Postgres(store) = self else {
            return Ok(false);
        };
        let mut tx = store.pool().begin().await?;
        let backlog = sweep_noctis_guild_archive(&mut tx, as_of, batch).await?;
        tx.commit().await?;
        Ok(backlog)
    }
}

pub(crate) async fn sweep_noctis_guild_archive(
    tx: &mut Transaction<'_, Postgres>,
    as_of: Timestamp,
    batch: i64,
) -> Result<bool> {
    let mut backlog = false;
    for query in [
        "DELETE FROM public.archived_attachments WHERE (guild_id, attachment_id) IN (
             SELECT guild_id, attachment_id FROM public.archived_attachments
             WHERE expires_at <= $1 ORDER BY expires_at, guild_id, attachment_id LIMIT $2 FOR UPDATE
         )",
        "DELETE FROM public.archived_messages WHERE (guild_id, message_id) IN (
             SELECT guild_id, message_id FROM public.archived_messages
             WHERE expires_at <= $1 ORDER BY expires_at, guild_id, message_id LIMIT $2 FOR UPDATE
         )",
    ] {
        backlog |= sqlx::query(query)
            .bind(as_of)
            .bind(batch)
            .execute(&mut **tx)
            .await?
            .rows_affected()
            == batch as u64;
    }
    Ok(backlog)
}
