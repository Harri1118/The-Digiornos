//! A game's parcel details (address, borough, coordinates, shape…) for its members, so clients
//! never call the parcel API themselves. Only BBLs dealt in the game are answered: the backend
//! isn't an open door onto the catalogue.

use axum::http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

use super::{find_game, member_id};
use crate::entities::account::Account;
use crate::error::{ApiError, ApiResult};
use crate::parcel_api::{Parcel, ParcelApi};

/// At most this many BBLs per call (as the parcel API's own limit).
pub const MAX_BBLS: usize = 1000;

/// These BBLs' parcels (every field the parcel API sends), from the parcel store; BBLs that aren't
/// in this game are skipped.
pub async fn game_parcels(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    bbls: &[i64],
) -> ApiResult<Vec<Parcel>> {
    find_game(pool, game_id).await?;
    member_id(pool, game_id, account).await?;
    if bbls.len() > MAX_BBLS {
        return Err(ApiError::bad_request(format!(
            "At most {MAX_BBLS} BBLs per call."
        )));
    }
    let in_game: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT bbl FROM game_property WHERE game_id = $1 AND bbl = ANY($2)",
    )
    .bind(game_id)
    .bind(bbls)
    .fetch_all(pool)
    .await?;
    if in_game.is_empty() {
        return Ok(Vec::new());
    }
    parcels.lookup(game_id, &in_game).await.map_err(|err| {
        ApiError::new(StatusCode::BAD_GATEWAY, "Can't reach the parcel API.").log_as(format!(
            "parcel API lookup failed (game {game_id}, {} BBLs): {err}",
            in_game.len()
        ))
    })
}
