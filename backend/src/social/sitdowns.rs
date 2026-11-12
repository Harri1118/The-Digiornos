//! Sitdowns (contract §3): group meetings. The caller invites at least 2 other players (jailed
//! players can't call, be invited or join); invitees accept or decline; joined members chat and
//! may leave at any time ("X has joined / has left the sit-down." lines in the chat). Only the
//! caller Salutes, which ends it for everyone and deletes its messages. It also ends by itself
//! when nobody but the caller is left in it or still asked, and when the caller goes out of the
//! game (a DB trigger on `game_player.out_reason`, migration 25, so every way out is covered).

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    Act, Channel, ChatMessage, MessageKind, begin, check_body, emit_to, insert_message, member,
    name_list, pace, page_messages,
};
use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::error::{ApiError, ApiResult};
use crate::game::rules::{JAIL_MESSAGE, is_jailed};
use crate::game::{no_such_player, post_news};

pub const MIN_SITDOWN_PLAYERS: usize = 2;

const INVITED: &str = "invited";
const JOINED: &str = "joined";
const DECLINED: &str = "declined";
const LEFT: &str = "left";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Member {
    pub player_id: Uuid,
    pub status: String, // invited | joined | declined | left
}

#[derive(Debug, Clone, Serialize)]
pub struct Sitdown {
    pub id: Uuid,
    pub caller_player_id: Uuid,
    pub crew_only: bool,
    pub started_at: DateTime<Utc>,
    pub members: Vec<Member>, // the caller included ("joined"), by name
    #[serde(skip)]
    pub ended_at: Option<DateTime<Utc>>,
}

impl Sitdown {
    fn status_of(&self, player: Uuid) -> Option<&str> {
        self.members
            .iter()
            .find(|m| m.player_id == player)
            .map(|m| m.status.as_str())
    }

    /// Members still in it or still asked (the audience of most sitdown events).
    fn active(&self) -> Vec<Uuid> {
        self.members
            .iter()
            .filter(|m| m.status == INVITED || m.status == JOINED)
            .map(|m| m.player_id)
            .collect()
    }

    fn set_status(&mut self, player: Uuid, status: &str) {
        for m in &mut self.members {
            if m.player_id == player {
                m.status = status.to_string();
            }
        }
    }

    fn joined(&self) -> Vec<Uuid> {
        self.members
            .iter()
            .filter(|m| m.status == JOINED)
            .map(|m| m.player_id)
            .collect()
    }
}

#[derive(Debug, Serialize)]
pub struct SitdownReply {
    pub message: String,
    pub sitdown: Sitdown,
}

