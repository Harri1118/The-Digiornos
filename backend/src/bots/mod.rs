//! Built-in bots (tasks/todo.md #6): rule-based players the server runs, so a game can be played
//! without other people or LLM agents. A lobby's host adds them (`add`, REST + MCP) and may remove
//! them before the start (`remove`). Each bot is a player of its own account of kind 'bot'
//! (`auth::bots`), made for that game and deleted with it, so every rule, cooldown and limit
//! treats it like any player: the loop (`play.rs`) calls the same game functions as REST and MCP.
//!
//! - `policy.rs`: what a bot does (pure, RNG injected); `lines.rs`: names, icons, canned lines.
//! - `play.rs`: the background loop (spawned in main).

pub mod lines;
pub mod play;
pub mod policy;

use rand::seq::SliceRandom;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::entities::game::{Game, LOBBY};
use crate::error::{ApiError, ApiResult};
use crate::game::game_over::{self, LobbyClosed};
use crate::game::{self, NewGame, emit, find_game, lock_game};
use crate::limits::MAX_BOTS;
use crate::parcel_api::ParcelApi;
use crate::social::name_list;

pub use policy::Difficulty;

#[derive(Debug, Serialize)]
pub struct Added {
    pub message: String,
    /// The new bot players (as in the snapshot's `players`, kind "bot").
    pub players: Vec<Player>,
}

fn forbidden(message: &str) -> ApiError {
    ApiError::new(axum::http::StatusCode::FORBIDDEN, message)
}

/// POST /games/{id}/bots: the host adds `count` bots to their lobby, each with a name and picture
/// no player in the game has, a starting property and the starting cash, like any join. All of
/// them or none (one transaction, holding the game's lock like a join).
pub async fn add(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    host: &Account,
    game_id: Uuid,
    count: i64,
    difficulty: Difficulty,
) -> ApiResult<Added> {
    if !(1..=MAX_BOTS).contains(&count) {
        return Err(ApiError::bad_request(format!(
            "Add between 1 and {MAX_BOTS} bots."
        )));
    }
    find_game(pool, game_id).await?; // 404 before 403
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if game.host_account_id != host.id {
        return Err(forbidden("Only the host can add bots."));
    }
    if game.status != LOBBY {
        return Err(ApiError::conflict("Bots can only be added in the lobby."));
    }
    let (names, bots): (Vec<String>, i64) = sqlx::query_as(
        "SELECT COALESCE(array_agg(lower(COALESCE(pr.display_name, a.username))), '{}'), \
                count(*) FILTER (WHERE a.kind = 'bot') \
         FROM game_player gp JOIN account a ON a.id = gp.account_id \
         LEFT JOIN profile pr ON pr.id = gp.character WHERE gp.game_id = $1",
    )
    .bind(game_id)
    .fetch_one(&mut *tx)
    .await?;
    if bots + count > MAX_BOTS {
        return Err(ApiError::conflict(format!(
            "A game can have at most {MAX_BOTS} bots ({bots} already in)."
        )));
    }
    let mut free: Vec<(&str, &str)> = lines::BOTS
        .iter()
        .copied()
        .filter(|(name, _)| !names.contains(&name.to_lowercase()))
        .collect();
    if (free.len() as i64) < count {
        // Only when humans took the bots' names: there are more names than MAX_BOTS.
        return Err(ApiError::conflict("No bot names left for this game."));
    }
    free.shuffle(&mut rand::rng());

    let mut joined = Vec::new();
    for (name, icon) in free.into_iter().take(count as usize) {
        let account = crate::auth::bots::create(&mut tx, name, icon).await?;
        let join = game::join_locked(&mut tx, parcels, &account, &game).await?;
        sqlx::query("INSERT INTO game_bot (player_id, game_id, difficulty) VALUES ($1, $2, $3)")
            .bind(join.player.id)
            .bind(game_id)
            .bind(difficulty.as_str())
            .execute(&mut *tx)
            .await?;
        joined.push((account, join));
    }
    tx.commit().await?;
    for (account, join) in &joined {
        game::log_join(join, account);
    }
    let players: Vec<Player> = joined.into_iter().map(|(_, j)| j.player).collect();
    let names: Vec<&str> = players.iter().map(|p| p.name.as_str()).collect();
    tracing::info!(%game_id, count, difficulty = difficulty.as_str(), "bots added");
    Ok(Added {
        message: format!("Added {} ({}).", name_list(&names), difficulty.as_str()),
        players,
    })
}

/// Bots in a quick game, and how well they play.
pub const QUICK_GAME_BOTS: i64 = 3;
pub const QUICK_GAME_DIFFICULTY: Difficulty = Difficulty::Normal;

/// POST /games/quick ("Play now"): a normal game (the default length and cash) hosted by the
/// caller, who joins it, with QUICK_GAME_BOTS bots, started at once. The same steps as the lobby
/// (create, join, add bots, start), so every rule and cap applies. If a step after the create
/// fails, the lobby is deleted again, so it doesn't count against the caller's caps.
pub async fn quick_game(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
) -> ApiResult<Game> {
    let game = game::create_game(pool, account, NewGame::default()).await?;
    let started = async {
        game::join_game(pool, parcels, account, game.id).await?;
        add(
            pool,
            parcels,
            account,
            game.id,
            QUICK_GAME_BOTS,
            QUICK_GAME_DIFFICULTY,
        )
        .await?;
        game::start_game(pool, parcels, account, game.id).await
    }
    .await;
    if started.is_err() {
        let closed = game_over::close_lobby(
            pool,
            parcels,
            game.id,
            None,
            LobbyClosed::Cancelled,
            chrono::Utc::now(),
        )
        .await;
        if let Err(err) = closed {
            tracing::error!(game_id = %game.id, error = %err, "deleting a failed quick game's lobby failed");
        }
    }
    let game = started?;
    tracing::info!(game_id = %game.id, account_id = %account.id, "quick game started");
    Ok(game)
}

/// DELETE /games/{id}/bots/{player_id}: the host takes a bot out of their lobby (its starting
/// property and its account go with it).
pub async fn remove(
    pool: &PgPool,
    host: &Account,
    game_id: Uuid,
    player_id: Uuid,
) -> ApiResult<String> {
    find_game(pool, game_id).await?;
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if game.host_account_id != host.id {
        return Err(forbidden("Only the host can remove bots."));
    }
    if game.status != LOBBY {
        return Err(ApiError::conflict(
            "The game has started: bots can only be removed in the lobby.",
        ));
    }
    let bot: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT a.id, a.username FROM game_bot gb JOIN game_player gp ON gp.id = gb.player_id \
         JOIN account a ON a.id = gp.account_id WHERE gb.player_id = $1 AND gb.game_id = $2",
    )
    .bind(player_id)
    .bind(game_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((account_id, name)) = bot else {
        return Err(ApiError::not_found(format!(
            "No bot {player_id} in this game: use a bot's player id from the game's players (kind \"bot\")."
        )));
    };
    // Its starting property (in the lobby it owns nothing else); the ledger and game_bot cascade.
    sqlx::query("DELETE FROM game_property WHERE game_id = $1 AND owner_player_id = $2")
        .bind(game_id)
        .bind(player_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM game_player WHERE id = $1")
        .bind(player_id)
        .execute(&mut *tx)
        .await?;
    crate::auth::bots::delete(&mut tx, &[account_id]).await?;
    emit(
        &mut tx,
        game_id,
        "player",
        json!({ "player_id": player_id, "left": true }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%game_id, %player_id, "bot removed");
    Ok(format!("Removed {name}."))
}
