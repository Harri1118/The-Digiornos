//! Direct messages (contract §2). One thread per pair of players per game; first contact is a
//! request with a short pitch, which the recipient accepts (the thread opens both ways) or
//! declines. DM rows stay for the whole game. Every event goes to the two players only.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    Act, Channel, ChatMessage, MessageKind, Roster, begin, check_body, emit_to, insert_message,
    last_message, member, pace, page_messages,
};
use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::error::{ApiError, ApiResult};

pub const MAX_PITCH: usize = 140;
/// After a decline, the turned-down player may ask again once this has passed.
pub const ASK_AGAIN_AFTER: Duration = Duration::seconds(10);

const REQUESTED: &str = "requested";
const ACCEPTED: &str = "accepted";
const DECLINED: &str = "declined";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ThreadRow {
    pub id: Uuid,
    pub requester_player_id: Uuid,
    pub recipient_player_id: Uuid,
    pub status: String,
    pub pitch: String,
    pub requested_at: DateTime<Utc>,
    pub answered_at: Option<DateTime<Utc>>,
}

macro_rules! thread_columns {
    () => {
        "id, requester_player_id, recipient_player_id, status, pitch, requested_at, answered_at"
    };
}

/// A thread as one of its two players sees it.
#[derive(Debug, Serialize)]
pub struct DmThread {
    pub id: Uuid,
    pub player_id: Uuid, // the other player
    pub requested_by: Uuid,
    pub status: String,
    pub pitch: String,
    pub requested_at: DateTime<Utc>,
    pub answered_at: Option<DateTime<Utc>>,
    pub last_message: Option<ChatMessage>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DmRequest {
    pub thread_id: Uuid,
    pub from_player_id: Uuid,
    pub pitch: String,
    pub requested_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct ThreadReply {
    pub message: String,
    pub thread: DmThread,
}

#[derive(Debug, Serialize)]
pub struct Sent {
    pub message: ChatMessage,
}

#[derive(Debug, Serialize)]
pub struct DmMessages {
    pub thread: Option<DmThread>,
    pub messages: Vec<ChatMessage>,
    pub next_before: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct Threads {
    pub threads: Vec<DmThread>,
}

async fn view(conn: &mut PgConnection, row: ThreadRow, me: Uuid) -> ApiResult<DmThread> {
    let last_message = last_message(conn, row.id).await?;
    let player_id = if row.requester_player_id == me {
        row.recipient_player_id
    } else {
        row.requester_player_id
    };
    Ok(DmThread {
        id: row.id,
        player_id,
        requested_by: row.requester_player_id,
        status: row.status,
        pitch: row.pitch,
        requested_at: row.requested_at,
        answered_at: row.answered_at,
        last_message,
    })
}

/// The thread between `a` and `b` in this game, whoever asked first.
async fn find(
    conn: &mut PgConnection,
    game_id: Uuid,
    a: Uuid,
    b: Uuid,
) -> ApiResult<Option<ThreadRow>> {
    let sql = concat!(
        "SELECT ",
        thread_columns!(),
        " FROM dm_thread WHERE game_id = $1 \
         AND LEAST(requester_player_id, recipient_player_id) = LEAST($2::uuid, $3::uuid) \
         AND GREATEST(requester_player_id, recipient_player_id) = GREATEST($2::uuid, $3::uuid)"
    );
    Ok(sqlx::query_as(sql)
        .bind(game_id)
        .bind(a)
        .bind(b)
        .fetch_optional(conn)
        .await?)
}

/// The other player (404 if they're not in this game, 409 if it's you).
fn other<'r>(roster: &'r Roster, me: &Player, player_id: Uuid) -> ApiResult<&'r Player> {
    let other = roster
        .get(player_id)
        .ok_or_else(|| ApiError::not_found("No such player."))?;
    if other.id == me.id {
        return Err(ApiError::conflict("Pick another player to talk to."));
    }
    Ok(other)
}

/// The accepted thread `me` may write in, or why not (contract §2, send).
pub(super) async fn open_thread(
    act: &mut Act,
    game_id: Uuid,
    player_id: Uuid,
) -> ApiResult<(ThreadRow, Uuid)> {
    let other = other(&act.roster, &act.me, player_id)?;
    let (name, other_id) = (other.name.clone(), other.id);
    let me = act.me.id;
    let thread = find(&mut act.tx, game_id, me, other_id).await?;
    let Some(thread) = thread else {
        return Err(ApiError::conflict(format!(
            "You haven't talked to {name} yet: send a DM request with a short pitch first."
        )));
    };
    let mine = thread.requester_player_id == me;
    match (thread.status.as_str(), mine) {
        (ACCEPTED, _) => Ok((thread, other_id)),
        (REQUESTED, true) => Err(ApiError::conflict(format!(
            "Waiting for {name} to accept your request."
        ))),
        (REQUESTED, false) => Err(ApiError::conflict(format!(
            "{name} asked to talk to you: accept or decline their request first."
        ))),
        (_, true) => Err(ApiError::conflict(format!(
            "{name} turned you down: send them a new DM request to talk."
        ))),
        (_, false) => Err(ApiError::conflict(format!(
            "You turned {name} down: send them a DM request to talk."
        ))),
    }
}

/// The `chat` event for a DM: the two players only.
pub(super) async fn emit_chat(
    conn: &mut PgConnection,
    game_id: Uuid,
    thread_id: Uuid,
    pair: [Uuid; 2],
    message: &ChatMessage,
) -> ApiResult<()> {
    emit_to(
        conn,
        game_id,
        "chat",
        json!({ "channel": "dm", "thread_id": thread_id, "player_ids": pair, "message": message }),
        Some(&pair),
    )
    .await
}

/// POST /games/:id/dms/:player_id/request
pub async fn request(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    pitch: &str,
    now: DateTime<Utc>,
) -> ApiResult<ThreadReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let pitch = pitch.trim();
    if pitch.is_empty() {
        return Err(ApiError::bad_request(
            "Add a short pitch: what's the business?",
        ));
    }
    if pitch.chars().count() > MAX_PITCH {
        return Err(ApiError::bad_request("Keep the pitch to 140 characters."));
    }
    let other = other(&act.roster, &act.me, player_id)?;
    let (name, them) = (other.name.clone(), other.id);
    if other.out_reason.is_some() {
        return Err(ApiError::conflict(format!("{name} is out of the game.")));
    }
    let me = act.me.id;
    let existing = find(&mut act.tx, game_id, me, them).await?;
    // Some(id): a declined thread, reopened as a new request from you.
    let reopen = match existing {
        None => None,
        Some(t) => match (t.status.as_str(), t.requester_player_id == me) {
            (ACCEPTED, _) => {
                return Err(ApiError::conflict(format!(
                    "You're already talking to {name}."
                )));
            }
            (REQUESTED, true) => {
                return Err(ApiError::conflict(format!(
                    "You already asked {name}: wait for an answer."
                )));
            }
            (REQUESTED, false) => {
                return Err(ApiError::conflict(format!(
                    "{name} already asked to talk to you: accept or decline their request."
                )));
            }
            // They turned you down: you may ask again 10 s after the decline.
            (_, true) => {
                let wait = t.answered_at.unwrap_or(t.requested_at) + ASK_AGAIN_AFTER - now;
                if wait > Duration::zero() {
                    return Err(ApiError::new(
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                        format!(
                            "{name} turned you down: you can ask again in {}.",
                            super::seconds(wait)
                        ),
                    ));
                }
                Some(t.id)
            }
            // You turned them down: you can ask them any time.
            (_, false) => Some(t.id),
        },
    };
    pace::take_turn(&mut act.tx, account, now).await?;
    let sql = match reopen {
        None => concat!(
            "INSERT INTO dm_thread (requester_player_id, recipient_player_id, pitch, requested_at, game_id) \
             VALUES ($1, $2, $3, $4, $5) RETURNING ",
            thread_columns!()
        ),
        Some(_) => concat!(
            "UPDATE dm_thread SET requester_player_id = $1, recipient_player_id = $2, pitch = $3, \
             requested_at = $4, status = 'requested', answered_at = NULL WHERE id = $5 RETURNING ",
            thread_columns!()
        ),
    };
    let row: ThreadRow = sqlx::query_as(sql)
        .bind(me)
        .bind(them)
        .bind(pitch)
        .bind(now)
        .bind(reopen.unwrap_or(game_id)) // $5: the game (new thread) or the thread (reopened)
        .fetch_one(&mut *act.tx)
        .await?;
    emit_to(
        &mut act.tx,
        game_id,
        "dm_request",
        json!({ "thread_id": row.id, "from_player_id": me, "to_player_id": them, "pitch": pitch,
                "requested_at": row.requested_at }),
        Some(&[me, them]),
    )
    .await?;
    let thread = view(&mut act.tx, row, me).await?;
    act.tx.commit().await?;
    Ok(ThreadReply {
        message: format!("Request sent to {name}."),
        thread,
    })
}

