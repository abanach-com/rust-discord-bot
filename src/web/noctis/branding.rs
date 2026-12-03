use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::get,
};
use serde::{Deserialize, Serialize};
use sqlx::AssertSqlSafe;

use super::{admin, database, public_guild, store_error};
use crate::{
    datetime::Timestamp,
    web::{WebState, routes::ApiError},
};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/cms/site-settings", get(public_settings))
        .route(
            "/api/guilds/{guild_id}/portal/site-settings",
            get(admin_settings).put(save),
        )
}

#[derive(Default, Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Branding {
    brand_name: String,
    brand_label: String,
    portal_title: String,
    portal_subtitle: String,
}

impl Branding {
    fn validate(&self) -> Result<(), ApiError> {
        if self.portal_title.trim().is_empty() {
            return Err(ApiError::bad_request("Portal title is required."));
        }
        let fields = [
            &self.brand_name,
            &self.brand_label,
            &self.portal_title,
            &self.portal_subtitle,
        ];
        if fields
            .into_iter()
            .any(|field| field.chars().count() > 200 || field.chars().any(char::is_control))
        {
            return Err(ApiError::bad_request(
                "Branding fields allow at most 200 characters and no control characters.",
            ));
        }
        Ok(())
    }
}

#[derive(Default, Serialize, sqlx::FromRow)]
struct Settings {
    #[sqlx(flatten)]
    #[serde(flatten)]
    branding: Branding,
    updated_at: Option<Timestamp>,
}

const SETTINGS_COLUMNS: &str = "
    CASE WHEN JSONB_TYPEOF(branding->'brand_name') = 'string'
        THEN LEFT(branding->>'brand_name', 200) ELSE '' END AS brand_name,
    CASE WHEN JSONB_TYPEOF(branding->'brand_label') = 'string'
        THEN LEFT(branding->>'brand_label', 200) ELSE '' END AS brand_label,
    CASE WHEN JSONB_TYPEOF(branding->'portal_title') = 'string'
        THEN LEFT(branding->>'portal_title', 200) ELSE '' END AS portal_title,
    CASE WHEN JSONB_TYPEOF(branding->'portal_subtitle') = 'string'
        THEN LEFT(branding->>'portal_subtitle', 200) ELSE '' END AS portal_subtitle,
    updated_at";

async fn load(state: &WebState, guild: &str) -> Result<Settings, ApiError> {
    let settings = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {SETTINGS_COLUMNS} FROM cms_site_settings WHERE guild_id = $1"
    )))
    .bind(guild)
    .fetch_optional(database(state)?)
    .await
    .map_err(store_error)?;
    Ok(settings.unwrap_or_default())
}

async fn public_settings(State(state): State<WebState>) -> Result<Json<Branding>, ApiError> {
    Ok(Json(load(&state, &public_guild()?).await?.branding))
}

async fn admin_settings(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Settings>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    load(&state, &guild).await.map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    branding: Branding,
    expected_updated_at: Option<Timestamp>,
}

async fn save(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Json(input): Json<Save>,
) -> Result<Json<Settings>, ApiError> {
    let session = admin(&state, &headers, &guild, true).await?;
    input.branding.validate()?;
    let branding = sqlx::types::Json(input.branding);
    let pool = database(&state)?;
    let saved = if let Some(expected) = input.expected_updated_at {
        sqlx::query_as(AssertSqlSafe(format!(
            "UPDATE cms_site_settings
             SET branding = CASE WHEN JSONB_TYPEOF(branding) = 'object'
                     THEN branding || $2 ELSE $2 END,
                 updated_at = GREATEST(clock_timestamp(), updated_at + INTERVAL '1 microsecond'),
                 updated_by_user_id = $4
             WHERE guild_id = $1 AND updated_at = $3
             RETURNING {SETTINGS_COLUMNS}"
        )))
        .bind(guild)
        .bind(branding)
        .bind(expected)
        .bind(&session.user.id)
        .fetch_optional(pool)
        .await
    } else {
        sqlx::query_as(AssertSqlSafe(format!(
            "INSERT INTO cms_site_settings (guild_id, branding, updated_by_user_id) VALUES ($1, $2, $3)
             ON CONFLICT (guild_id) DO NOTHING RETURNING {SETTINGS_COLUMNS}"
        )))
        .bind(guild)
        .bind(branding)
        .bind(&session.user.id)
        .fetch_optional(pool)
        .await
    };
    saved
        .map_err(store_error)?
        .map(Json)
        .ok_or_else(|| ApiError::conflict("Branding changed. Reload the settings before saving."))
}
