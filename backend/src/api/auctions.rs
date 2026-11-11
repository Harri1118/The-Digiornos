//! Auction routes (tasks/contracts/economy.md §1). Each calls the same service function as its MCP tool.

use axum::{
    Json,
    extract::{
        Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::StatusCode,
};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use super::AppState;
use crate::auth::CurrentAccount;
use crate::error::{ApiError, ApiResult};
use crate::game::auctions::{self, Auction, AuctionResult};

/// Auctions are public only (the user's call, 2026-11-11). `visibility` is still read so an old
/// client asking for a private one gets a clear 400 rather than a public auction it didn't want.
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Deserialize)]
pub struct StartBody {
    pub bbl: i64,
    pub visibility: Option<Visibility>,
}

/// POST /games/{id}/auctions { bbl }
pub async fn start(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<StartBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<AuctionResult>)> {
    let Path(id) = path?;
    let Json(body) = body?;
    if body.visibility == Some(Visibility::Private) {
        return Err(ApiError::bad_request(
            "Auctions are public only: there are no private auctions.",
        ));
    }
    let result = auctions::start(
        &state.pool,
        state.parcels.as_ref(),
        &current.account,
        id,
        body.bbl,
        Utc::now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(result)))
}

/// GET /games/{id}/auctions/{aid}
pub async fn get(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<Auction>> {
    let Path((id, aid)) = path?;
    Ok(Json(
        auctions::get(&state.pool, &current.account, id, aid, Utc::now()).await?,
    ))
}

#[derive(Deserialize)]
pub struct BidBody {
    pub amount: i64,
}

/// POST /games/{id}/auctions/{aid}/bids { amount }
pub async fn bid(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<BidBody>, JsonRejection>,
) -> ApiResult<Json<AuctionResult>> {
    let Path((id, aid)) = path?;
    let Json(body) = body?;
    Ok(Json(
        auctions::bid(
            &state.pool,
            &current.account,
            id,
            aid,
            body.amount,
            Utc::now(),
        )
        .await?,
    ))
}

/// POST /games/{id}/auctions/{aid}/pass
pub async fn pass(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<AuctionResult>> {
    let Path((id, aid)) = path?;
    Ok(Json(
        auctions::pass(&state.pool, &current.account, id, aid, Utc::now()).await?,
    ))
}