/// POST /games/:id/dms/:player_id/accept|decline (`:player_id` asked you).
pub async fn answer(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    accept: bool,
    now: DateTime<Utc>,
) -> ApiResult<ThreadReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let other = other(&act.roster, &act.me, player_id)?;
    let (name, them) = (other.name.clone(), other.id);
    let me = act.me.id;
    let pending = find(&mut act.tx, game_id, me, them)
        .await?
        .filter(|t| t.status == REQUESTED && t.recipient_player_id == me);
    let Some(thread) = pending else {
        return Err(ApiError::conflict(format!(
            "{name} hasn't asked to talk to you."
        )));
    };
    let status = if accept { ACCEPTED } else { DECLINED };
    let sql = concat!(
        "UPDATE dm_thread SET status = $2, answered_at = $3 WHERE id = $1 RETURNING ",
        thread_columns!()
    );
    let row: ThreadRow = sqlx::query_as(sql)
        .bind(thread.id)
        .bind(status)
        .bind(now)
        .fetch_one(&mut *act.tx)
        .await?;
    emit_to(
        &mut act.tx,
        game_id,
        "dm_answer",
        json!({ "thread_id": row.id, "from_player_id": them, "to_player_id": me, "status": status }),
        Some(&[them, me]),
    )
    .await?;
    let thread = view(&mut act.tx, row, me).await?;
    act.tx.commit().await?;
    let message = if accept {
        format!("You're talking to {name} now.")
    } else {
        format!("You turned {name} down.")
    };
    Ok(ThreadReply { message, thread })
}

