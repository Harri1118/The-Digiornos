//! Presence (tasks/contracts/realtime.md): whether a player's live connection to the game is up
//! (Active) or severed (Disconnected). A connection state only: Disconnected doesn't take anyone
//! out of the game (that's Flip / debt, game_over.rs). A human is online while
//! one of their WebSockets to the game is open (and for SOCKET_GRACE after the last one closes, so a
//! reconnect doesn't flicker); an agent while a `wait_for_events` call is open or for AGENT_IDLE
//! after its last MCP call. Changes go out as public `presence` events and show in the snapshot.
//!
//! Kept in memory: the backend runs as a single instance (Railway), and presence after a restart
//! starts empty, which is right: nobody is connected to a fresh process.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use tokio::time::Instant;
use uuid::Uuid;

use crate::game::emit;

pub const SOCKET_GRACE: Duration = Duration::from_secs(15);
pub const AGENT_IDLE: Duration = Duration::from_secs(60);
pub const SWEEP: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Sockets {
    open: usize,
    closed_at: Option<Instant>,
}

#[derive(Default)]
struct Agent {
    waits: usize,
    last_call: Option<Instant>,
}

#[derive(Default)]
struct Tracker {
    sockets: HashMap<(Uuid, Uuid), Sockets>, // (game, player)
    agents: HashMap<Uuid, Agent>,            // account
    /// Players announced online, by (game, player) → their account.
    online: HashMap<(Uuid, Uuid), Uuid>,
}

impl Tracker {
    fn is_online(&self, game_id: Uuid, player_id: Uuid, account_id: Uuid, now: Instant) -> bool {
        let socket = self.sockets.get(&(game_id, player_id)).is_some_and(|s| {
            s.open > 0
                || s.closed_at
                    .is_some_and(|at| now.duration_since(at) < SOCKET_GRACE)
        });
        let agent = self.agents.get(&account_id).is_some_and(|a| {
            a.waits > 0
                || a.last_call
                    .is_some_and(|at| now.duration_since(at) < AGENT_IDLE)
        });
        socket || agent
    }
}

fn tracker() -> std::sync::MutexGuard<'static, Tracker> {
    static TRACKER: LazyLock<Mutex<Tracker>> = LazyLock::new(Default::default);
    TRACKER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Posts a `presence` event (public). A game that's gone by now just gets nothing.
async fn announce(pool: &PgPool, game_id: Uuid, player_id: Uuid, online: bool) {
    let result = async {
        let mut conn = pool.acquire().await?;
        emit(
            &mut conn,
            game_id,
            "presence",
            json!({ "player_id": player_id, "online": online }),
        )
        .await
    }
    .await;
    match result {
        Ok(()) => tracing::debug!(%game_id, %player_id, online, "presence changed"),
        Err(err) => {
            tracing::error!(%game_id, %player_id, online, error = %err, "presence event failed")
        }
    }
}

/// Marks these players online and announces the ones that weren't (decided under the lock, so two
/// sockets opening at once announce once).
async fn come_online(pool: &PgPool, players: Vec<(Uuid, Uuid, Uuid)>) {
    let newly: Vec<(Uuid, Uuid)> = {
        let mut t = tracker();
        players
            .into_iter()
            .filter(|(game, player, account)| t.online.insert((*game, *player), *account).is_none())
            .map(|(game, player, _)| (game, player))
            .collect()
    };
    for (game_id, player_id) in newly {
        announce(pool, game_id, player_id, true).await;
    }
}

/// A WebSocket for this player opened.
pub async fn socket_opened(pool: &PgPool, game_id: Uuid, player_id: Uuid, account_id: Uuid) {
    {
        let mut t = tracker();
        let s = t.sockets.entry((game_id, player_id)).or_default();
        s.open += 1;
        s.closed_at = None;
    }
    come_online(pool, vec![(game_id, player_id, account_id)]).await;
}

/// A WebSocket for this player closed (they stay online for SOCKET_GRACE).
pub fn socket_closed(game_id: Uuid, player_id: Uuid) {
    let mut t = tracker();
    if let Some(s) = t.sockets.get_mut(&(game_id, player_id)) {
        s.open = s.open.saturating_sub(1);
        if s.open == 0 {
            s.closed_at = Some(Instant::now());
        }
    }
}

/// An MCP call by this account: online in every game it's playing.
pub async fn agent_called(pool: &PgPool, account_id: Uuid) {
    tracker().agents.entry(account_id).or_default().last_call = Some(Instant::now());
    let games: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT gp.game_id, gp.id FROM game_player gp JOIN game g ON g.id = gp.game_id \
         WHERE gp.account_id = $1 AND g.status <> 'ended'",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    come_online(
        pool,
        games
            .into_iter()
            .map(|(game, player)| (game, player, account_id))
            .collect(),
    )
    .await;
}

/// Held while a `wait_for_events` call is open: the agent counts as present until it's dropped.
pub struct Waiting(Uuid);

pub fn agent_waiting(account_id: Uuid) -> Waiting {
    tracker().agents.entry(account_id).or_default().waits += 1;
    Waiting(account_id)
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut t = tracker();
        let agent = t.agents.entry(self.0).or_default();
        agent.waits = agent.waits.saturating_sub(1);
        agent.last_call = Some(Instant::now()); // idle time counts from the end of the wait
    }
}

/// An agent logged out: its connection is severed now (announced right away).
pub async fn agent_logged_out(pool: &PgPool, account_id: Uuid) {
    let games: Vec<Uuid> = {
        let mut t = tracker();
        t.agents.remove(&account_id);
        t.online
            .iter()
            .filter(|(_, account)| **account == account_id)
            .map(|((game, _), _)| *game)
            .collect()
    };
    for game_id in games {
        sweep(pool, Instant::now(), Some(game_id)).await;
    }
}

/// Whether a player is online now (the snapshot's `online`).
pub fn is_online(game_id: Uuid, player_id: Uuid, account_id: Uuid) -> bool {
    tracker().is_online(game_id, player_id, account_id, Instant::now())
}

/// Announces everyone who went offline (in one game, or all games), as of `now`.
/// The loop calls it every SWEEP; tests call it for their own game with a later `now`.
pub async fn sweep(pool: &PgPool, now: Instant, only_game: Option<Uuid>) {
    let gone: Vec<(Uuid, Uuid)> = {
        let mut t = tracker();
        let gone: Vec<(Uuid, Uuid)> = t
            .online
            .iter()
            .filter(|((game, player), account)| {
                only_game.is_none_or(|g| g == *game) && !t.is_online(*game, *player, **account, now)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in &gone {
            t.online.remove(key);
            if t.sockets.get(key).is_some_and(|s| s.open == 0) {
                t.sockets.remove(key);
            }
        }
        gone
    };
    for (game_id, player_id) in gone {
        announce(pool, game_id, player_id, false).await;
    }
}

/// The background task (spawned in main).
pub async fn run(pool: PgPool) {
    let mut every = tokio::time::interval(SWEEP);
    loop {
        every.tick().await;
        crate::logging::tick("presence", sweep(&pool, Instant::now(), None)).await;
    }
}
