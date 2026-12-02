//! Games: create, join, start, list, snapshot, and the property actions. The service layer shared
//! by REST (now) and MCP (phase 4). Every action runs in one transaction with row locks.

pub mod auctions;
pub mod dev;
pub mod events;
pub mod game_over;
pub mod income;
pub mod lobbies;
pub mod market;
pub mod parcels;
pub mod penalties;
pub mod presence;
pub mod records;
pub mod rules;

mod actions;
mod lifecycle;

pub use actions::{Action, ActionResult, act};
pub use lifecycle::{
    GameSummary, Joined, NewGame, Snapshot, create_game, join_game, list_games, snapshot,
    start_game,
};
pub(crate) use lifecycle::{join_locked, log_join};

use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::property::{Property, property_columns};
use crate::entities::game::{Game, game_columns};
use crate::error::{ApiError, ApiResult};
use crate::parcel_api::ParcelApi;

// ---- shared helpers ----

pub async fn find_game(pool: &PgPool, game_id: Uuid) -> ApiResult<Game> {
    let sql = concat!("SELECT ", game_columns!(), " FROM game WHERE id = $1");
    sqlx::query_as(sql)
        .bind(game_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::not_found("No such game."))
}

pub async fn lock_game(tx: &mut PgConnection, game_id: Uuid) -> ApiResult<Game> {
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR UPDATE"
    );
    sqlx::query_as(sql)
        .bind(game_id)
        .fetch_optional(tx)
        .await?
        .ok_or_else(|| ApiError::not_found("No such game."))
}

/// The caller's player id in this game (403 if they don't play in it).
pub(crate) async fn member_id(pool: &PgPool, game_id: Uuid, account: &Account) -> ApiResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM game_player WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(account.id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "You're not in this game.",
            )
        })
}

/// Why a player id given by the caller isn't usable: it isn't a player of this game. Agents passed
/// their account id, or a player id from an earlier game; this names the fix.
pub(crate) fn no_such_player(player_id: Uuid) -> String {
    format!(
        "No player {player_id} in this game: use a player id from this game's get_game players \
         (ids change every game; an account id won't work)."
    )
}

pub(crate) async fn load_player(
    tx: &mut PgConnection,
    player_id: Uuid,
    lock: bool,
) -> ApiResult<Player> {
    let sql = if lock {
        concat!(
            "SELECT ",
            player_columns!(),
            player_from!(),
            "WHERE gp.id = $1 FOR UPDATE OF gp"
        )
    } else {
        concat!(
            "SELECT ",
            player_columns!(),
            player_from!(),
            "WHERE gp.id = $1"
        )
    };
    Ok(sqlx::query_as(sql).bind(player_id).fetch_one(tx).await?)
}

async fn load_property(
    tx: &mut PgConnection,
    game_id: Uuid,
    bbl: i64,
    lock: bool,
) -> ApiResult<Option<Property>> {
    let sql = if lock {
        concat!(
            "SELECT ",
            property_columns!(),
            " FROM game_property WHERE game_id = $1 AND bbl = $2 FOR UPDATE"
        )
    } else {
        concat!(
            "SELECT ",
            property_columns!(),
            " FROM game_property WHERE game_id = $1 AND bbl = $2"
        )
    };
    Ok(sqlx::query_as(sql)
        .bind(game_id)
        .bind(bbl)
        .fetch_optional(tx)
        .await?)
}

/// The street address for messages; falls back to the BBL so a parcel API hiccup doesn't block play.
async fn address_of(parcels: &dyn ParcelApi, game_id: Uuid, bbl: i64) -> String {
    match parcels.lookup(game_id, &[bbl]).await {
        Ok(found) => found.into_iter().next().map(|p| p.Address),
        Err(err) => {
            tracing::warn!(bbl, error = %err, "parcel lookup failed; using the BBL as the address");
            None
        }
    }
    .unwrap_or_else(|| format!("BBL {bbl}"))
}

/// The 404 for a BBL with no property in this game: a listing a market refresh took off (its
/// `property` event lists it in `market.removed`, until events are pruned), or one never in it.
pub(crate) async fn not_in_game(
    conn: &mut PgConnection,
    game_id: Uuid,
    bbl: i64,
    address: &str,
) -> ApiResult<ApiError> {
    let refreshed_off: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM game_event WHERE game_id = $1 AND type = 'property' \
         AND payload->'market'->'removed' @> jsonb_build_array($2::bigint))",
    )
    .bind(game_id)
    .bind(bbl)
    .fetch_one(conn)
    .await?;
    Ok(ApiError::not_found(if refreshed_off {
        format!("{address} is no longer on the market (a market refresh took it off).")
    } else {
        format!("{address} isn't in this game.")
    }))
}

/// Every balance change is a ledger row; `game_player.balance` is its running total.
pub async fn ledger(
    tx: &mut PgConnection,
    game_id: Uuid,
    player_id: Uuid,
    amount: i64,
    reason: &str,
    bbl: Option<i64>,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO ledger_entry (game_id, player_id, amount, reason, bbl) VALUES ($1, $2, $3, $4, $5)")
        .bind(game_id)
        .bind(player_id)
        .bind(amount)
        .bind(reason)
        .bind(bbl)
        .execute(tx)
        .await?;
    Ok(())
}

/// A news item, plus its `news` event for everyone in the game.
pub async fn post_news(
    tx: &mut PgConnection,
    game_id: Uuid,
    kind: &str,
    text: &str,
    actor: Option<Uuid>,
    bbl: Option<i64>,
) -> ApiResult<()> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO news_item (game_id, kind, text, actor_player_id, bbl) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(game_id)
    .bind(kind)
    .bind(text)
    .bind(actor)
    .bind(bbl)
    .fetch_one(&mut *tx)
    .await?;
    emit(
        tx,
        game_id,
        "news",
        json!({ "id": id, "kind": kind, "text": text }),
    )
    .await
}

/// A realtime event for everyone in the game (phase 3 adds the NOTIFY trigger and the listener).
pub async fn emit(
    tx: &mut PgConnection,
    game_id: Uuid,
    kind: &str,
    payload: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO game_event (game_id, type, payload) VALUES ($1, $2, $3)")
        .bind(game_id)
        .bind(kind)
        .bind(payload)
        .execute(tx)
        .await?;
    Ok(())
}

pub fn parcel_api_down(err: String) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::BAD_GATEWAY,
        "The parcel API is unavailable; try again.",
    )
    .log_as(format!("parcel API error: {err}"))
}
