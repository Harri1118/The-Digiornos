//! `GET /games/{id}/live?token=<session>&after=<event id>`: the game's events over a WebSocket
//! (tasks/contracts/realtime.md §3). Replays what the player missed, sends `ready`, then streams
//! committed events from the listener's hub, filtered by game + audience. Problems are close
//! frames (4401 / 4403 / 4404), not HTTP errors: a browser can't read a failed handshake's status.

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::ws::{
    CloseFrame, Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection,
};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::AppState;
use crate::auth;
use crate::error::{ApiError, ApiResult};
use crate::game::events::{self, LiveEvent};
use crate::game::{find_game, member_id, presence};

pub const PING_EVERY: Duration = Duration::from_secs(25);
pub const PONG_TIMEOUT: Duration = Duration::from_secs(60);
const REPLAY_PAGE: i64 = 500;

/// Closes every socket with 1001 on shutdown, so open sockets don't hold up a redeploy.
static SHUTDOWN: LazyLock<CancellationToken> = LazyLock::new(CancellationToken::new);

pub fn shutdown() {
    SHUTDOWN.cancel();
}

#[derive(Deserialize)]
pub struct LiveQuery {
    pub token: Option<String>,
    pub after: Option<i64>,
}

/// One WebSocket frame: an event, or a control frame (`id: null`, e.g. `ready`).
#[derive(Serialize)]
struct Frame<'a> {
    id: Option<i64>,
    #[serde(rename = "type")]
    kind: &'a str,
    payload: &'a Value,
    created_at: DateTime<Utc>,
}

impl Frame<'_> {
    fn message(&self) -> Message {
        Message::Text(serde_json::to_string(self).unwrap_or_default().into())
    }
}

pub async fn live(
    State(state): State<AppState>,
    path: Result<Path<Uuid>, PathRejection>,
    Query(query): Query<LiveQuery>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let Path(game_id) = match path {
        Ok(path) => path,
        Err(rejection) => return ApiError::from(rejection).into_response(),
    };
    let Ok(upgrade) = upgrade else {
        return ApiError::bad_request("Connect with a WebSocket.").into_response();
    };
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t.trim().to_owned());
    let token = query.token.or(bearer);
    upgrade.on_upgrade(move |socket| serve(socket, state.pool, game_id, token, query.after))
}

