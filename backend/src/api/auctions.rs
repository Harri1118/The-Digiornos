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
use crate::error::ApiResult;
use crate::game::auctions::{self, Auction, AuctionResult, Visibility};

#[derive(Deserialize)]
pub struct StartBody {
    pub bbl: i64,
    pub visibility: Visibility,
    #[serde(default)]
    pub invite_player_ids: Vec<Uuid>,
}

/// POST /games/{id}/auctions { bbl, visibility, invite_player_ids? }
pub async fn start(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<StartBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<AuctionResult>)> {
    let Path(id) = path?;
    let Json(body) = body?;
    let result = auctions::start(
        &state.pool,
        state.parcels.as_ref(),
        &current.account,
        id,
        body.bbl,
        body.visibility,
        &body.invite_player_ids,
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
pub struct InviteBody {
    pub player_ids: Vec<Uuid>,
}

/// POST /games/{id}/auctions/{aid}/invites { player_ids }
pub async fn invite(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<InviteBody>, JsonRejection>,
) -> ApiResult<Json<AuctionResult>> {
    let Path((id, aid)) = path?;
    let Json(body) = body?;
    Ok(Json(
        auctions::invite(
            &state.pool,
            &current.account,
            id,
            aid,
            &body.player_ids,
            Utc::now(),
        )
        .await?,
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