/// POST /games/:id/dms/:player_id/messages (an accepted thread only).
pub async fn send(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    kind: MessageKind,
    body: &str,
    now: DateTime<Utc>,
) -> ApiResult<Sent> {
    let mut act = begin(pool, account, game_id, now).await?;
    let (kind, body) = check_body(kind, body)?;
    let (thread, them) = open_thread(&mut act, game_id, player_id).await?;
    pace::take_turn(&mut act.tx, account, now).await?;
    let me = act.me.id;
    let message = insert_message(
        &mut act.tx,
        game_id,
        me,
        Channel::Dm(thread.id),
        (kind, Some(body), None),
        now,
    )
    .await?;
    emit_chat(&mut act.tx, game_id, thread.id, [me, them], &message).await?;
    act.tx.commit().await?;
    Ok(Sent { message })
}

/// GET /games/:id/dms/:player_id/messages
pub async fn messages(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    before: Option<Uuid>,
    limit: Option<i64>,
) -> ApiResult<DmMessages> {
    let me = member(pool, account, game_id).await?;
    let mut conn = pool.acquire().await?;
    let roster = Roster::load(&mut conn, game_id).await?;
    let me_player = roster.get(me).expect("a member");
    let them = other(&roster, me_player, player_id)?.id;
    let Some(row) = find(&mut conn, game_id, me, them).await? else {
        if before.is_some() {
            return Err(super::bad_cursor());
        }
        super::page_limit(limit)?;
        return Ok(DmMessages {
            thread: None,
            messages: Vec::new(),
            next_before: None,
        });
    };
    let (messages, next_before) =
        page_messages(&mut conn, Channel::Dm(row.id), before, limit).await?;
    Ok(DmMessages {
        thread: Some(view(&mut conn, row, me).await?),
        messages,
        next_before,
    })
}

/// GET /games/:id/dms: every thread you're in, most recent activity first.
pub async fn list(pool: &PgPool, account: &Account, game_id: Uuid) -> ApiResult<Threads> {
    let me = member(pool, account, game_id).await?;
    let mut conn = pool.acquire().await?;
    let sql = concat!(
        "SELECT ",
        thread_columns!(),
        " FROM dm_thread WHERE game_id = $1 AND (requester_player_id = $2 OR recipient_player_id = $2)"
    );
    let rows: Vec<ThreadRow> = sqlx::query_as(sql)
        .bind(game_id)
        .bind(me)
        .fetch_all(&mut *conn)
        .await?;
    let mut threads = Vec::with_capacity(rows.len());
    for row in rows {
        threads.push(view(&mut conn, row, me).await?);
    }
    let activity = |t: &DmThread| {
        t.last_message
            .as_ref()
            .map_or(t.requested_at, |m| m.sent_at.max(t.requested_at))
    };
    threads.sort_by_key(|t| std::cmp::Reverse(activity(t)));
    Ok(Threads { threads })
}

/// Pending requests to `me` (the snapshot's `my_invites.dms`).
pub async fn requests_to(
    conn: &mut PgConnection,
    game_id: Uuid,
    me: Uuid,
) -> ApiResult<Vec<DmRequest>> {
    Ok(sqlx::query_as(
        "SELECT id AS thread_id, requester_player_id AS from_player_id, pitch, requested_at FROM dm_thread \
         WHERE game_id = $1 AND recipient_player_id = $2 AND status = 'requested' ORDER BY requested_at",
    )
    .bind(game_id)
    .bind(me)
    .fetch_all(conn)
    .await?)
}
