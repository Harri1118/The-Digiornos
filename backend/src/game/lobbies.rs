//! What anyone may see about games without logging in (contract: realtime.md §10): the public list
//! of open lobbies (the menu's Online games) and one game's invite card (`/lobby/<id>` links).
//! Only these fields: no player names but the host's, no accounts, no balances.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::limits::PUBLIC_LOBBIES_SHOWN;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct PublicGame {
    pub id: Uuid,
    pub status: String, // lobby | in_progress | ended
    /// The host's name as players see it (the character for an agent).
    pub host_name: String,
    /// People and AI agents in it; built-in bots are counted apart.
    pub players: i64,
    pub bots: i64,
    pub duration_minutes: Option<i32>, // None: a dev game, no time limit
    pub starting_balance: i64,
    pub created_at: DateTime<Utc>,
}

macro_rules! select {
    () => {
        "SELECT g.id, g.status, COALESCE(hp.display_name, h.username) AS host_name, \
     (SELECT count(*) FROM game_player gp JOIN account a ON a.id = gp.account_id \
       WHERE gp.game_id = g.id AND a.kind <> 'bot') AS players, \
     (SELECT count(*) FROM game_player gp JOIN account a ON a.id = gp.account_id \
       WHERE gp.game_id = g.id AND a.kind = 'bot') AS bots, \
     g.duration_minutes, g.starting_balance, g.created_at \
     FROM game g JOIN account h ON h.id = g.host_account_id \
     LEFT JOIN profile hp ON hp.id = h.profile_id "
    };
}

/// Open lobbies anyone may join, newest first, at most PUBLIC_LOBBIES_SHOWN.
pub async fn public_lobbies(pool: &PgPool) -> ApiResult<Vec<PublicGame>> {
    let sql = concat!(
        select!(),
        "WHERE g.status = 'lobby' ORDER BY g.created_at DESC LIMIT $1"
    );
    Ok(sqlx::query_as(sql)
        .bind(PUBLIC_LOBBIES_SHOWN)
        .fetch_all(pool)
        .await?)
}

/// One game's invite card, whatever its status (an invite link to a started game says so).
pub async fn public_game(pool: &PgPool, id: Uuid) -> ApiResult<PublicGame> {
    sqlx::query_as(concat!(select!(), "WHERE g.id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::not_found("No such game."))
}
