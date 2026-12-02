use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::get,
};
use serde::Deserialize;
// Dynamic SQL interpolates only fixed application constants. Request values are bound.
use serde_json::Value;
use sqlx::AssertSqlSafe;

use crate::web::{WebState, routes::ApiError};

use super::{PageQuery, admin, database, store_error};

pub(super) fn router() -> Router<WebState> {
    Router::new().route(
        "/api/guilds/{guild_id}/portal/operations/{resource}",
        get(list),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Resource {
    SiteSettings,
    GamePages,
    Taxonomies,
    Menus,
    Media,
    DiscordTemplates,
    Levels,
    Tiers,
    VoiceAffinity,
    BlessingSettings,
    BlessingMessages,
}

impl Resource {
    fn query(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::SiteSettings => ("cms_site_settings", "guild_id", "'updated_at', updated_at"),
            Self::GamePages => (
                "cms_game_pages",
                "game_key",
                "'title', LEFT(game_key, 80), 'updated_at', updated_at",
            ),
            Self::Taxonomies => (
                "cms_taxonomies",
                "kind, slug, legacy_id",
                "'title', LEFT(label, 200), 'kind', LEFT(kind, 80), 'slug', LEFT(slug, 80)",
            ),
            Self::Menus => (
                "cms_menus",
                "slug, legacy_id",
                "'title', LEFT(title, 200), 'slug', LEFT(slug, 80)",
            ),
            Self::Media => (
                "cms_media",
                "created_at DESC, legacy_id",
                "'title', LEFT(filename, 200), 'content_type', LEFT(content_type, 80), 'byte_size', byte_size, 'created_at', created_at",
            ),
            Self::DiscordTemplates => (
                "discord_cms_templates",
                "name, legacy_id",
                "'title', LEFT(name, 200), 'updated_at', updated_at",
            ),
            Self::Levels => (
                "member_xp_details",
                "level DESC, text_xp DESC, voice_xp DESC, user_id",
                "'user_id', user_id, 'level', level, 'text_xp', text_xp::text, 'voice_xp', voice_xp::text",
            ),
            Self::Tiers => (
                "level_rewards",
                "level, role_id",
                "'level', level, 'role_id', role_id",
            ),
            Self::VoiceAffinity => (
                "voice_affinity",
                "shared_seconds DESC, first_user_id, second_user_id",
                "'first_user_id', first_user_id, 'second_user_id', second_user_id, 'shared_seconds', shared_seconds::text",
            ),
            Self::BlessingSettings => (
                "daily_blessing_config",
                "guild_id",
                "'channel_id', channel_id, 'local_time', local_time::text, 'timezone', LEFT(timezone, 80), 'enabled', enabled",
            ),
            Self::BlessingMessages => (
                "daily_blessing_messages",
                "created_at DESC, legacy_id",
                "'id', legacy_id::text, 'body', LEFT(body, 2000), 'enabled', enabled",
            ),
        }
    }
}

async fn list(
    State(state): State<WebState>,
    Path((guild, resource)): Path<(String, Resource)>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    let (limit, offset) = page.bounds()?;
    let (table, order, projection) = resource.query();
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object({projection}) FROM {table}
         WHERE guild_id = $1 ORDER BY {order} LIMIT $2 OFFSET $3"
    )))
    .bind(guild)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}