#[derive(Debug, Serialize)]
pub struct Said {
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct SitdownMessages {
    pub sitdown: Sitdown,
    pub messages: Vec<ChatMessage>,
    pub next_before: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct SitdownRow {
    id: Uuid,
    caller_player_id: Uuid,
    crew_only: bool,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
}

async fn with_members(conn: &mut PgConnection, row: SitdownRow) -> ApiResult<Sitdown> {
    let members = sqlx::query_as(
        "SELECT sm.player_id, sm.status FROM sitdown_member sm \
         JOIN game_player gp ON gp.id = sm.player_id JOIN account a ON a.id = gp.account_id \
         LEFT JOIN profile pr ON pr.id = gp.character \
         WHERE sm.sitdown_id = $1 ORDER BY COALESCE(pr.display_name, a.username)",
    )
    .bind(row.id)
    .fetch_all(conn)
    .await?;
    Ok(Sitdown {
        id: row.id,
        caller_player_id: row.caller_player_id,
        crew_only: row.crew_only,
        started_at: row.started_at,
        members,
        ended_at: row.ended_at,
    })
}

/// The sitdown, if it's in this game and `me` was invited to it (404 otherwise: non-members
/// can't probe), and isn't over.
async fn load(
    conn: &mut PgConnection,
    game_id: Uuid,
    sitdown_id: Uuid,
    me: Uuid,
) -> ApiResult<Sitdown> {
    let row: Option<SitdownRow> = sqlx::query_as(
        "SELECT id, caller_player_id, crew_only, started_at, ended_at FROM sitdown \
         WHERE id = $1 AND game_id = $2",
    )
    .bind(sitdown_id)
    .bind(game_id)
    .fetch_optional(&mut *conn)
    .await?;
    let no_such = || ApiError::not_found("No such sitdown.");
    let sitdown = with_members(conn, row.ok_or_else(no_such)?).await?;
    if sitdown.status_of(me).is_none() {
        return Err(no_such());
    }
    if sitdown.ended_at.is_some() {
        return Err(ApiError::conflict("That sitdown is over."));
    }
    Ok(sitdown)
}

/// Reading or writing its chat, or leaving: joined members only (declined / left ones get a 404).
fn require_joined(sitdown: &Sitdown, me: Uuid) -> ApiResult<()> {
    match sitdown.status_of(me) {
        Some(JOINED) => Ok(()),
        Some(INVITED) => Err(ApiError::conflict("Join the sitdown first.")),
        _ => Err(ApiError::not_found("No such sitdown.")),
    }
}

/// The open sitdown `act.me` may post in (a status card shared there uses it too).
pub(super) async fn open_for_send(
    act: &mut Act,
    game_id: Uuid,
    sitdown_id: Uuid,
) -> ApiResult<Sitdown> {
    let sitdown = load(&mut act.tx, game_id, sitdown_id, act.me.id).await?;
    require_joined(&sitdown, act.me.id)?;
    Ok(sitdown)
}

/// The `chat` event for a sitdown: its joined members only.
pub(super) async fn emit_chat(
    conn: &mut PgConnection,
    game_id: Uuid,
    sitdown: &Sitdown,
    message: &ChatMessage,
) -> ApiResult<()> {
    emit_to(
        conn,
        game_id,
        "chat",
        json!({ "channel": "sitdown", "sitdown_id": sitdown.id, "message": message }),
        Some(&sitdown.joined()),
    )
    .await
}

/// "X has joined the sit-down." / "X has left the sit-down.": a `system` line in its chat, seen
/// by the joined members and by `actor`.
async fn system_line(
    conn: &mut PgConnection,
    game_id: Uuid,
    sitdown: &Sitdown,
    actor: &Player,
    text: String,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let message = insert_message(
        &mut *conn,
        game_id,
        actor.id,
        Channel::Sitdown(sitdown.id),
        ("system", Some(text), None),
        now,
    )
    .await?;
    let mut audience = sitdown.joined();
    if !audience.contains(&actor.id) {
        audience.push(actor.id);
    }
    emit_to(
        conn,
        game_id,
        "chat",
        json!({ "channel": "sitdown", "sitdown_id": sitdown.id, "message": message }),
        Some(&audience),
    )
    .await
}

/// A member's status changed (`action`: joined | declined | left): the `sitdown` event, and the
/// end when nobody but the caller is left in it or still asked.
async fn member_changed(
    conn: &mut PgConnection,
    game_id: Uuid,
    sitdown: &Sitdown,
    actor: Uuid,
    action: &str,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let mut audience = sitdown.active();
    if !audience.contains(&actor) {
        audience.push(actor);
    }
    emit_to(
        &mut *conn,
        game_id,
        "sitdown",
        json!({ "action": action, "player_id": actor, "sitdown": sitdown }),
        Some(&audience),
    )
    .await?;
    if sitdown.active().len() < 2 {
        end(conn, game_id, sitdown, None, "empty", now).await?;
    }
    Ok(())
}

/// Ends it: sets `ended_at`, deletes its messages, tells everyone who was in it or asked.
async fn end(
    conn: &mut PgConnection,
    game_id: Uuid,
    sitdown: &Sitdown,
    by: Option<Uuid>,
    reason: &str,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    sqlx::query("UPDATE sitdown SET ended_at = $2 WHERE id = $1")
        .bind(sitdown.id)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM chat_message WHERE sitdown_id = $1")
        .bind(sitdown.id)
        .execute(&mut *conn)
        .await?;
    emit_to(
        conn,
        game_id,
        "sitdown_ended",
        json!({ "sitdown_id": sitdown.id, "by_player_id": by, "reason": reason }),
        Some(&sitdown.active()),
    )
    .await
}

/// POST /games/:id/sitdowns (rules.ts callSitdown).
pub async fn call(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_ids: &[Uuid],
    crew_only: bool,
    now: DateTime<Utc>,
) -> ApiResult<SitdownReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.clone();
    if is_jailed(&me) {
        return Err(ApiError::conflict(JAIL_MESSAGE));
    }
    // Unknown ids and yourself don't count; listing someone twice counts them once.
    let mut invited = Vec::new();
    for id in player_ids {
        if let Some(p) = act.roster.get(*id)
            && p.id != me.id
            && !invited.iter().any(|q: &&Player| q.id == p.id)
        {
            invited.push(p);
        }
    }
    if invited.len() < MIN_SITDOWN_PLAYERS {
        let mut message = format!("A sitdown needs at least {MIN_SITDOWN_PLAYERS} other players.");
        // Unknown ids were ignored: say which one, so the caller can fix it.
        if let Some(unknown) = player_ids.iter().find(|id| act.roster.get(**id).is_none()) {
            message = format!("{message} {}", no_such_player(*unknown));
        }
        return Err(ApiError::conflict(message));
    }
    let jailed: Vec<&str> = invited
        .iter()
        .filter(|p| is_jailed(p))
        .map(|p| p.name.as_str())
        .collect();
    if !jailed.is_empty() {
        let verb = if jailed.len() == 1 { "is" } else { "are" };
        return Err(ApiError::conflict(format!(
            "{} {verb} in jail and can't join a sitdown.",
            jailed.join(", ")
        )));
    }
    if let Some(out) = invited.iter().find(|p| p.out_reason.is_some()) {
        return Err(ApiError::conflict(format!(
            "{} is out of the game.",
            out.name
        )));
    }
    if crew_only {
        let Some(crew) = me.crew_id else {
            return Err(ApiError::conflict("You're not in a crew."));
        };
        if let Some(p) = invited.iter().find(|p| p.crew_id != Some(crew)) {
            return Err(ApiError::conflict(format!(
                "{} isn't in your crew.",
                p.name
            )));
        }
    }
    let names: Vec<&str> = invited.iter().map(|p| p.name.as_str()).collect();
    let list = name_list(&names);
    let invited_ids: Vec<Uuid> = invited.iter().map(|p| p.id).collect();

    let row: SitdownRow = sqlx::query_as(
        "INSERT INTO sitdown (game_id, caller_player_id, crew_only, started_at) VALUES ($1, $2, $3, $4) \
         RETURNING id, caller_player_id, crew_only, started_at, ended_at",
    )
    .bind(game_id)
    .bind(me.id)
    .bind(crew_only)
    .bind(now)
    .fetch_one(&mut *act.tx)
    .await?;
    sqlx::query(
        "INSERT INTO sitdown_member (sitdown_id, player_id, status) \
         SELECT $1, $2, 'joined' UNION ALL SELECT $1, unnest($3::uuid[]), 'invited'",
    )
    .bind(row.id)
    .bind(me.id)
    .bind(&invited_ids)
    .execute(&mut *act.tx)
    .await?;
    let sitdown = with_members(&mut act.tx, row).await?;

    let called = if crew_only {
        "called a crew sitdown"
    } else {
        "called a sitdown"
    };
    let text = format!("{} {called} with {list}.", me.name);
    post_news(&mut act.tx, game_id, "sitdown", &text, Some(me.id), None).await?;
    emit_to(
        &mut act.tx,
        game_id,
        "sitdown",
        json!({ "action": "called", "player_id": me.id, "sitdown": sitdown }),
        Some(&sitdown.active()),
    )
    .await?;
    act.tx.commit().await?;
    Ok(SitdownReply {
        message: format!("Sitdown started with {list}."),
        sitdown,
    })
}

/// POST /games/:id/sitdowns/:sitdown_id/accept|decline
pub async fn answer(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    sitdown_id: Uuid,
    accept: bool,
    now: DateTime<Utc>,
) -> ApiResult<SitdownReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.clone();
    let before = load(&mut act.tx, game_id, sitdown_id, me.id).await?;
    if before.status_of(me.id) != Some(INVITED) {
        return Err(ApiError::conflict("You already answered."));
    }
    if accept && is_jailed(&me) {
        return Err(ApiError::conflict(JAIL_MESSAGE));
    }
    let status = if accept { JOINED } else { DECLINED };
    sqlx::query("UPDATE sitdown_member SET status = $3 WHERE sitdown_id = $1 AND player_id = $2")
        .bind(sitdown_id)
        .bind(me.id)
        .bind(status)
        .execute(&mut *act.tx)
        .await?;
    let mut sitdown = before;
    sitdown.set_status(me.id, status);
    if accept {
        let line = format!("{} has joined the sit-down.", me.name);
        system_line(&mut act.tx, game_id, &sitdown, &me, line, now).await?;
    }
    let action = if accept { "joined" } else { "declined" };
    member_changed(&mut act.tx, game_id, &sitdown, me.id, action, now).await?;
    act.tx.commit().await?;
    let message = if accept {
        "You joined the sitdown."
    } else {
        "You declined the sitdown."
    };
    Ok(SitdownReply {
        message: message.into(),
        sitdown,
    })
}

