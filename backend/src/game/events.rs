//! The realtime feed (tasks/contracts/realtime.md). Every committed GAME_EVENT row is announced by
//! the `game_event_notify` trigger (`pg_notify('game_events', id)`); one listener loads the row and
//! puts it on a process-wide broadcast `hub()`. The WebSocket (api/live.rs) and the MCP long poll
//! (`wait`, for `wait_for_events`) subscribe to it and filter by game + audience.
//!
//! The listener runs on its own thread with its own runtime and its own connection, so it works the
//! same under the server's runtime and under tests (each test has its own runtime).

use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::{PgListener, PgPoolOptions};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::error::ApiResult;
use crate::game::presence;
use crate::game::{find_game, member_id};

/// The longest a caller may wait (keeps HTTP requests and agent turns bounded).
pub const MAX_WAIT: Duration = Duration::from_secs(30);
/// Most events returned at once; the caller asks again from `last_id` for the rest.
pub const PAGE: i64 = 100;
/// Events older than this are deleted by the game-over loop.
pub const RETENTION: chrono::Duration = chrono::Duration::hours(1);
/// `wait` re-reads the table this often anyway, in case the listener is down (it never polls faster).
const SAFETY_RECHECK: Duration = Duration::from_secs(5);
/// Events a slow subscriber may fall behind by before it catches up from the table instead.
const HUB_CAPACITY: usize = 4096;
const CHANNEL: &str = "game_events";
/// A lobby was deleted (cancelled by its host, or not started in time): `{ reason, message }`.
/// Never a GAME_EVENT row (the game's deletion takes its rows): `announce`d straight to the hub.
pub const LOBBY_CLOSED: &str = "lobby_closed";

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String, // news | property | player | presence | game_over | …
    pub payload: Value,
    pub at: DateTime<Utc>,
}

/// A committed event as the listener broadcasts it: the row, with who may see it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LiveEvent {
    pub id: i64,
    pub game_id: Uuid,
    #[sqlx(rename = "type")]
    pub kind: String,
    pub payload: Value,
    pub audience: Option<Vec<Uuid>>, // None = everyone in the game
    pub at: DateTime<Utc>,
}

impl LiveEvent {
    pub fn visible_to(&self, game_id: Uuid, player_id: Uuid) -> bool {
        self.game_id == game_id
            && self
                .audience
                .as_ref()
                .is_none_or(|a| a.contains(&player_id))
    }
}

/// Every committed event, as soon as Postgres announces it.
pub fn hub() -> &'static broadcast::Sender<Arc<LiveEvent>> {
    static HUB: LazyLock<broadcast::Sender<Arc<LiveEvent>>> =
        LazyLock::new(|| broadcast::channel(HUB_CAPACITY).0);
    &HUB
}

/// Starts the listener (once per process; later calls do nothing).
pub fn start_listener(database_url: &str) {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let url = database_url.to_owned();
        std::thread::Builder::new()
            .name("game-events".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                runtime
                    .expect("listener runtime")
                    .block_on(listen_forever(url));
            })
            .expect("listener thread");
    });
}

