use anyhow::Result;
use serde::Serialize;

use crate::datetime::Timestamp;

use super::{Storage, validate_snowflake};

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisCommunityGame {
    pub slug: String,
    pub name: String,
    pub category: String,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub accent_color: Option<String>,
    pub recruitment_open: bool,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisBackfillRun {
    pub since_days: i32,
    pub channels_total: i32,
    pub channels_done: i32,
    pub messages_archived: i64,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

impl Storage {
    /// Source publication rules apply even when the catalog contains hidden games.
    pub async fn list_noctis_community_games(&self) -> Result<Vec<NoctisCommunityGame>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT slug, name, category, description, icon_url, banner_url, accent_color, recruitment_open
             FROM public.noctis_community_game_catalog WHERE visible ORDER BY sort_order, name, slug",
        ).fetch_all(store.pool()).await?)
    }

    /// Historical reporting by authorized guild consumers. This is not a cursor.
    pub async fn get_noctis_archive_backfill(
        &self,
        guild_id: &str,
    ) -> Result<Option<NoctisBackfillRun>> {
        validate_snowflake("guild_id", guild_id)?;
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_as(
            "SELECT since_days, channels_total, channels_done, messages_archived, started_at, finished_at, updated_at
             FROM public.noctis_archive_backfill_runs WHERE guild_id = $1",
        ).bind(guild_id).fetch_optional(store.pool()).await?)
    }

    /// A bounded expiry pass for the imported previews. The source deadline
    /// is based on creation time and is never reset on read or during replay.
    pub async fn expire_noctis_message_previews(&self) -> Result<u64> {
        let Self::Postgres(store) = self else {
            return Ok(0);
        };
        Ok(sqlx::query(
            "DELETE FROM public.noctis_guild_message_cache WHERE (guild_id, channel_id, message_id) IN (
                 SELECT guild_id, channel_id, message_id FROM public.noctis_guild_message_cache
                 WHERE expires_at <= NOW()
                 ORDER BY expires_at LIMIT 1000 FOR UPDATE SKIP LOCKED
             )"
        ).execute(store.pool()).await?.rows_affected())
    }
}
