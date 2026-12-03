use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::Value;

use super::{PageQuery, admin, database, store_error};
use crate::web::{WebState, routes::ApiError};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route(
            "/api/guilds/{guild_id}/daily-blessing/messages",
            get(messages).post(create),
        )
        .route(
            "/api/guilds/{guild_id}/daily-blessing/messages/{id}",
            put(update).delete(disable),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    body: String,
    enabled: bool,
}

impl Message {
    fn validate(&self) -> Result<(), ApiError> {
        if self.body.trim().is_empty()
            || self.body.encode_utf16().count() > 1850
            || self.body.contains('\0')
        {
            return Err(ApiError::bad_request(
                "Enter a message of 1–1850 UTF-16 units.",
            ));
        }
        Ok(())
    }
}

async fn messages(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object('id', legacy_id::text, 'body', LEFT(body, 1850),
            'enabled', enabled, 'body_truncated', CHAR_LENGTH(body) > 1850)
         FROM daily_blessing_messages WHERE guild_id = $1
         ORDER BY created_at DESC, legacy_id DESC LIMIT $2 OFFSET $3",
    )
    .bind(guild)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn create(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Json(input): Json<Message>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    admin(&state, &headers, &guild, true).await?;
    input.validate()?;
    let id = (uuid::Uuid::new_v4().as_u128() >> 65) as i64;
    let saved = sqlx::query_scalar(
        "INSERT INTO daily_blessing_messages (guild_id, legacy_id, body, enabled)
         VALUES ($1, $2, $3, $4) RETURNING jsonb_build_object('id', legacy_id::text,
            'body', body, 'enabled', enabled)",
    )
    .bind(guild)
    .bind(id)
    .bind(input.body)
    .bind(input.enabled)
    .fetch_one(database(&state)?)
    .await
    .map_err(store_error)?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    message: Message,
    expected: Message,
}

async fn update(
    State(state): State<WebState>,
    Path((guild, id)): Path<(String, i64)>,
    headers: HeaderMap,
    Json(input): Json<Update>,
) -> Result<Json<Value>, ApiError> {
    admin(&state, &headers, &guild, true).await?;
    input.message.validate()?;
    let saved = sqlx::query_scalar(
        "UPDATE daily_blessing_messages SET body = $3, enabled = $4
         WHERE guild_id = $1 AND legacy_id = $2 AND body = $5 AND enabled = $6
         RETURNING jsonb_build_object('id', legacy_id::text, 'body', body, 'enabled', enabled)",
    )
    .bind(guild)
    .bind(id)
    .bind(input.message.body)
    .bind(input.message.enabled)
    .bind(input.expected.body)
    .bind(input.expected.enabled)
    .fetch_optional(database(&state)?)
    .await
    .map_err(store_error)?
    .ok_or_else(|| ApiError::conflict("Message changed or no longer exists. Reload the list."))?;
    Ok(Json(saved))
}

async fn disable(
    State(state): State<WebState>,
    Path((guild, id)): Path<(String, i64)>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    admin(&state, &headers, &guild, true).await?;
    // Delivery receipts reference the message. Disable it without erasing that history.
    let affected = sqlx::query(
        "UPDATE daily_blessing_messages SET enabled = FALSE WHERE guild_id = $1 AND legacy_id = $2",
    )
    .bind(guild)
    .bind(id)
    .execute(database(&state)?)
    .await
    .map_err(store_error)?;
    if affected.rows_affected() != 1 {
        return Err(ApiError::not_found("Message was not found."));
    }
    Ok(StatusCode::NO_CONTENT)
}