/// LISTEN, and after any connection loss reconnect and catch up from the last id seen, so nothing
/// committed meanwhile is skipped.
async fn listen_forever(url: String) {
    let mut last_seen: Option<i64> = None;
    loop {
        match listen(&url, &mut last_seen).await {
            Ok(()) => tracing::warn!(
                last_event_id = last_seen,
                "game-events listener disconnected; reconnecting in 1 s"
            ),
            Err(err) => tracing::error!(
                last_event_id = last_seen,
                error = %crate::error::chain(&err),
                "game-events listener failed; reconnecting in 1 s"
            ),
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn listen(url: &str, last_seen: &mut Option<i64>) -> Result<(), sqlx::Error> {
    let pool = PgPoolOptions::new().max_connections(2).connect(url).await?;
    let mut listener = PgListener::connect_with(&pool).await?;
    listener.listen(CHANNEL).await?;
    // Listening before catching up: anything committed from here on is announced, and anything
    // committed while we were away is in the table.
    match *last_seen {
        None => {
            let latest = sqlx::query_scalar("SELECT COALESCE(max(id), 0) FROM game_event")
                .fetch_one(&pool)
                .await?;
            *last_seen = Some(latest);
            tracing::info!(last_event_id = latest, "game-events listener connected");
        }
        Some(after) => {
            let missed: Vec<LiveEvent> = sqlx::query_as(
                "SELECT id, game_id, type, payload, audience, at FROM game_event WHERE id > $1 ORDER BY id",
            )
            .bind(after)
            .fetch_all(&pool)
            .await?;
            tracing::info!(
                after_event_id = after,
                caught_up = missed.len(),
                "game-events listener reconnected"
            );
            for event in missed {
                publish(event, last_seen);
            }
        }
    }
    // try_recv returns None when the connection drops: start over (reconnect + catch up).
    while let Some(notification) = listener.try_recv().await? {
        let Ok(id) = notification.payload().parse::<i64>() else {
            continue;
        };
        let event: Option<LiveEvent> = sqlx::query_as(
            "SELECT id, game_id, type, payload, audience, at FROM game_event WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&pool)
        .await?;
        if let Some(event) = event {
            publish(event, last_seen);
        }
    }
    Ok(())
}

/// Puts an event on the hub without a GAME_EVENT row (LOBBY_CLOSED: its game is gone). Only this
/// process's sockets and waits get it; there's one process.
pub fn announce(event: LiveEvent) {
    let _ = hub().send(Arc::new(event));
}

fn publish(event: LiveEvent, last_seen: &mut Option<i64>) {
    *last_seen = Some(last_seen.unwrap_or(0).max(event.id));
    let _ = hub().send(Arc::new(event)); // no subscribers is fine
}

/// The events of `game_id` after `after_id` that `player_id` may see, oldest first (at most `limit`).
pub async fn visible_after(
    pool: &PgPool,
    game_id: Uuid,
    player_id: Uuid,
    after_id: i64,
    limit: i64,
) -> ApiResult<Vec<LiveEvent>> {
    Ok(sqlx::query_as(
        "SELECT id, game_id, type, payload, audience, at FROM game_event \
         WHERE game_id = $1 AND id > $2 AND (audience IS NULL OR $3 = ANY(audience)) ORDER BY id LIMIT $4",
    )
    .bind(game_id)
    .bind(after_id)
    .bind(player_id)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// Deletes events older than RETENTION: they're a short-lived feed, the snapshot is the state.
/// Called by the game-over loop.
pub async fn prune(pool: &PgPool, now: DateTime<Utc>) -> ApiResult<u64> {
    Ok(sqlx::query("DELETE FROM game_event WHERE at < $1")
        .bind(now - RETENTION)
        .execute(pool)
        .await?
        .rows_affected())
}

/// The highest event id in a game (0 if none): the snapshot's `last_event_id`.
pub async fn last_event_id(pool: &PgPool, game_id: Uuid) -> ApiResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT COALESCE(max(id), 0) FROM game_event WHERE game_id = $1")
            .bind(game_id)
            .fetch_one(pool)
            .await?,
    )
}

#[derive(Debug, Serialize)]
pub struct Events {
    pub events: Vec<Event>,
    /// Pass this as `after_id` next time: the last event this call covered, returned or skipped by
    /// the type filter (unchanged when nothing new arrived).
    pub last_id: i64,
}

/// Which event types a `wait` returns and wakes for. Skipped ones still advance `last_id`.
#[derive(Debug, Clone, Copy)]
pub enum Wanted<'a> {
    /// Only these types, plus `game_over` and `lobby_closed` (an agent must never sleep through
    /// the end).
    Only(&'a [String]),
    /// Every type but these (MCP agents by default: not `presence`, which is only noise to them;
    /// `AllBut(&[])` is every type).
    AllBut(&'a [&'a str]),
}

impl Wanted<'_> {
    fn wants(&self, kind: &str) -> bool {
        match self {
            Wanted::Only(kinds) => {
                kind == "game_over" || kind == LOBBY_CLOSED || kinds.iter().any(|k| k == kind)
            }
            Wanted::AllBut(kinds) => !kinds.contains(&kind),
        }
    }
}

/// The game's events after `after_id` that this player may see (`audience` null = everyone) and
/// `wanted` lets through, oldest first. Returns at once if there are any; otherwise wakes as soon as
/// one is committed, or returns empty once `timeout` (capped at MAX_WAIT) passes. Members only, like
/// the snapshot. While it waits, an agent counts as present (presence.rs).
pub async fn wait(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    after_id: Option<i64>,
    timeout: Duration,
    wanted: Wanted<'_>,
) -> ApiResult<Events> {
    find_game(pool, game_id).await?; // 404 before 403
    let player_id = member_id(pool, game_id, account).await?;
    let _waiting = presence::agent_waiting(account.id);
    // Everything up to `covered` has been looked at: returned, or skipped by `wanted`.
    let mut covered = after_id.unwrap_or(0);
    let deadline = tokio::time::Instant::now() + timeout.min(MAX_WAIT);
    // Subscribe before reading the table, so nothing committed in between is missed.
    let mut announced = hub().subscribe();
    loop {
        let mut found = Vec::new();
        loop {
            let page = visible_after(pool, game_id, player_id, covered, PAGE).await?;
            let more = page.len() as i64 == PAGE;
            for e in page {
                covered = e.id;
                if wanted.wants(&e.kind) {
                    found.push(Event {
                        id: e.id,
                        kind: e.kind,
                        payload: e.payload,
                        at: e.at,
                    });
                }
            }
            if !found.is_empty() || !more {
                break;
            }
        }
        let now = tokio::time::Instant::now();
        if !found.is_empty() || now >= deadline {
            return Ok(Events {
                events: found,
                last_id: covered,
            });
        }
        // Sleep until a relevant event is announced (or the safety re-check, or the deadline).
        let wake_at = deadline.min(now + SAFETY_RECHECK);
        loop {
            match tokio::time::timeout_at(wake_at, announced.recv()).await {
                // Not in the table (the game is gone): returned as it came.
                Ok(Ok(event))
                    if event.kind == LOBBY_CLOSED && event.visible_to(game_id, player_id) =>
                {
                    return Ok(Events {
                        events: vec![Event {
                            id: event.id,
                            kind: event.kind.clone(),
                            payload: event.payload.clone(),
                            at: event.at,
                        }],
                        last_id: event.id,
                    });
                }
                Ok(Ok(event))
                    if event.id > covered
                        && event.visible_to(game_id, player_id)
                        && wanted.wants(&event.kind) =>
                {
                    break;
                }
                Ok(Ok(_)) => continue,
                // Fell behind (or the hub closed): re-read the table.
                Ok(Err(_)) | Err(_) => break,
            }
        }
    }
}
