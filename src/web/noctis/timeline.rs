use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
// Dynamic SQL interpolates only fixed application constants. Request values are bound.
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

use crate::{
    datetime::Timestamp,
    web::{WebState, routes::ApiError},
};

use super::{PageQuery, admin, database, public_guild, store_error, validate_slug};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/public/arpg/games", get(games))
        .route("/api/public/arpg/games/{game}", get(game))
        .route("/api/public/arpg/games/{game}/seasons", get(game_seasons))
        .route(
            "/api/public/arpg/games/{game}/steam-players",
            get(steam_players),
        )
        .route(
            "/api/public/arpg/games/{game}/calendar.ics",
            get(game_calendar),
        )
        .route("/api/public/arpg/timeline", get(seasons))
        .route("/api/public/arpg/news", get(news))
        .route("/api/public/arpg/streams", get(streams))
        .route("/api/public/arpg/calendar.ics", get(calendar))
        .route("/api/v1/arpg/games", get(games))
        .route("/api/v1/arpg/timeline", get(seasons))
        .route("/api/v1/arpg/openapi.json", get(openapi))
        .route(
            "/api/guilds/{guild_id}/portal/timeline/seasons",
            get(admin_seasons).post(create_season),
        )
        .route(
            "/api/guilds/{guild_id}/portal/timeline/seasons/{id}",
            axum::routing::put(update_season),
        )
}

const GAME_DTO: &str = "jsonb_build_object('game_key', game_key, 'name', LEFT(name, 200),
    'steam_app_id', steam_app_id::text)";

async fn games(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {GAME_DTO} FROM arpg_games ORDER BY game_key LIMIT $1 OFFSET $2"
    )))
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn game(
    State(state): State<WebState>,
    Path(game): Path<String>,
) -> Result<Json<Value>, ApiError> {
    validate_slug(&game)?;
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {GAME_DTO} FROM arpg_games WHERE game_key = $1"
    )))
    .bind(game)
    .fetch_optional(database(&state)?)
    .await
    .map_err(store_error)?
    .map(Json)
    .ok_or_else(|| ApiError::not_found("Game was not found."))
}

#[derive(Serialize, sqlx::FromRow)]
struct Season {
    id: String,
    game_key: String,
    game_name: String,
    name: String,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
}

async fn season_page(
    state: &WebState,
    game: Option<&str>,
    page: &PageQuery,
    for_calendar: bool,
) -> Result<Vec<Season>, ApiError> {
    if let Some(game) = game {
        validate_slug(game)?;
    }
    let (limit, offset) = page.bounds()?;
    let (filter, order) = if for_calendar {
        ("AND starts_at >= NOW() - INTERVAL '30 days'", "ASC")
    } else {
        ("", "DESC")
    };
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT s.legacy_id::text AS id, s.game_key, LEFT(g.name, 200) AS game_name,
            LEFT(s.name, 200) AS name, s.starts_at, s.ends_at
         FROM arpg_seasons AS s JOIN arpg_games AS g USING (game_key)
         WHERE ($1::text IS NULL OR s.game_key = $1) {filter}
         ORDER BY s.starts_at {order} NULLS LAST, s.legacy_id LIMIT $2 OFFSET $3"
    )))
    .bind(game)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(state)?)
    .await
    .map_err(store_error)
}