/// Who's connecting, or the close frame that says why not.
async fn check(
    pool: &PgPool,
    game_id: Uuid,
    token: Option<String>,
) -> Result<(Uuid, Uuid), (u16, &'static str)> {
    const NOT_LOGGED_IN: (u16, &str) = (4401, "Not logged in.");
    let token = token.ok_or(NOT_LOGGED_IN)?;
    let account = match auth::account_for_token(pool, &token).await {
        Ok(Some(account)) => account,
        Ok(None) => return Err(NOT_LOGGED_IN),
        Err(_) => return Err((1011, "Internal error.")),
    };
    match find_game(pool, game_id).await {
        Ok(_) => {}
        Err(err) if err.status.as_u16() == 404 => return Err((4404, "No such game.")),
        Err(_) => return Err((1011, "Internal error.")),
    }
    match member_id(pool, game_id, &account).await {
        Ok(player_id) => Ok((player_id, account.id)),
        Err(err) if err.status.as_u16() == 403 => Err((4403, "You're not in this game.")),
        Err(_) => Err((1011, "Internal error.")),
    }
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

async fn serve(
    mut socket: WebSocket,
    pool: PgPool,
    game_id: Uuid,
    token: Option<String>,
    after: Option<i64>,
) {
    let (player_id, account_id) = match check(&pool, game_id, token).await {
        Ok(who) => who,
        Err((code, reason)) => return close(&mut socket, code, reason).await,
    };
    // Subscribe before replaying, so nothing committed in between is missed (`sent` drops repeats).
    let mut announced = events::hub().subscribe();
    presence::socket_opened(&pool, game_id, player_id, account_id).await;
    let (code, reason) = stream(
        &mut socket,
        &pool,
        &mut announced,
        game_id,
        player_id,
        after,
    )
    .await;
    presence::socket_closed(game_id, player_id);
    if code != 0 {
        close(&mut socket, code, reason).await;
    }
}

/// Replay, `ready`, then live until the socket ends. Returns the close frame to send (0 = none).
async fn stream(
    socket: &mut WebSocket,
    pool: &PgPool,
    announced: &mut tokio::sync::broadcast::Receiver<std::sync::Arc<LiveEvent>>,
    game_id: Uuid,
    player_id: Uuid,
    after: Option<i64>,
) -> (u16, &'static str) {
    let floor = after.unwrap_or(0);
    let mut sent: HashSet<i64> = HashSet::new();
    let mut last_id = floor;

    // 1. Replay (only when asked for: no `after` = live only).
    if after.is_some()
        && replay(
            socket,
            pool,
            game_id,
            player_id,
            floor,
            &mut sent,
            &mut last_id,
        )
        .await
        .is_err()
    {
        return (1011, "Internal error.");
    }
    // 2. Ready.
    let payload = json!({ "last_event_id": last_id });
    let ready = Frame {
        id: None,
        kind: "ready",
        payload: &payload,
        created_at: Utc::now(),
    };
    if socket.send(ready.message()).await.is_err() {
        return (0, "");
    }

    // 3. Live, with a ping every PING_EVERY (also when we check the game still exists).
    let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
    let mut last_pong = Instant::now();
    loop {
        tokio::select! {
            _ = SHUTDOWN.cancelled() => return (1001, "Server restarting."),
            message = socket.recv() => match message {
                Some(Ok(Message::Pong(_))) => last_pong = Instant::now(),
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return (0, ""),
                Some(Ok(_)) => {} // the client has nothing to say (contract: messages are ignored)
            },
            event = announced.recv() => match event {
                Ok(event) => {
                    if event.id > floor && event.visible_to(game_id, player_id) && sent.insert(event.id) {
                        last_id = last_id.max(event.id);
                        if socket.send(frame(&event)).await.is_err() {
                            return (0, "");
                        }
                    }
                }
                // Fell behind the hub: catch up from the table (`sent` skips what already went out).
                Err(RecvError::Lagged(_)) => {
                    if replay(socket, pool, game_id, player_id, floor, &mut sent, &mut last_id).await.is_err() {
                        return (1011, "Internal error.");
                    }
                }
                Err(RecvError::Closed) => return (1011, "Internal error."),
            },
            _ = ping.tick() => {
                if last_pong.elapsed() > PONG_TIMEOUT {
                    return (0, ""); // gone quiet: drop it
                }
                if matches!(find_game(pool, game_id).await, Err(err) if err.status.as_u16() == 404) {
                    return (4404, "No such game."); // torn down
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return (0, "");
                }
            }
        }
    }
}

fn frame(event: &LiveEvent) -> Message {
    Frame {
        id: Some(event.id),
        kind: &event.kind,
        payload: &event.payload,
        created_at: event.at,
    }
    .message()
}

/// Sends every visible event after `floor` not sent yet, oldest first.
async fn replay(
    socket: &mut WebSocket,
    pool: &PgPool,
    game_id: Uuid,
    player_id: Uuid,
    floor: i64,
    sent: &mut HashSet<i64>,
    last_id: &mut i64,
) -> ApiResult<()> {
    let mut cursor = floor;
    loop {
        let page = events::visible_after(pool, game_id, player_id, cursor, REPLAY_PAGE).await?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        cursor = last.id;
        for event in &page {
            if sent.insert(event.id) {
                *last_id = (*last_id).max(event.id);
                if socket.send(frame(event)).await.is_err() {
                    return Ok(()); // the socket is gone; the main loop notices
                }
            }
        }
        if (page.len() as i64) < REPLAY_PAGE {
            return Ok(());
        }
    }
}
