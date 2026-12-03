use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    routing::post,
};
use serde::Deserialize;

use crate::web::{WebState, routes::ApiError};

use super::super::member_routes::{database, domain_error};
use super::{CraftPool, Item, MAX_ACTIONS, RollConstraint, RollOdds, Simulation, Step};

pub(in super::super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/public/poe2/craft/simulate/{class}", post(simulate))
        .route("/api/public/poe2/craft/odds/{class}", post(odds))
        .layer(DefaultBodyLimit::max(32 * 1024))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Simulate {
    item: Item,
    steps: Vec<Step>,
    seed: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Odds {
    item: Item,
    group: String,
    minimum_index: u16,
    cost: f64,
    #[serde(default)]
    constraint: RollConstraint,
}

async fn simulate(
    State(state): State<WebState>,
    Path(class): Path<String>,
    Json(input): Json<Simulate>,
) -> Result<Json<Simulation>, ApiError> {
    if input.steps.len() > MAX_ACTIONS || input.item.modifiers.len() > 6 {
        return Err(ApiError::bad_request(
            "Too many crafting steps or modifiers.",
        ));
    }
    let pool = reference(&state, &class).await?;
    pool.simulate(input.item, &input.steps, input.seed)
        .map(Json)
        .map_err(domain_error)
}

async fn odds(
    State(state): State<WebState>,
    Path(class): Path<String>,
    Json(input): Json<Odds>,
) -> Result<Json<RollOdds>, ApiError> {
    if input.item.modifiers.len() > 6 {
        return Err(ApiError::bad_request("Too many modifiers."));
    }
    let pool = reference(&state, &class).await?;
    pool.roll_odds(
        &input.item,
        &input.group,
        input.minimum_index,
        input.cost,
        input.constraint,
    )
    .map(Json)
    .map_err(domain_error)
}

async fn reference(state: &WebState, class: &str) -> Result<CraftPool, ApiError> {
    if !super::valid_key(class) {
        return Err(ApiError::bad_request("Invalid item class."));
    }
    CraftPool::from_reference(database(state)?, class)
        .await
        .map_err(|_| ApiError::internal("Could not load PoE2 crafting data"))?
        .ok_or_else(|| ApiError::not_found("No crafting pool for this item class."))
}
