use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sqlx::AssertSqlSafe;

use crate::{integrations::credentials::CredentialCrypto, session::SessionStore};

use super::{NoctisUserData, Storage, noctis::privacy_rules, validate_snowflake};

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisGlobalPobBuild {
    pub id: String,
    pub title: String,
    pub game: String,
    pub build_code: String,
    pub notes: String,
    pub visibility: String,
    pub updated_at: crate::datetime::Timestamp,
}

impl Storage {
    /// Resolve a global PoB link. Possession of a link never grants access to a private build.
    pub async fn read_public_noctis_pob_build(
        &self,
        share_token: &str,
    ) -> Result<Option<NoctisGlobalPobBuild>> {
        ensure!(
            share_token.len() == 32
                && share_token
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
            "invalid PoB share identifier"
        );
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_as(
            "SELECT legacy_id::text AS id, title, game, build_code, notes, visibility, updated_at
               FROM public.noctis_global_pob_builds
              WHERE share_fingerprint = encode(sha256(convert_to('noctis-pob-share-v1:' || $1, 'UTF8')), 'hex')
                AND visibility = 'public'",
        )
        .bind(share_token)
        .fetch_optional(store.pool())
        .await?)
    }

    /// Read a globally owned PoB build using a current Discord dashboard session.
    pub async fn read_owned_noctis_pob_build(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        build_id: u64,
    ) -> Result<Option<NoctisGlobalPobBuild>> {
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        let owner = &session.user.id;
        validate_snowflake("user_id", owner)?;
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_as(
            "SELECT legacy_id::text AS id, title, game, build_code, notes, visibility, updated_at
               FROM public.noctis_global_pob_builds
              WHERE legacy_id = $1::text::numeric AND user_id = $2",
        )
        .bind(build_id.to_string())
        .bind(owner)
        .fetch_optional(store.pool())
        .await?)
    }

    /// Restore the stable share link to its owner. The envelope is bound to the account and build.
    pub async fn restore_noctis_pob_share_token(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        build_id: u64,
        crypto: &CredentialCrypto,
    ) -> Result<Option<String>> {
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        let owner = &session.user.id;
        validate_snowflake("user_id", owner)?;
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        let encrypted: Option<String> = sqlx::query_scalar(
            "SELECT share_token FROM public.noctis_global_pob_builds
               WHERE legacy_id = $1::text::numeric AND user_id = $2",
        )
        .bind(build_id.to_string())
        .bind(owner)
        .fetch_optional(store.pool())
        .await?;
        encrypted
            .map(|value| {
                ensure!(
                    CredentialCrypto::is_encrypted(&value),
                    "invalid PoB share envelope"
                );
                crypto.decrypt_field(
                    "global-pob-account",
                    "noctis_global_pob_builds",
                    &format!("{owner}:{build_id}"),
                    "share_token",
                    &value,
                )
            })
            .transpose()
    }

    /// Export the existing registry projections, including archived-message metadata.
    pub async fn export_noctis_global_user_data(
        &self,
        sessions: &SessionStore,
        session_id: &str,
    ) -> Result<NoctisUserData> {
        self.export_global_user(sessions, session_id, false).await
    }

    /// The account download includes the author's archived text in the same snapshot.
    pub async fn export_noctis_global_account(
        &self,
        sessions: &SessionStore,
        session_id: &str,
    ) -> Result<NoctisUserData> {
        self.export_global_user(sessions, session_id, true).await
    }

    async fn export_global_user(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        include_archive_text: bool,
    ) -> Result<NoctisUserData> {
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        let user_id = &session.user.id;
        validate_snowflake("user_id", user_id)?;
        let mut export = NoctisUserData::new();
        let Self::Postgres(store) = self else {
            export.extend(privacy_rules(true).map(|(table, _)| (table, Vec::new())));
            return Ok(export);
        };
        let mut tx = store.pool().begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        for (table, rule) in privacy_rules(true) {
            if include_archive_text && table == "noctis_unscoped_archive" {
                let messages = super::noctis_unscoped_archive::read_unscoped_archive(
                    &mut tx,
                    user_id,
                    store.credential_crypto().map(AsRef::as_ref),
                )
                .await?;
                export.insert(
                    table,
                    messages
                        .into_iter()
                        .map(serde_json::to_value)
                        .collect::<Result<_, _>>()?,
                );
                continue;
            }
            let columns = rule.export_fields.join(", ");
            let subjects = match table {
                // A fork can keep private ownership independently from its origin.
                "noctis_global_pob_builds" => "user_id = $1".to_owned(),
                "noctis_global_pob_versions" => {
                    "EXISTS (SELECT 1 FROM public.noctis_global_pob_builds AS b
                         WHERE b.legacy_id = build_id
                           AND (b.user_id = $1 OR (b.visibility = 'public' AND author_id = $1)))"
                        .to_owned()
                }
                "noctis_unscoped_archive" => {
                    "author_user_id = $1 AND (expires_at IS NULL OR expires_at > NOW())".to_owned()
                }
                _ => rule
                    .delete_fields
                    .iter()
                    .chain(rule.clear_fields)
                    .map(|field| format!("{field} = $1"))
                    .collect::<Vec<_>>()
                    .join(" OR "),
            };
            let sql = format!(
                "SELECT to_jsonb(projected) FROM (
                     SELECT {columns} FROM public.{table} WHERE ({subjects})
                     ORDER BY {columns}
                 ) AS projected"
            );
            let rows = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind(user_id)
                .fetch_all(&mut *tx)
                .await?;
            export.insert(table, rows);
        }
        tx.commit().await?;
        Ok(export)
    }

    /// Erase the current global account and its private links. Foreign build history keeps
    /// its own artifact and loses the erased author or fork attribution.
    pub async fn erase_noctis_global_user_data(
        &self,
        sessions: &SessionStore,
        session_id: &str,
        csrf_token: &str,
    ) -> Result<u64> {
        let session = sessions
            .get_session(session_id)
            .await?
            .context("invalid session")?;
        ensure!(
            !csrf_token.is_empty() && session.csrf_token == csrf_token,
            "invalid CSRF token"
        );
        let user_id = &session.user.id;
        validate_snowflake("user_id", user_id)?;
        let Self::Postgres(store) = self else {
            return Ok(0);
        };
        let mut tx = store.pool().begin().await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('rusty-discord-bot.noctis-etl', 0))",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO public.noctis_etl_seal (sealed) VALUES (true) ON CONFLICT DO NOTHING",
        )
        .execute(&mut *tx)
        .await?;
        let mut affected = 0;
        // Revoke pending attribution before deleting aggregates. A delivery
        // finalizer locks its reservation before it touches the recipient total.
        for (table, rule) in privacy_rules(true) {
            if matches!(
                table,
                "noctis_global_pob_builds" | "noctis_global_pob_versions"
            ) {
                continue;
            }
            for field in rule.clear_fields {
                let sql = format!("UPDATE public.{table} SET {field} = NULL WHERE {field} = $1");
                affected += sqlx::query(AssertSqlSafe(sql))
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
            }
        }
        for (table, rule) in privacy_rules(true) {
            for field in rule.delete_fields {
                let sql = format!("DELETE FROM public.{table} WHERE {field} = $1");
                affected += sqlx::query(AssertSqlSafe(sql))
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
            }
        }
        for sql in [
            "UPDATE public.noctis_global_pob_builds
                SET forked_from_user_id = NULL, parent_build_id = NULL, parent_version_id = NULL
              WHERE forked_from_user_id = $1",
            "UPDATE public.noctis_global_pob_versions SET author_id = NULL, note = ''
              WHERE author_id = $1",
        ] {
            affected += sqlx::query(sql)
                .bind(user_id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
        }
        tx.commit().await?;
        Ok(affected)
    }
}
