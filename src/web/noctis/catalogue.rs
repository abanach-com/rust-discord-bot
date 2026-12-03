use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use serde::Deserialize;
// Dynamic SQL interpolates only fixed application constants. Request values are bound.
use serde_json::Value;
use sqlx::AssertSqlSafe;

use crate::web::{WebState, routes::ApiError};

use super::{PageQuery, database, public_guild, store_error};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/public/poe2/{reference}", get(reference))
        .route("/api/public/poe2/tiers", get(tiers))
        .route("/api/public/poe2/meta/economy", get(economy))
        .route("/api/public/pob-builds", get(builds))
        .route("/api/public/pob-hub/builds/{id}/versions", get(versions))
        .route(
            "/api/public/pob-hub/builds/{id}/versions/{version}",
            get(version),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reference {
    Mods,
    Affixes,
    Currencies,
    Omens,
    Recipes,
    Builds,
    Meta,
}

async fn reference(
    State(state): State<WebState>,
    Path(kind): Path<Reference>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    let (table, order, projection) = match kind {
        Reference::Mods => (
            "poe2_mods",
            "legacy_id",
            "'key', mod_key, 'name', LEFT(mod_group, 200)",
        ),
        Reference::Affixes => (
            "poe2_affixes",
            "legacy_id",
            "'key', affix_key, 'name', LEFT(name, 200)",
        ),
        Reference::Currencies => (
            "poe2_currencies",
            "legacy_id",
            "'key', currency_key, 'name', LEFT(name, 200)",
        ),
        Reference::Omens => (
            "poe2_omens",
            "legacy_id",
            "'key', omen_key, 'name', LEFT(name, 200)",
        ),
        Reference::Recipes => (
            "poe2_recipes",
            "legacy_id",
            "'key', recipe_key, 'name', LEFT(recipe_key, 200),
             'ingredients', CASE WHEN OCTET_LENGTH(ingredients::TEXT) <= 4096 THEN ingredients END,
             'result', CASE WHEN OCTET_LENGTH(result::TEXT) <= 4096 THEN result END",
        ),
        Reference::Builds => (
            "poe2_build",
            "legacy_id",
            "'key', slug, 'name', LEFT(title, 200)",
        ),
        Reference::Meta => (
            "poe2_meta_league",
            "league",
            "'key', league, 'name', LEFT(display_name, 200), 'starts_at', starts_at, 'ends_at', ends_at",
        ),
    };
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object({projection}) FROM {table} ORDER BY {order} LIMIT $1 OFFSET $2",
    )))
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn tiers(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object('key', a.affix_key, 'name', LEFT(a.name, 200),
            'tier', t.tier, 'minimum_item_level', t.minimum_item_level,
            'stats', CASE WHEN OCTET_LENGTH(t.stats::TEXT) <= 4096 THEN t.stats END)
         FROM poe2_affix_tiers AS t JOIN poe2_affixes AS a ON a.legacy_id = t.affix_id
         ORDER BY t.affix_id, t.tier LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EconomyQuery {
    league: String,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn economy(
    State(state): State<WebState>,
    Query(query): Query<EconomyQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    if query.league.trim() != query.league
        || query.league.is_empty()
        || query.league.len() > 80
        || query.league.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "Specify a league name of 1–80 bytes.",
        ));
    }
    let (limit, offset) = PageQuery {
        limit: query.limit,
        offset: query.offset,
    }
    .bounds()?;
    sqlx::query_scalar(
        "WITH rates AS (
             SELECT rate_chaos FROM public.poe2_economy_meta
             WHERE league = $1 AND primary_currency = 'divine'
               AND rate_chaos > 0 AND rate_chaos < 'Infinity'::FLOAT8
             ORDER BY (market = $4) DESC, updated_at DESC LIMIT 1
         ), published AS (
             SELECT q.currency_id AS key, q.name,
                 CASE WHEN r.rate_chaos <= 1.7976931348623157e308 / GREATEST(q.divine, 1)
                      THEN q.divine * r.rate_chaos END AS price,
                 q.divine, q.volume, q.updated_at AS sampled_at
             FROM public.noctis_poe2_economy_quotes q LEFT JOIN rates r ON TRUE
             WHERE q.league_name = $1
         )
         SELECT to_jsonb(quote) FROM (
             SELECT key, name, price, divine, volume, sampled_at FROM published
             UNION ALL
             SELECT c.currency_key, LEFT(c.name, 200), e.price, NULL, NULL, e.sampled_at
             FROM public.poe2_economy_currency e JOIN public.poe2_currencies c ON c.legacy_id = e.currency_id
             WHERE e.league = $1 AND NOT EXISTS (SELECT 1 FROM published)
             ORDER BY volume DESC NULLS LAST, sampled_at DESC, key
             LIMIT $2 OFFSET $3
         ) AS quote",
    )
    .bind(query.league)
    .bind(limit)
    .bind(offset)
    .bind(crate::integrations::providers::gaming_hub::poe2_recurring::MARKET)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn builds(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    sqlx::query_scalar(
        "SELECT jsonb_build_object('id', legacy_id::text, 'game', game, 'title', LEFT(title, 200),
            'league', LEFT(league, 80), 'updated_at', updated_at)
         FROM pob_builds WHERE guild_id = $1 AND visibility = 'public'
         ORDER BY updated_at DESC, legacy_id DESC LIMIT $2 OFFSET $3",
    )
    .bind(public_guild()?)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn versions(
    State(state): State<WebState>,
    Path(id): Path<i64>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let (limit, offset) = page.bounds()?;
    if id <= 0 {
        return Err(ApiError::bad_request("Invalid build ID."));
    }
    sqlx::query_scalar(
        "SELECT jsonb_build_object('version', v.version, 'created_at', v.created_at)
         FROM pob_build_versions AS v JOIN pob_builds AS b
            ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
         WHERE b.guild_id = $1 AND b.legacy_id = $2 AND b.visibility = 'public'
         ORDER BY v.version DESC LIMIT $3 OFFSET $4",
    )
    .bind(public_guild()?)
    .bind(id)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

async fn version(
    State(state): State<WebState>,
    Path((id, version)): Path<(i64, i32)>,
) -> Result<Json<Value>, ApiError> {
    if id <= 0 || version <= 0 {
        return Err(ApiError::bad_request("Invalid build ID or version."));
    }
    sqlx::query_scalar(
        "SELECT jsonb_build_object('version', v.version, 'created_at', v.created_at,
            'build_code', v.build_code)
         FROM pob_build_versions AS v JOIN pob_builds AS b
            ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
         WHERE b.guild_id = $1 AND b.legacy_id = $2 AND v.version = $3
            AND b.visibility = 'public' AND OCTET_LENGTH(v.build_code) <= 524288",
    )
    .bind(public_guild()?)
    .bind(id)
    .bind(version)
    .fetch_optional(database(&state)?)
    .await
    .map_err(store_error)?
    .map(Json)
    .ok_or_else(|| ApiError::not_found("Build version was not found."))
}