/// POST /games/:id/sitdowns/:sitdown_id/salute: only the caller ends it, for everyone.
pub async fn salute(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    sitdown_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Said> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.id;
    let sitdown = load(&mut act.tx, game_id, sitdown_id, me).await?;
    if sitdown.caller_player_id != me {
        return Err(ApiError::conflict(
            "Only the player who called the sitdown can end it.",
        ));
    }
    end(&mut act.tx, game_id, &sitdown, Some(me), "salute", now).await?;
    act.tx.commit().await?;
    Ok(Said {
        message: "Salute. The sitdown is over.".into(),
    })
}

/// POST /games/:id/sitdowns/:sitdown_id/leave: a joined member (not the caller) walks out.
pub async fn leave(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    sitdown_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Said> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.clone();
    let mut sitdown = load(&mut act.tx, game_id, sitdown_id, me.id).await?;
    if sitdown.caller_player_id == me.id {
        return Err(ApiError::conflict(
            "You called this sitdown: Salute to end it.",
        ));
    }
    require_joined(&sitdown, me.id)?;
    sqlx::query(
        "UPDATE sitdown_member SET status = 'left' WHERE sitdown_id = $1 AND player_id = $2",
    )
    .bind(sitdown_id)
    .bind(me.id)
    .execute(&mut *act.tx)
    .await?;
    sitdown.set_status(me.id, LEFT);
    let line = format!("{} has left the sit-down.", me.name);
    system_line(&mut act.tx, game_id, &sitdown, &me, line, now).await?;
    member_changed(&mut act.tx, game_id, &sitdown, me.id, "left", now).await?;
    act.tx.commit().await?;
    Ok(Said {
        message: "You left the sitdown.".into(),
    })
}

