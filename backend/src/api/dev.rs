use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;

use super::AppState;
use crate::error::{ApiError, ApiResult};
use crate::game::dev::{self, DEFAULT_AMOUNT, DevProperty, MAX_AMOUNT};

#[derive(Deserialize)]
pub struct DevQuery {
    amount: Option<String>, // parsed here, so a bad value gets the same message as one out of range
}

/// GET /dev/properties?amount=10 (1–20): random parcels with random states for a dev game. No login:
/// dev games run in the browser, and nothing here touches a game.
pub async fn properties(
    State(state): State<AppState>,
    Query(query): Query<DevQuery>,
) -> ApiResult<Json<Vec<DevProperty>>> {
    let amount = match query.amount.as_deref() {
        None => DEFAULT_AMOUNT,
        Some(text) => text.trim().parse().map_err(|_| {
            ApiError::bad_request(format!("amount must be between 1 and {MAX_AMOUNT}."))
        })?,
    };
    Ok(Json(
        dev::dev_properties(state.parcels.as_ref(), amount).await?,
    ))
}
