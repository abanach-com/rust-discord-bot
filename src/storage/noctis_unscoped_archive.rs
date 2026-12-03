use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::{
    datetime::Timestamp, integrations::credentials::CredentialCrypto, session::SessionStore,
};

use super::{Storage, validate_snowflake};

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisUnscopedMessage {
    pub message_id: String,
    pub content: String,
    pub created_at: Timestamp,
    pub edited_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
}

impl Storage {
    /// Export the signed-in author's own archived messages. This projection
    /// contains no guild, reply, channel or attachment references.
    pub async fn export_noctis_unscoped_archive(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        crypto: &CredentialCrypto,
    ) -> Result<Vec<NoctisUnscopedMessage>> {
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        let author = &session.user.id;
        validate_snowflake("user_id", author)?;
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        let mut connection = store.pool().acquire().await?;
        read_unscoped_archive(&mut connection, author, Some(crypto)).await
    }

    /// Retention worker hook. Expiry is derived from the source creation time.
    pub async fn expire_noctis_unscoped_archive(&self) -> Result<u64> {
        let Self::Postgres(store) = self else {
            return Ok(0);
        };
        Ok(sqlx::query(
            "DELETE FROM public.noctis_unscoped_archive WHERE message_id IN (
                 SELECT message_id FROM public.noctis_unscoped_archive WHERE expires_at <= NOW()
                 ORDER BY expires_at LIMIT 1000 FOR UPDATE SKIP LOCKED
             )",
        )
        .execute(store.pool())
        .await?
        .rows_affected())
    }
}

pub(super) async fn read_unscoped_archive(
    connection: &mut sqlx::PgConnection,
    author: &str,
    crypto: Option<&CredentialCrypto>,
) -> Result<Vec<NoctisUnscopedMessage>> {
    let mut messages: Vec<NoctisUnscopedMessage> = sqlx::query_as(
        "SELECT message_id, content, created_at, edited_at, deleted_at, expires_at
         FROM public.noctis_unscoped_archive
         WHERE author_user_id = $1 AND (expires_at IS NULL OR expires_at > NOW())
         ORDER BY created_at, message_id",
    )
    .bind(author)
    .fetch_all(connection)
    .await?;
    if messages.is_empty() {
        return Ok(messages);
    }
    let crypto = crypto.context("archive encryption keys are unavailable")?;
    for message in &mut messages {
        ensure!(
            CredentialCrypto::is_encrypted(&message.content),
            "invalid archive envelope"
        );
        message.content = crypto.decrypt_field(
            "global-archive-author",
            "noctis_unscoped_archive",
            &format!("{author}:{}", message.message_id),
            "content",
            &message.content,
        )?;
    }
    Ok(messages)
}
