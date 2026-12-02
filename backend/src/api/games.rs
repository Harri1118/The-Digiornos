use axum::{
    Extension, Json,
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
use crate::bots::{self, Difficulty};
use crate::entities::game::Game;
use crate::error::{ApiError, ApiResult};
use crate::game::game_over::{self, FlipResult};
use crate::game::lobbies::{self, PublicGame};
use crate::game::{self, Action, ActionResult, GameSummary, Joined, NewGame, Snapshot};
use crate::limits::ClientIp;

/// POST /games → a lobby hosted by the caller (who still joins like everyone else).
pub async fn create(
    State(state): State<AppState>,
    current: CurrentAccount,
    body: Result<Json<NewGame>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Game>)> {
    let Json(new) = body?;
    let game = game::create_game(&state.pool, &current.account, new).await?;
    Ok((StatusCode::CREATED, Json(game)))
}

/// POST /games/quick ("Play now") → 201 the game, already started: hosted by the caller, who
/// plays it against bots::QUICK_GAME_BOTS bots.
pub async fn quick(
    State(state): State<AppState>,
    current: CurrentAccount,
) -> ApiResult<(StatusCode, Json<Game>)> {
    let game = bots::quick_game(&state.pool, state.parcels.as_ref(), &current.account).await?;
    Ok((StatusCode::CREATED, Json(game)))
}

/// GET /games: open lobbies + the caller's games.
pub async fn list(
    State(state): State<AppState>,
    current: CurrentAccount,
) -> ApiResult<Json<Vec<GameSummary>>> {
    Ok(Json(game::list_games(&state.pool, &current.account).await?))
}

/// GET /games/public (no login): open lobbies anyone may join, newest first.
pub async fn public_lobbies(
    State(state): State<AppState>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
) -> ApiResult<Json<Vec<PublicGame>>> {
    state.guard.public_lobbies(ip)?;
    Ok(Json(lobbies::public_lobbies(&state.pool).await?))
}

/// GET /games/{id}/public (no login): the game's invite card, whatever its status.
pub async fn public_game(
    State(state): State<AppState>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<PublicGame>> {
    state.guard.public_lobbies(ip)?;
    let Path(id) = path?;
    Ok(Json(lobbies::public_game(&state.pool, id).await?))
}

/// GET /games/{id}: the snapshot (members only).
pub async fn snapshot(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<Snapshot>> {
    let Path(id) = path?;
    Ok(Json(
        game::snapshot(&state.pool, &current.account, id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/parcels [BBLs] → those of the game's parcels, as the parcel API sends them.
pub async fn parcels(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<Vec<i64>>, JsonRejection>,
) -> ApiResult<Json<Vec<crate::parcel_api::Parcel>>> {
    let Path(id) = path?;
    let Json(bbls) = body?;
    Ok(Json(
        game::parcels::game_parcels(
            &state.pool,
            state.parcels.as_ref(),
            &current.account,
            id,
            &bbls,
        )
        .await?,
    ))
}

/// POST /games/{id}/join
pub async fn join(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<(StatusCode, Json<Joined>)> {
    let Path(id) = path?;
    let joined = game::join_game(&state.pool, state.parcels.as_ref(), &current.account, id).await?;
    Ok((StatusCode::CREATED, Json(joined)))
}

/// POST /games/{id}/start (host only)
pub async fn start(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<Game>> {
    let Path(id) = path?;
    Ok(Json(
        game::start_game(&state.pool, state.parcels.as_ref(), &current.account, id).await?,
    ))
}

/// POST /games/{id}/properties/{bbl}/{buy|sell|burn|invest}
pub async fn property_action(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, i64, String)>, PathRejection>,
) -> ApiResult<Json<ActionResult>> {
    let Path((id, bbl, action)) = path?;
    let action = match action.as_str() {
        "buy" => Action::Buy,
        "sell" => Action::Sell,
        "burn" => Action::Burn,
        "invest" => Action::Invest,
        _ => return Err(ApiError::not_found("not found")),
    };
    Ok(Json(
        game::act(
            &state.pool,
            state.parcels.as_ref(),
            &current.account,
            id,
            bbl,
            action,
            Utc::now(),
        )
        .await?,
    ))
}

#[derive(Deserialize)]
pub struct TransferBody {
    pub to_player_id: Uuid,
}

/// POST /games/{id}/properties/{bbl}/transfer { to_player_id }
pub async fn transfer(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, i64)>, PathRejection>,
    body: Result<Json<TransferBody>, JsonRejection>,
) -> ApiResult<Json<ActionResult>> {
    let Path((id, bbl)) = path?;
    let Json(TransferBody { to_player_id }) = body?;
    let action = Action::Transfer { to_player_id };
    Ok(Json(
        game::act(
            &state.pool,
            state.parcels.as_ref(),
            &current.account,
            id,
            bbl,
            action,
            Utc::now(),
        )
        .await?,
    ))
}

/// POST /games/{id}/flip: leave the game for good (you're out; the game may end).
pub async fn flip(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<FlipResult>> {
    let Path(id) = path?;
    Ok(Json(
        game_over::flip(&state.pool, &current.account, id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/cancel (host only, lobby only) → `{ message }`: the lobby is deleted and
/// everyone in it gets a `lobby_closed` event.
pub async fn cancel(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<serde_json::Value>> {
    let Path(id) = path?;
    let message = game_over::close_lobby(
        &state.pool,
        state.parcels.as_ref(),
        id,
        Some(&current.account),
        game_over::LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await?;
    Ok(Json(serde_json::json!({ "message": message })))
}

#[derive(Deserialize)]
pub struct AddBotsBody {
    /// How many (1 to limits::MAX_BOTS); default 1.
    pub count: Option<i64>,
    /// easy | normal | hard; default normal.
    #[serde(default)]
    pub difficulty: Difficulty,
}

/// POST /games/{id}/bots { count?, difficulty? } (host only, lobby only) → `{ message, players }`.
pub async fn add_bots(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<AddBotsBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<bots::Added>)> {
    let Path(id) = path?;
    let Json(body) = body?;
    let added = bots::add(
        &state.pool,
        state.parcels.as_ref(),
        &current.account,
        id,
        body.count.unwrap_or(1),
        body.difficulty,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(added)))
}

/// DELETE /games/{id}/bots/{player_id} (host only, lobby only) → `{ message }`.
pub async fn remove_bot(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<serde_json::Value>> {
    let Path((id, player_id)) = path?;
    let message = bots::remove(&state.pool, &current.account, id, player_id).await?;
    Ok(Json(serde_json::json!({ "message": message })))
}
