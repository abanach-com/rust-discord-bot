use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde::Deserialize;

use crate::web::{WebState, routes::ApiError};

use super::super::{
    PoeGame,
    member_routes::{database, domain_error, member},
};
use super::{
    Build, BuildVersion, GuildMember, NewBuild, PostgresPlanner, VersionSummary, Visibility,
};

pub(in super::super) fn router() -> Router<WebState> {
    Router::new()
        .route(
            "/api/guilds/{guild}/poe/{game}/builds",
            get(list).post(create),
        )
        .route(
            "/api/guilds/{guild}/poe/{game}/builds/{id}",
            get(latest).put(update).delete(remove),
        )
        .route(
            "/api/guilds/{guild}/poe/{game}/builds/{id}/versions",
            get(versions).post(append_version),
        )
        .route(
            "/api/guilds/{guild}/poe/{game}/builds/{id}/versions/{version}",
            get(version),
        )
        .route(
            "/api/guilds/{guild}/poe/{game}/builds/{id}/fork",
            axum::routing::post(fork),
        )
        .layer(DefaultBodyLimit::max(super::MAX_BUILD_CODE + 4096))
}

#[derive(Deserialize, Default)]
struct Page {
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    title: String,
    league: String,
    visibility: Visibility,
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    title: String,
    visibility: Visibility,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fork {
    title: String,
}

fn not_found() -> ApiError {
    ApiError::not_found("Build or version not found.")
}

async fn list(
    State(state): State<WebState>,
    Path((guild, game)): Path<(String, PoeGame)>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Result<Json<Vec<Build>>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    PostgresPlanner::new(database(&state)?)
        .list(actor, game, page.limit.unwrap_or(30))
        .await
        .map(Json)
        .map_err(domain_error)
}

async fn create(
    State(state): State<WebState>,
    Path((guild, game)): Path<(String, PoeGame)>,
    headers: HeaderMap,
    Json(input): Json<Create>,
) -> Result<(StatusCode, Json<Build>), ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let build = PostgresPlanner::new(database(&state)?)
        .create(
            actor,
            game,
            NewBuild {
                title: &input.title,
                league: &input.league,
                visibility: input.visibility,
                code: &input.code,
            },
        )
        .await
        .map_err(domain_error)?;
    Ok((StatusCode::CREATED, Json(build)))
}

async fn latest(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    headers: HeaderMap,
) -> Result<Json<BuildVersion>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    PostgresPlanner::new(database(&state)?)
        .version(actor, game, id, None)
        .await
        .map_err(domain_error)?
        .map(Json)
        .ok_or_else(not_found)
}

async fn version(
    State(state): State<WebState>,
    Path((guild, game, id, version)): Path<(String, PoeGame, i64, i32)>,
    headers: HeaderMap,
) -> Result<Json<BuildVersion>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    PostgresPlanner::new(database(&state)?)
        .version(actor, game, id, Some(version))
        .await
        .map_err(domain_error)?
        .map(Json)
        .ok_or_else(not_found)
}

async fn versions(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Result<Json<Vec<VersionSummary>>, ApiError> {
    let session = member(&state, &headers, &guild, false).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    PostgresPlanner::new(database(&state)?)
        .versions(actor, game, id, page.limit.unwrap_or(30))
        .await
        .map_err(domain_error)?
        .map(Json)
        .ok_or_else(not_found)
}

async fn append_version(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    headers: HeaderMap,
    Json(input): Json<Code>,
) -> Result<(StatusCode, Json<i32>), ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let version = PostgresPlanner::new(database(&state)?)
        .append_version(actor, game, id, &input.code)
        .await
        .map_err(domain_error)?
        .ok_or_else(not_found)?;
    Ok((StatusCode::CREATED, Json(version)))
}

async fn update(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    headers: HeaderMap,
    Json(input): Json<Update>,
) -> Result<StatusCode, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    if PostgresPlanner::new(database(&state)?)
        .update(actor, game, id, &input.title, input.visibility)
        .await
        .map_err(domain_error)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

async fn remove(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    if PostgresPlanner::new(database(&state)?)
        .delete(actor, game, id)
        .await
        .map_err(domain_error)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

async fn fork(
    State(state): State<WebState>,
    Path((guild, game, id)): Path<(String, PoeGame, i64)>,
    headers: HeaderMap,
    Json(input): Json<Fork>,
) -> Result<(StatusCode, Json<Build>), ApiError> {
    let session = member(&state, &headers, &guild, true).await?;
    let actor = GuildMember::new(&guild, &session.user.id).map_err(domain_error)?;
    let build = PostgresPlanner::new(database(&state)?)
        .fork(actor, game, id, &input.title)
        .await
        .map_err(domain_error)?
        .ok_or_else(not_found)?;
    Ok((StatusCode::CREATED, Json(build)))
}
