use axum::{
    Router,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::Response,
    routing::get,
};
use serde::Deserialize;
use sqlx::PgPool;

use crate::{session::Session, storage::Storage};

use super::{
    WebState,
    auth::{authenticate, ensure_guild_access, verify_csrf},
    routes::ApiError,
    static_files,
};

mod account;
mod assets;
mod blessing;
mod branding;
mod catalogue;
mod content;
mod editor_grants;
mod operations;
mod timeline;

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/portal", get(static_files::portal))
        .route("/assets/portal.js", get(static_files::portal_javascript))
        .merge(account::router())
        .merge(assets::router())
        .merge(blessing::router())
        .merge(branding::router())
        .merge(catalogue::router())
        .merge(content::router())
        .merge(editor_grants::router())
        .merge(operations::router())
        .merge(timeline::router())
}

async fn prevent_caching(request: axum::extract::Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

impl PageQuery {
    fn bounds(&self) -> Result<(i64, i64), ApiError> {
        let limit = self.limit.unwrap_or(25);
        let offset = self.offset.unwrap_or_default();
        if !(1..=100).contains(&limit) || !(0..=10_000).contains(&offset) {
            return Err(ApiError::bad_request(
                "Invalid page: limit must be 1–100 and offset 0–10000.",
            ));
        }
        Ok((limit, offset))
    }
}

fn database(state: &WebState) -> Result<&PgPool, ApiError> {
    match &state.app.storage {
        Storage::Postgres(store) => Ok(store.pool()),
        Storage::Memory(_) => Err(unavailable()),
    }
}

fn unavailable() -> ApiError {
    ApiError {
        status: StatusCode::SERVICE_UNAVAILABLE,
        message: "The Noctis catalogue is awaiting its PostgreSQL schema.".into(),
        details: None,
    }
}

fn store_error(error: sqlx::Error) -> ApiError {
    if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("42P01") {
        return unavailable();
    }
    tracing::error!("Noctis catalogue database operation failed");
    ApiError::internal("Noctis catalogue database operation failed")
}

fn public_guild() -> Result<String, ApiError> {
    std::env::var("NOCTIS_PUBLIC_GUILD_ID")
        .ok()
        .filter(|value| crate::storage::validate_snowflake("guild_id", value).is_ok())
        .ok_or_else(|| ApiError::not_found("Public guild content is not configured."))
}

async fn admin(
    state: &WebState,
    headers: &HeaderMap,
    guild_id: &str,
    write: bool,
) -> Result<Session, ApiError> {
    let (_, session) = authenticate(state, headers).await?;
    if write {
        verify_csrf(headers, &session)?;
    }
    ensure_guild_access(state, &session, guild_id).await?;
    Ok(session)
}

fn validate_slug(slug: &str) -> Result<(), ApiError> {
    if !slug.is_empty()
        && slug.len() <= 80
        && slug
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
    {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Use 1–80 lowercase ASCII letters, digits, hyphens or underscores.",
        ))
    }
}