/// POST /games/:id/sitdowns/:sitdown_id/messages
pub async fn send(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    sitdown_id: Uuid,
    kind: MessageKind,
    body: &str,
    now: DateTime<Utc>,
) -> ApiResult<super::dms::Sent> {
    let mut act = begin(pool, account, game_id, now).await?;
    let (kind, body) = check_body(kind, body)?;
    let sitdown = open_for_send(&mut act, game_id, sitdown_id).await?;
    pace::take_turn(&mut act.tx, account, now).await?;
    let message = insert_message(
        &mut act.tx,
        game_id,
        act.me.id,
        Channel::Sitdown(sitdown.id),
        (kind, Some(body), None),
        now,
    )
    .await?;
    emit_chat(&mut act.tx, game_id, &sitdown, &message).await?;
    act.tx.commit().await?;
    Ok(super::dms::Sent { message })
}

/// GET /games/:id/sitdowns/:sitdown_id/messages (joined members).
pub async fn messages(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    sitdown_id: Uuid,
    before: Option<Uuid>,
    limit: Option<i64>,
) -> ApiResult<SitdownMessages> {
    let me = member(pool, account, game_id).await?;
    let mut conn = pool.acquire().await?;
    let sitdown = load(&mut conn, game_id, sitdown_id, me).await?;
    require_joined(&sitdown, me)?;
    let (messages, next_before) =
        page_messages(&mut conn, Channel::Sitdown(sitdown.id), before, limit).await?;
    Ok(SitdownMessages {
        sitdown,
        messages,
        next_before,
    })
}

/// Live sitdowns where `me` has `status` (invited → my_invites.sitdowns, joined → my_sitdowns).
pub async fn live_for(
    conn: &mut PgConnection,
    game_id: Uuid,
    me: Uuid,
    status: &str,
) -> ApiResult<Vec<Sitdown>> {
    let rows: Vec<SitdownRow> = sqlx::query_as(
        "SELECT s.id, s.caller_player_id, s.crew_only, s.started_at, s.ended_at FROM sitdown s \
         JOIN sitdown_member sm ON sm.sitdown_id = s.id \
         WHERE s.game_id = $1 AND s.ended_at IS NULL AND sm.player_id = $2 AND sm.status = $3 \
         ORDER BY s.started_at",
    )
    .bind(game_id)
    .bind(me)
    .bind(status)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(with_members(conn, row).await?);
    }
    Ok(out)
}
