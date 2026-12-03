use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, put},
};
use serde::Deserialize;

use crate::{
    session::Session,
    storage::Storage,
    web::{
        WebState,
        auth::{authenticate, ensure_guild_member_access, verify_csrf},
        routes::ApiError,
    },
};

use super::{MemberLinkProvider, MemberProfile, PoeGame, WatchDirection, market, pob, poe2};

pub fn router() -> Router<WebState> {
    Router::new()
        .route("/api/guilds/{guild}/poe/links", get(links))
        .route(
            "/api/guilds/{guild}/poe/links/{provider}",
            put(save_link).delete(remove_link),
        )
        .route(
            "/api/guilds/{guild}/poe/{game}/watches",
            get(watches).put(save_watch).delete(remove_watch),
        )
        .route("/api/gaming-hub/history/{game}", get(history))
        .merge(pob::routes::router())
        .merge(poe2::routes::router())
}

pub(in super::super) async fn member(
    state: &WebState,
    headers: &HeaderMap,
    guild: &str,
    write: bool,
) -> Result<Session, ApiError> {
    let (_, session) = authenticate(state, headers).await?;
    if write {
        verify_csrf(headers, &session)?;
    }
    ensure_guild_member_access(state, &session, guild).await?;
    Ok(session)
}

pub(in super::super) fn database(state: &WebState) -> Result<&sqlx::PgPool, ApiError> {
    match &state.app.storage {
        Storage::Postgres(store) => Ok(store.pool()),
        Storage::Memory(_) => Err(ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: "This operation requires PostgreSQL.".into(),
            details: None,
        }),
    }
}

pub(in super::super) fn domain_error(error: anyhow::Error) -> ApiError {
    if let Some(conflict) = error.downcast_ref::<crate::storage::LinkedAccountConflict>() {
        return ApiError::conflict(conflict.to_string());
    }
    if let Some(error) = error.downcast_ref::<sqlx::Error>() {
        if error
            .as_database_error()
            .is_some_and(|db| db.is_unique_violation())
        {
            return ApiError::conflict("That entry is already in use.");
        }
        // SQL errors may contain profile values or a build payload.
        return ApiError::internal("Path of Exile storage operation failed");
    }
    ApiError::bad_request(error.to_string())
}

#[derive(serde::Serialize)]
struct LinkResponse {
    #[serde(flatten)]
    profile: MemberProfile,
    verified: bool,
}

async fn links(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Vec<LinkResponse>>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let mut profiles = Vec::new();
    for link in state
        .app
        .storage
        .list_linked_accounts(&guild, &session.user.id)
        .await
        .map_err(domain_error)?
    {
        let Some(provider) = MemberLinkProvider::from_provider(&link.provider) else {
            continue;
        };
        if let Ok(profile) = provider.profile(&link.provider_subject) {
            profiles.push(LinkResponse {
                profile,
                verified: !link.is_self_reported(),
            });
        }
    }
    profiles.sort_unstable_by_key(|link| link.profile.provider.provider());
    Ok(Json(profiles))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileInput {
    value: String,
}

async fn save_link(
    State(state): State<WebState>,
    Path((guild, provider)): Path<(String, MemberLinkProvider)>,
    headers: HeaderMap,
    Json(input): Json<ProfileInput>,
) -> Result<Json<LinkResponse>, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = pob::GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let profile = provider
        .save(&state.app.storage, actor, &input.value)
        .await
        .map_err(domain_error)?;
    Ok(Json(LinkResponse {
        profile,
        verified: false,
    }))
}

async fn remove_link(
    State(state): State<WebState>,
    Path((guild, provider)): Path<(String, MemberLinkProvider)>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = pob::GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    if provider
        .remove(&state.app.storage, actor)
        .await
        .map_err(domain_error)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "No self-reported profile for that provider.",
        ))
    }
}

#[derive(Deserialize)]
struct MarketQuery {
    league: String,
    item: String,
}

async fn history(
    State(state): State<WebState>,
    Path(game): Path<PoeGame>,
    Query(query): Query<MarketQuery>,
) -> Result<Json<Vec<market::Point>>, ApiError> {
    let league = market::league_key(game, &query.league).map_err(domain_error)?;
    let item = market::item_key(&query.item).map_err(domain_error)?;
    market::history(database(&state)?, game, &league, &item)
        .await
        .map(Json)
        .map_err(domain_error)
}

async fn watches(
    State(state): State<WebState>,
    Path((guild, game)): Path<(String, PoeGame)>,
    headers: HeaderMap,
) -> Result<Json<Vec<market::Watch>>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let actor = pob::GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    market::watches(database(&state)?, actor, game)
        .await
        .map(Json)
        .map_err(domain_error)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WatchBody {
    league: String,
    item: String,
    direction: WatchDirection,
    threshold: f64,
}

async fn save_watch(
    State(state): State<WebState>,
    Path((guild, game)): Path<(String, PoeGame)>,
    headers: HeaderMap,
    Json(input): Json<WatchBody>,
) -> Result<Json<market::Watch>, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = pob::GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let league = market::league_key(game, &input.league).map_err(domain_error)?;
    let item = market::item_key(&input.item).map_err(domain_error)?;
    market::save_watch(
        database(&state)?,
        actor,
        game,
        market::WatchInput {
            league: &league,
            item: &item,
            direction: input.direction,
            threshold: input.threshold,
        },
    )
    .await
    .map_err(domain_error)?
    .map(Json)
    .ok_or_else(|| ApiError::conflict("Price watch limit reached."))
}

async fn remove_watch(
    State(state): State<WebState>,
    Path((guild, game)): Path<(String, PoeGame)>,
    Query(query): Query<MarketQuery>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = pob::GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let league = market::league_key(game, &query.league).map_err(domain_error)?;
    let item = market::item_key(&query.item).map_err(domain_error)?;
    if market::remove_watch(database(&state)?, actor, game, &league, &item)
        .await
        .map_err(domain_error)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("Price watch not found."))
    }
}
