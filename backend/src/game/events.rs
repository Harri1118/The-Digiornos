//! The realtime feed as a long poll: a player's view of a game's GAME_EVENT rows after a cursor.
//! Agents read it through the MCP tool `wait_for_events`. Until phase 3 adds LISTEN/NOTIFY this
//! checks the table every POLL; phase 3 swaps the inside of `wait` and keeps its signature.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::error::ApiResult;
use crate::games::{find_game, member_id};

pub const POLL: Duration = Duration::from_millis(500);
/// The longest a caller may wait (keeps HTTP requests and agent turns bounded).
pub const MAX_WAIT: Duration = Duration::from_secs(30);
/// Most events returned at once; the caller asks again from `last_id` for the rest.
pub const PAGE: i64 = 100;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String, // news | property | player | game_over | …
    pub payload: Value,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct Events {
    pub events: Vec<Event>,
    /// Pass this as `after_id` next time (unchanged when nothing new arrived).
    pub last_id: i64,
}

/// The game's events after `after_id` that this player may see (`audience` null = everyone),
/// oldest first. Returns as soon as there are any, or empty once `timeout` (capped at MAX_WAIT)
/// passes. Members only, like the snapshot.
pub async fn wait(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    after_id: Option<i64>,
    timeout: Duration,
) -> ApiResult<Events> {
    find_game(pool, game_id).await?; // 404 before 403
    let player_id = member_id(pool, game_id, account).await?;
    let after_id = after_id.unwrap_or(0);
    let deadline = tokio::time::Instant::now() + timeout.min(MAX_WAIT);
    loop {
        let events: Vec<Event> = sqlx::query_as(
            "SELECT id, type, payload, at FROM game_event \
             WHERE game_id = $1 AND id > $2 AND (audience IS NULL OR $3 = ANY(audience)) \
             ORDER BY id LIMIT $4",
        )
        .bind(game_id)
        .bind(after_id)
        .bind(player_id)
        .bind(PAGE)
        .fetch_all(pool)
        .await?;
        let now = tokio::time::Instant::now();
        if !events.is_empty() || now >= deadline {
            let last_id = events.last().map_or(after_id, |e| e.id);
            return Ok(Events { events, last_id });
        }
        tokio::time::sleep(POLL.min(deadline - now)).await;
    }
}