async fn seasons(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Season>>, ApiError> {
    season_page(&state, None, &page, false).await.map(Json)
}

async fn game_seasons(
    State(state): State<WebState>,
    Path(game): Path<String>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Season>>, ApiError> {
    season_page(&state, Some(&game), &page, false)
        .await
        .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamHistoryQuery {
    days: Option<i32>,
    points: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct SteamSnapshot {
    at: Timestamp,
    players: i64,
}

async fn steam_players(
    State(state): State<WebState>,
    Path(game): Path<String>,
    Query(query): Query<SteamHistoryQuery>,
) -> Result<Json<Value>, ApiError> {
    validate_slug(&game)?;
    let days = query.days.unwrap_or(30);
    let points = query.points.unwrap_or(720);
    if !(1..=3650).contains(&days) || !(24..=5000).contains(&points) {
        return Err(ApiError::bad_request("Use 1–3650 days and 24–5000 points."));
    }
    let pool = database(&state)?;
    let (name, steam_app_id): (String, Option<i64>) =
        sqlx::query_as("SELECT LEFT(name, 200), steam_app_id FROM arpg_games WHERE game_key = $1")
            .bind(&game)
            .fetch_optional(pool)
            .await
            .map_err(store_error)?
            .ok_or_else(|| ApiError::not_found("Game was not found."))?;

    let bucket = ((i64::from(days) * 86_400 + points - 1) / points).max(600);
    let snapshots: Vec<SteamSnapshot> = sqlx::query_as(
        "SELECT date_bin(make_interval(secs => $2::DOUBLE PRECISION), sampled_at,
                    NOW() - make_interval(days => $3)) AS at,
                ROUND(AVG(player_count))::BIGINT AS players
         FROM arpg_steam_player_samples
         WHERE game_key = $1 AND sampled_at >= NOW() - make_interval(days => $3)
            AND sampled_at < NOW()
         GROUP BY 1 ORDER BY 1 LIMIT $4",
    )
    .bind(&game)
    .bind(bucket as f64)
    .bind(days)
    .bind(points)
    .fetch_all(pool)
    .await
    .map_err(store_error)?;
    let current: Option<SteamSnapshot> = sqlx::query_as(
        "SELECT sampled_at AS at, player_count AS players
         FROM arpg_steam_player_samples WHERE game_key = $1 AND sampled_at <= NOW()
         ORDER BY sampled_at DESC LIMIT 1",
    )
    .bind(&game)
    .fetch_optional(pool)
    .await
    .map_err(store_error)?;
    let all_time_peak: Option<i64> = sqlx::query_scalar(
        "SELECT player_count FROM arpg_steam_player_records
         WHERE game_key = $1 AND record_kind = 'all_time_peak'",
    )
    .bind(&game)
    .fetch_optional(pool)
    .await
    .map_err(store_error)?;

    Ok(Json(json!({
        "game": game, "name": name, "steam_app_id": steam_app_id,
        "range_days": days, "data": snapshots, "all_time_peak": all_time_peak,
        "current_players": current.as_ref().map(|sample| sample.players),
        "updated_at": current.map(|sample| sample.at),
    })))
}

async fn timeline_admin(
    state: &WebState,
    headers: &HeaderMap,
    guild: &str,
    write: bool,
) -> Result<(), ApiError> {
    admin(state, headers, guild, write).await?;
    if public_guild()?.as_str() != guild {
        return Err(ApiError::forbidden(
            "This server does not administer the public timeline.",
        ));
    }
    Ok(())
}

async fn admin_seasons(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Season>>, ApiError> {
    timeline_admin(&state, &headers, &guild, false).await?;
    season_page(&state, None, &page, false).await.map(Json)
}

#[derive(Deserialize, PartialEq, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct SeasonInput {
    game_key: String,
    name: String,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
}

impl SeasonInput {
    fn validate(&self) -> Result<(), ApiError> {
        validate_slug(&self.game_key)?;
        if self.name.trim().is_empty()
            || self.name.len() > 200
            || self.name.chars().any(char::is_control)
        {
            return Err(ApiError::bad_request(
                "Enter a season name of 1–200 bytes without control characters.",
            ));
        }
        if let Some(end) = self.ends_at
            && self.starts_at.is_none_or(|start| start > end)
        {
            return Err(ApiError::bad_request(
                "A season end needs a start on or before that date.",
            ));
        }
        Ok(())
    }
}

async fn create_season(
    State(state): State<WebState>,
    Path(guild): Path<String>,
    headers: HeaderMap,
    Json(season): Json<SeasonInput>,
) -> Result<axum::http::StatusCode, ApiError> {
    timeline_admin(&state, &headers, &guild, true).await?;
    season.validate()?;
    let id = (uuid::Uuid::new_v4().as_u128() >> 65) as i64;
    let result = sqlx::query(
        "INSERT INTO arpg_seasons (legacy_id, game_key, name, starts_at, ends_at)
         SELECT $1, game_key, $3, $4, $5 FROM arpg_games WHERE game_key = $2
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(season.game_key)
    .bind(season.name)
    .bind(season.starts_at)
    .bind(season.ends_at)
    .execute(database(&state)?)
    .await
    .map_err(store_error)?;
    if result.rows_affected() != 1 {
        return Err(ApiError::conflict(
            "The selected game is missing or the season ID is in use.",
        ));
    }
    Ok(axum::http::StatusCode::CREATED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeSeason {
    season: SeasonInput,
    expected: SeasonInput,
}

async fn update_season(
    State(state): State<WebState>,
    Path((guild, id)): Path<(String, i64)>,
    headers: HeaderMap,
    Json(input): Json<ChangeSeason>,
) -> Result<axum::http::StatusCode, ApiError> {
    timeline_admin(&state, &headers, &guild, true).await?;
    input.season.validate()?;
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    let current: SeasonInput = sqlx::query_as(
        "SELECT game_key, name, starts_at, ends_at FROM arpg_seasons WHERE legacy_id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(store_error)?
    .ok_or_else(|| ApiError::not_found("Season was not found."))?;
    if current != input.expected {
        return Err(ApiError::conflict(
            "The season changed. Reload the timeline before saving.",
        ));
    }
    let affected = sqlx::query(
        "UPDATE arpg_seasons AS s SET game_key = g.game_key, name = $3, starts_at = $4, ends_at = $5
         FROM arpg_games AS g WHERE s.legacy_id = $1 AND g.game_key = $2",
    )
    .bind(id)
    .bind(&input.season.game_key)
    .bind(&input.season.name)
    .bind(input.season.starts_at)
    .bind(input.season.ends_at)
    .execute(&mut *tx)
    .await
    .map_err(store_error)?;
    if affected.rows_affected() != 1 {
        return Err(ApiError::bad_request("The selected game does not exist."));
    }
    tx.commit().await.map_err(store_error)?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn news(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object('game_key', game_key, 'title', LEFT(title, 200),
            'url', CASE WHEN OCTET_LENGTH(url) <= 2048 THEN url END, 'published_at', published_at)
         FROM arpg_news WHERE published_at <= NOW()
         ORDER BY published_at DESC, legacy_id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn streams(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object('game_key', game_key, 'provider', LEFT(provider, 100),
            'title', LEFT(metadata->>'title', 200), 'updated_at', updated_at)
         FROM arpg_streams ORDER BY updated_at DESC, legacy_id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn calendar(State(state): State<WebState>) -> Result<Response, ApiError> {
    calendar_response(&state, None).await
}

async fn game_calendar(
    State(state): State<WebState>,
    Path(game): Path<String>,
) -> Result<Response, ApiError> {
    calendar_response(&state, Some(&game)).await
}

async fn calendar_response(state: &WebState, game: Option<&str>) -> Result<Response, ApiError> {
    let page = PageQuery {
        limit: Some(100),
        offset: None,
    };
    let seasons = season_page(state, game, &page, true).await?;
    Ok((
        [
            ("content-type", "text/calendar; charset=utf-8"),
            ("content-disposition", "attachment; filename=arpg.ics"),
            ("x-content-type-options", "nosniff"),
        ],
        render_calendar(&seasons, Timestamp::now()),
    )
        .into_response())
}

fn render_calendar(seasons: &[Season], generated_at: Timestamp) -> String {
    let mut calendar = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Rusty Discord Bot//aRPG Timeline//EN\r\nCALSCALE:GREGORIAN\r\n",
    );
    let date = |time: Timestamp| time.to_jiff().strftime("%Y%m%dT%H%M%SZ").to_string();
    for season in seasons {
        let Some(start) = season.starts_at else {
            continue;
        };
        write_line(&mut calendar, "BEGIN:VEVENT");
        write_line(&mut calendar, &format!("UID:arpg-season-{}", season.id));
        write_line(&mut calendar, &format!("DTSTAMP:{}", date(generated_at)));
        write_line(&mut calendar, &format!("DTSTART:{}", date(start)));
        if let Some(end) = season.ends_at.filter(|end| *end > start) {
            write_line(&mut calendar, &format!("DTEND:{}", date(end)));
        }
        let summary = format!("{} · {}", season.game_name, season.name)
            .replace("\\", "\\\\")
            .replace("\r\n", "\\n")
            .replace(['\r', '\n'], "\\n")
            .replace(';', "\\;")
            .replace(',', "\\,");
        let summary: String = summary.chars().filter(|c| !c.is_control()).collect();
        write_line(&mut calendar, &format!("SUMMARY:{summary}"));
        write_line(&mut calendar, "END:VEVENT");
    }
    calendar.push_str("END:VCALENDAR\r\n");
    calendar
}

fn write_line(output: &mut String, line: &str) {
    let mut bytes = 0;
    for c in line.chars() {
        let length = c.len_utf8();
        if bytes + length > 75 {
            output.push_str("\r\n ");
            bytes = 1;
        }
        output.push(c);
        bytes += length;
    }
    output.push_str("\r\n");
}

async fn openapi() -> Json<Value> {
    let page = |description: &str, item: Value| {
        json!({"get": {
            "summary": description,
            "parameters": [
                {"name": "limit", "in": "query", "schema": {"type": "integer", "minimum": 1, "maximum": 100, "default": 25}},
                {"name": "offset", "in": "query", "schema": {"type": "integer", "minimum": 0, "maximum": 10000, "default": 0}}
            ],
            "responses": {
                "200": {"description": "Page of public records", "content": {
                    "application/json": {"schema": {"type": "array", "items": item}}
                }},
                "400": {"description": "Invalid pagination"},
                "503": {"description": "The migration schema is unavailable"}
            }
        }})
    };
    Json(json!({
        "openapi": "3.1.0",
        "info": {"title": "aRPG Timeline", "version": "1.0.0"},
        "paths": {
            "/api/v1/arpg/games": page("List games", json!({
                "type": "object", "required": ["game_key", "name"],
                "properties": {"game_key": {"type": "string"}, "name": {"type": "string"}, "steam_app_id": {"type": ["string", "null"]}}
            })),
            "/api/v1/arpg/timeline": page("List seasons", json!({
                "type": "object", "required": ["id", "game_key", "game_name", "name"],
                "properties": {
                    "id": {"type": "string"}, "game_key": {"type": "string"}, "game_name": {"type": "string"}, "name": {"type": "string"},
                    "starts_at": {"type": ["string", "null"], "format": "date-time"}, "ends_at": {"type": ["string", "null"], "format": "date-time"}
                }
            })),
            "/api/public/arpg/calendar.ics": {"get": {"summary": "Download the public calendar", "responses": {
                "200": {"description": "Calendar", "content": {"text/calendar": {"schema": {"type": "string"}}}},
                "503": {"description": "The migration schema is unavailable"}
            }}}
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_escapes_text_and_folds_at_utf8_boundaries() {
        let seasons = [Season {
            id: "1".into(),
            game_key: "test".into(),
            game_name: "Game".into(),
            name: format!("A, B; C\\D\r\nATTENDEE:{}", "ąż".repeat(45)),
            starts_at: Some(Timestamp::unix_epoch()),
            ends_at: None,
        }];
        let calendar = render_calendar(&seasons, Timestamp::unix_epoch());
        assert!(calendar.contains("\r\nDTSTART:19700101T000000Z\r\n"));
        assert!(calendar.contains("A\\, B\\; C\\\\D\\nATTENDEE:"));
        assert!(calendar.lines().all(|line| line.len() <= 75));
        assert!(!calendar.contains("\r\nATTENDEE:"));
    }
}
