use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{database, prevent_caching, store_error, unavailable};
use crate::{
    privacy::PRIVACY_DATASETS,
    web::{
        WebState,
        auth::{authenticate, verify_csrf},
        routes::ApiError,
    },
};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/account/privacy", get(summary))
        .route("/api/account/privacy/export", post(export))
        .route("/api/account/privacy/attachments", get(attachments))
        .route(
            "/api/account/privacy/attachments/{guild_id}/{attachment_id}",
            post(download_attachment),
        )
        .route("/api/account/privacy/delete", post(erase))
        .route("/api/account/pob-builds/{id}", get(owned_build))
        .route(
            "/api/account/pob-builds/{id}/share-link",
            get(owned_share_link),
        )
        .route("/api/pob/b/{token}", get(public_build))
        .layer(middleware::from_fn(prevent_caching))
}

async fn summary(
    State(state): State<WebState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let (_, session) = authenticate(&state, &headers).await?;
    let datasets: Vec<_> = PRIVACY_DATASETS
        .iter()
        .filter(|dataset| dataset.noctis.as_ref().is_some_and(|rule| rule.global))
        .collect();
    let data: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'profile', (SELECT jsonb_build_object('username', username, 'global_name', global_name,
                             'created_at', created_at, 'updated_at', updated_at)
                        FROM public.noctis_global_users WHERE user_id = $1),
            'daily_blessing', (SELECT jsonb_build_object('times_blessed', times_blessed,
                                      'last_blessed_at', last_blessed_at)
                               FROM public.noctis_global_blessing_recipients WHERE user_id = $1)
        )",
    )
    .bind(&session.user.id)
    .fetch_one(database(&state)?)
    .await
    .map_err(store_error)?;
    Ok(Json(
        json!({"user_id": session.user.id, "datasets": datasets, "data": data}),
    ))
}

async fn export(State(state): State<WebState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let (session_id, session) = authenticate(&state, &headers).await?;
    verify_csrf(&headers, &session)?;
    database(&state)?;
    let datasets = state
        .app
        .storage
        .export_noctis_global_account(&state.app.sessions, &session_id)
        .await
        .map_err(|_| ApiError::internal("Global account export failed"))?;
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=account-data.json",
        )],
        Json(json!({"user_id": session.user.id, "datasets": datasets})),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachmentPage {
    after: Option<String>,
}

async fn attachments(
    State(state): State<WebState>,
    headers: HeaderMap,
    Query(page): Query<AttachmentPage>,
) -> Result<Json<Value>, ApiError> {
    let (_, session) = authenticate(&state, &headers).await?;
    let cursor = match page.after.as_deref() {
        None => ("", ""),
        Some(value) => value
            .split_once('.')
            .filter(|(g, a)| valid_archive_ids(g, a))
            .ok_or_else(|| ApiError::bad_request("Invalid attachment cursor."))?,
    };
    let mut files = state
        .app
        .storage
        .list_owned_archive_files(&session.user.id, cursor)
        .await
        .map_err(|_| ApiError::internal("Archive attachment listing failed"))?;
    let next = if files.len() > 50 {
        files.truncate(50);
        files
            .last()
            .map(|file| format!("{}.{}", file.guild_id, file.attachment_id))
    } else {
        None
    };
    Ok(Json(json!({"files": files, "next": next})))
}

fn valid_archive_ids(guild: &str, attachment: &str) -> bool {
    crate::storage::validate_snowflake("guild_id", guild).is_ok()
        && crate::storage::validate_snowflake("attachment_id", attachment).is_ok()
}

async fn download_attachment(
    State(state): State<WebState>,
    Path((guild, attachment)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (session_id, session) = authenticate(&state, &headers).await?;
    verify_csrf(&headers, &session)?;
    let missing = || ApiError::not_found("Attachment was not found.");
    if !valid_archive_ids(&guild, &attachment) {
        return Err(missing());
    }
    let slot = state
        .archive_download_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError {
            status: axum::http::StatusCode::SERVICE_UNAVAILABLE,
            message: "Archive downloads are busy. Try again shortly.".into(),
            details: None,
        })?;
    let bytes = state
        .app
        .storage
        .export_noctis_archive_attachment(&state.app.sessions, &session_id, &guild, &attachment)
        .await
        .map_err(|_| ApiError::internal("Archive attachment download failed"))?
        .ok_or_else(missing)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=archive-attachment.bin",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Bytes::from_owner(ArchiveDownload { bytes, _slot: slot }),
    )
        .into_response())
}

// Keep the memory reservation until the response body has actually been sent or dropped.
struct ArchiveDownload {
    bytes: Vec<u8>,
    _slot: tokio::sync::OwnedSemaphorePermit,
}

impl AsRef<[u8]> for ArchiveDownload {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EraseRequest {
    confirm: bool,
}

async fn erase(
    State(state): State<WebState>,
    headers: HeaderMap,
    Json(input): Json<EraseRequest>,
) -> Result<Json<Value>, ApiError> {
    let (session_id, session) = authenticate(&state, &headers).await?;
    verify_csrf(&headers, &session)?;
    if !input.confirm {
        return Err(ApiError::bad_request(
            "Confirm the erasure of imported global data.",
        ));
    }
    database(&state)?;
    let affected = state
        .app
        .storage
        .erase_noctis_global_user_data(&state.app.sessions, &session_id, &session.csrf_token)
        .await
        .map_err(|_| ApiError::internal("Global account erasure failed"))?;
    Ok(Json(json!({"affected_records": affected})))
}

async fn owned_build(
    State(state): State<WebState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (session_id, _) = authenticate(&state, &headers).await?;
    database(&state)?;
    let build = state
        .app
        .storage
        .read_owned_noctis_pob_build(&state.app.sessions, &session_id, id)
        .await
        .map_err(|_| ApiError::internal("Global PoB build read failed"))?
        .ok_or_else(build_not_found)?;
    Ok(Json(build).into_response())
}

async fn owned_share_link(
    State(state): State<WebState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let (session_id, _) = authenticate(&state, &headers).await?;
    database(&state)?;
    let storage = &state.app.storage;
    let crypto = storage.credential_crypto().ok_or_else(unavailable)?;
    let token = storage
        .restore_noctis_pob_share_token(&state.app.sessions, &session_id, id, crypto)
        .await
        .map_err(|_| ApiError::internal("Global PoB share link read failed"))?
        .filter(|token| valid_share_token(token))
        .ok_or_else(build_not_found)?;
    Ok(Json(json!({"path": format!("/api/pob/b/{token}")})))
}

async fn public_build(
    State(state): State<WebState>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    if !valid_share_token(&token) {
        return Err(build_not_found());
    }
    database(&state)?;
    let build = state
        .app
        .storage
        .read_public_noctis_pob_build(&token)
        .await
        .map_err(|_| ApiError::internal("Public PoB build read failed"))?
        .ok_or_else(build_not_found)?;
    Ok(Json(json!({
        "id": build.id,
        "name": build.title,
        "notes": build.notes,
        "build_code": build.build_code,
        "game": build.game,
        "updated_at": build.updated_at.as_second(),
    }))
    .into_response())
}

fn valid_share_token(token: &str) -> bool {
    token.len() == 32
        && token
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn build_not_found() -> ApiError {
    ApiError::not_found("Build was not found.")
}
