use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    middleware,
    routing::{delete, get},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, Transaction};

use super::{PageQuery, database, prevent_caching, store_error};
use crate::{
    datetime::Timestamp,
    session::Session,
    storage::validate_snowflake,
    web::{
        WebState,
        auth::{authenticate, discord_guild_has_member, ensure_current_guild_access, verify_csrf},
        routes::ApiError,
    },
};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route(
            "/api/guilds/{guild_id}/portal/knowledge-editors",
            get(list).post(grant),
        )
        .route(
            "/api/guilds/{guild_id}/portal/knowledge-editors/{user_id}",
            delete(revoke),
        )
        .layer(middleware::from_fn(prevent_caching))
}

#[derive(Serialize, sqlx::FromRow)]
struct EditorGrant {
    user_id: String,
    granted_at: Timestamp,
    source_grant: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantEditor {
    user_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeEditor {
    #[serde(default)]
    confirm_import_seal: bool,
}

async fn manager(
    state: &WebState,
    headers: &HeaderMap,
    guild: &str,
    write: bool,
) -> Result<Session, ApiError> {
    let (_, actor) = authenticate(state, headers).await?;
    if write {
        verify_csrf(headers, &actor)?;
    }
    ensure_current_guild_access(state, &actor, guild).await?;
    Ok(actor)
}

async fn list(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<EditorGrant>>, ApiError> {
    manager(&state, &headers, &guild, false).await?;
    let (limit, offset) = page.bounds()?;
    sqlx::query_as(
        "SELECT user_id, granted_at, source_grant
         FROM knowledge_editors WHERE guild_id = $1 AND permission = 'edit'
         ORDER BY user_id LIMIT $2 OFFSET $3",
    )
    .bind(guild)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

fn validate_user_id(user_id: &str) -> Result<(), ApiError> {
    if user_id.starts_with('0') || validate_snowflake("user_id", user_id).is_err() {
        return Err(ApiError::bad_request("Enter a valid Discord user ID."));
    }
    Ok(())
}

async fn grant(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Json(input): Json<GrantEditor>,
) -> Result<StatusCode, ApiError> {
    let actor = manager(&state, &headers, &guild, true).await?;
    validate_user_id(&input.user_id)?;
    if state.app.config.is_offline_mode()
        || !discord_guild_has_member(&state, &guild, &input.user_id).await?
    {
        return Err(ApiError::forbidden(
            "The account's current membership in this server could not be verified.",
        ));
    }
    let mut tx = lock_editor_grants(&state).await?;
    match existing_grant(&mut tx, &guild, &input.user_id).await? {
        Some((permission, _)) => require_edit(&permission)?,
        None => {
            sqlx::query(
                "INSERT INTO knowledge_editors (guild_id, user_id, permission) VALUES ($1, $2, 'edit')",
            )
            .bind(&guild)
            .bind(&input.user_id)
            .execute(&mut *tx)
            .await
            .map_err(store_error)?;
            audit(&mut tx, &guild, &actor.user.id, "editor_granted").await?;
        }
    }
    tx.commit().await.map_err(store_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke(
    State(state): State<WebState>,
    Path((guild, user_id)): Path<(String, String)>,
    headers: HeaderMap,
    Query(input): Query<RevokeEditor>,
) -> Result<StatusCode, ApiError> {
    let actor = manager(&state, &headers, &guild, true).await?;
    validate_user_id(&user_id)?;
    let mut tx = lock_editor_grants(&state).await?;
    if let Some((permission, imported)) = existing_grant(&mut tx, &guild, &user_id).await? {
        require_edit(&permission)?;
        if imported && !input.confirm_import_seal {
            return Err(ApiError::conflict(
                "Revoking an imported editor requires confirmation that Noctis replay will be sealed.",
            ));
        }
        sqlx::query("DELETE FROM knowledge_editors WHERE guild_id = $1 AND user_id = $2")
            .bind(&guild)
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(store_error)?;
        if imported {
            // Removing the imported row would otherwise let a later replay recreate it.
            sqlx::query(
                "INSERT INTO public.noctis_etl_seal (sealed) VALUES (true) ON CONFLICT DO NOTHING",
            )
            .execute(&mut *tx)
            .await
            .map_err(store_error)?;
        }
        audit(&mut tx, &guild, &actor.user.id, "editor_revoked").await?;
    }
    tx.commit().await.map_err(store_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn lock_editor_grants(state: &WebState) -> Result<Transaction<'static, Postgres>, ApiError> {
    let mut tx = database(state)?.begin().await.map_err(store_error)?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('rusty-discord-bot.noctis-etl', 0))",
    )
    .execute(&mut *tx)
    .await
    .map_err(store_error)?;
    Ok(tx)
}

async fn existing_grant(
    conn: &mut PgConnection,
    guild: &str,
    user_id: &str,
) -> Result<Option<(String, bool)>, ApiError> {
    sqlx::query_as(
        "SELECT permission, source_grant FROM knowledge_editors
         WHERE guild_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(guild)
    .bind(user_id)
    .fetch_optional(conn)
    .await
    .map_err(store_error)
}

fn require_edit(permission: &str) -> Result<(), ApiError> {
    if permission != "edit" {
        return Err(ApiError::conflict(
            "Only Wiki edit grants can be changed here.",
        ));
    }
    Ok(())
}

async fn audit(
    conn: &mut PgConnection,
    guild: &str,
    actor: &str,
    event: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO knowledge_audit (guild_id, legacy_id, actor_user_id, event_kind)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(guild)
    .bind((uuid::Uuid::new_v4().as_u128() >> 65) as i64)
    .bind(actor)
    .bind(event)
    .execute(conn)
    .await
    .map_err(store_error)?;
    Ok(())
}
