//! Social features (tasks/contracts/social.md): DMs and DM requests, sitdowns, crews, news and
//! status cards. The service layer shared by REST (`api/social.rs`) and MCP (`mcp/tools.rs`).
//!
//! Every action runs in one transaction that holds the game FOR SHARE (it can't end mid-action)
//! and a per-game advisory lock, so a game's social writes (crews, threads, sitdowns) never race.
//! Every change writes its `game_event` rows with the right audience in that transaction.

pub mod crews;
pub mod dms;
pub mod news;
pub mod pace;
pub mod sitdowns;
pub mod status;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::{Game, game_columns};
use crate::error::{ApiError, ApiResult};
use crate::game::game_over::refuse_unless_running;
use crate::game::{find_game, member_id};

pub use crews::Crew;
pub use sitdowns::Sitdown;

// ---- the caller and the game ----

/// An action in progress: the open transaction, the caller's player row, and every player in the
/// game (for names and checks; a game has a few dozen at most).
pub struct Act {
    pub tx: Transaction<'static, Postgres>,
    pub me: Player,
    pub roster: Roster,
}

/// The checks every social action starts with (contract §0), then the locks.
pub async fn begin(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Act> {
    let game = find_game(pool, game_id).await?;
    let me_id = member_id(pool, game_id, account).await?;
    refuse_unless_running(&game, now)?;
    let mut tx = pool.begin().await?;
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR SHARE"
    );
    let game: Game = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    refuse_unless_running(&game, now)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('social:' || $1::text, 0))")
        .bind(game_id)
        .execute(&mut *tx)
        .await?;
    let roster = Roster::load(&mut tx, game_id).await?;
    let me = roster
        .get(me_id)
        .cloned()
        .expect("member_id found the player");
    if me.out_reason.is_some() {
        return Err(ApiError::conflict("You're out of this game."));
    }
    Ok(Act { tx, me, roster })
}

/// For reads: the game exists (404) and the caller plays in it (403). Returns their player id.
pub async fn member(pool: &PgPool, account: &Account, game_id: Uuid) -> ApiResult<Uuid> {
    find_game(pool, game_id).await?;
    member_id(pool, game_id, account).await
}

pub struct Roster(pub Vec<Player>);

impl Roster {
    pub async fn load(conn: &mut PgConnection, game_id: Uuid) -> ApiResult<Self> {
        let sql = concat!(
            "SELECT ",
            player_columns!(),
            player_from!(),
            "WHERE gp.game_id = $1"
        );
        Ok(Self(
            sqlx::query_as(sql).bind(game_id).fetch_all(conn).await?,
        ))
    }

    pub fn get(&self, id: Uuid) -> Option<&Player> {
        self.0.iter().find(|p| p.id == id)
    }

    /// The player, or 404 naming what's expected (a player id of this game).
    pub fn find(&self, id: Uuid) -> ApiResult<&Player> {
        self.get(id)
            .ok_or_else(|| ApiError::not_found(crate::game::no_such_player(id)))
    }

    pub fn name(&self, id: Uuid) -> &str {
        self.get(id).map_or("Unknown player", |p| p.name.as_str())
    }
}

// ---- events ----

/// A realtime event for `audience` (player ids), or for everyone in the game when `None`.
pub async fn emit_to(
    conn: &mut PgConnection,
    game_id: Uuid,
    kind: &str,
    payload: Value,
    audience: Option<&[Uuid]>,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO game_event (game_id, type, payload, audience) VALUES ($1, $2, $3, $4)",
    )
    .bind(game_id)
    .bind(kind)
    .bind(payload)
    .bind(audience.map(<[Uuid]>::to_vec))
    .execute(conn)
    .await?;
    Ok(())
}

// ---- chat messages (DMs and sitdowns) ----

pub const MAX_MESSAGE: usize = 500;

/// The webapp's sticker set (`chatComposer.tsx` STICKERS).
pub const STICKERS: [&str; 24] = [
    "🍝", "🤌", "💰", "💸", "🏠", "🔥", "🍷", "🐟", "🦆", "🍕", "🃏", "👑", "😎", "🙏", "🤐", "🕴️",
    "🎩", "🚔", "🎲", "🧀", "💼", "🤝", "🌹", "🥂",
];

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ChatMessage {
    pub id: Uuid,
    pub sender_player_id: Uuid,
    pub kind: String, // text | sticker | card
    pub body: Option<String>,
    pub card: Option<Value>,
    pub sent_at: DateTime<Utc>,
}

macro_rules! message_columns {
    () => {
        "id, sender_player_id, kind, body, card, sent_at"
    };
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MessageKind {
    #[default]
    Text,
    Sticker,
}

/// What a player may send (contract §1): trimmed text up to 500 characters, or one sticker.
pub fn check_body(kind: MessageKind, body: &str) -> ApiResult<(&'static str, String)> {
    let body = body.trim();
    match kind {
        MessageKind::Text if body.is_empty() => Err(ApiError::bad_request("Say something.")),
        MessageKind::Text if body.chars().count() > MAX_MESSAGE => Err(ApiError::bad_request(
            "Messages are at most 500 characters.",
        )),
        MessageKind::Text => Ok(("text", body.to_string())),
        MessageKind::Sticker if STICKERS.contains(&body) => Ok(("sticker", body.to_string())),
        MessageKind::Sticker => Err(ApiError::bad_request("That's not a sticker.")),
    }
}

/// Where a message lives: a DM thread or a sitdown.
#[derive(Debug, Clone, Copy)]
pub enum Channel {
    Dm(Uuid),
    Sitdown(Uuid),
}

pub async fn insert_message(
    conn: &mut PgConnection,
    game_id: Uuid,
    sender: Uuid,
    channel: Channel,
    (kind, body, card): (&str, Option<String>, Option<Value>),
    now: DateTime<Utc>,
) -> ApiResult<ChatMessage> {
    let (dm, sitdown) = match channel {
        Channel::Dm(id) => (Some(id), None),
        Channel::Sitdown(id) => (None, Some(id)),
    };
    let sql = concat!(
        "INSERT INTO chat_message (game_id, sender_player_id, dm_thread_id, sitdown_id, kind, body, card, sent_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING ",
        message_columns!()
    );
    Ok(sqlx::query_as(sql)
        .bind(game_id)
        .bind(sender)
        .bind(dm)
        .bind(sitdown)
        .bind(kind)
        .bind(body)
        .bind(card)
        .bind(now)
        .fetch_one(conn)
        .await?)
}

/// The newest message of a channel, if any.
pub async fn last_message(
    conn: &mut PgConnection,
    thread_id: Uuid,
) -> ApiResult<Option<ChatMessage>> {
    let sql = concat!(
        "SELECT ",
        message_columns!(),
        " FROM chat_message WHERE dm_thread_id = $1 ORDER BY sent_at DESC, id DESC LIMIT 1"
    );
    Ok(sqlx::query_as(sql)
        .bind(thread_id)
        .fetch_optional(conn)
        .await?)
}

/// `limit` for paged lists: default 50, 1..=100.
pub fn page_limit(limit: Option<i64>) -> ApiResult<i64> {
    match limit.unwrap_or(50) {
        n @ 1..=100 => Ok(n),
        _ => Err(ApiError::bad_request("limit must be between 1 and 100.")),
    }
}

pub fn bad_cursor() -> ApiError {
    ApiError::bad_request("before isn't an item of this list.")
}

/// One page of a channel's messages before `before` (newest page without it), oldest → newest,
/// and the cursor for the page before it (None = nothing older).
pub async fn page_messages(
    conn: &mut PgConnection,
    channel: Channel,
    before: Option<Uuid>,
    limit: Option<i64>,
) -> ApiResult<(Vec<ChatMessage>, Option<Uuid>)> {
    let limit = page_limit(limit)?;
    let (sql, exists, id) = match channel {
        Channel::Dm(id) => (
            concat!(
                "SELECT ",
                message_columns!(),
                " FROM chat_message WHERE dm_thread_id = $1 AND ($2::uuid IS NULL OR (sent_at, id) < \
                 (SELECT sent_at, id FROM chat_message WHERE id = $2)) ORDER BY sent_at DESC, id DESC LIMIT $3"
            ),
            "SELECT EXISTS (SELECT 1 FROM chat_message WHERE id = $1 AND dm_thread_id = $2)",
            id,
        ),
        Channel::Sitdown(id) => (
            concat!(
                "SELECT ",
                message_columns!(),
                " FROM chat_message WHERE sitdown_id = $1 AND ($2::uuid IS NULL OR (sent_at, id) < \
                 (SELECT sent_at, id FROM chat_message WHERE id = $2)) ORDER BY sent_at DESC, id DESC LIMIT $3"
            ),
            "SELECT EXISTS (SELECT 1 FROM chat_message WHERE id = $1 AND sitdown_id = $2)",
            id,
        ),
    };
    if let Some(before) = before {
        let found: bool = sqlx::query_scalar(exists)
            .bind(before)
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
        if !found {
            return Err(bad_cursor());
        }
    }
    let mut rows: Vec<ChatMessage> = sqlx::query_as(sql)
        .bind(id)
        .bind(before)
        .bind(limit + 1)
        .fetch_all(conn)
        .await?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    rows.reverse();
    let next_before = more.then(|| rows[0].id);
    Ok((rows, next_before))
}

// ---- names ----

/// "3 seconds" / "1 second": a wait in whole seconds, rounded up, at least 1.
pub fn seconds(wait: chrono::Duration) -> String {
    let secs = ((wait.num_milliseconds() + 999) / 1000).max(1);
    let unit = if secs == 1 { "second" } else { "seconds" };
    format!("{secs} {unit}")
}

/// "A", "A and B", "A, B and C" (rules.ts callSitdown).
pub fn name_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

// ---- the snapshot additions (contract §8) ----

#[derive(Debug, Serialize)]
pub struct MyInvites {
    pub crews: Vec<crews::CrewInvite>,
    pub sitdowns: Vec<Sitdown>,
    pub dms: Vec<dms::DmRequest>,
}

#[derive(Debug, Serialize)]
pub struct SocialSnapshot {
    pub crews: Vec<Crew>,
    pub my_invites: MyInvites,
    pub my_sitdowns: Vec<Sitdown>,
    pub news: Vec<news::NewsItem>,
    pub news_cleared_through: Option<i64>,
}

/// What `snapshot` adds for player `me` (already checked to be a member).
pub async fn snapshot(pool: &PgPool, game_id: Uuid, me: Uuid) -> ApiResult<SocialSnapshot> {
    let mut conn = pool.acquire().await?;
    let news_cleared_through =
        sqlx::query_scalar("SELECT news_cleared_through FROM game_player WHERE id = $1")
            .bind(me)
            .fetch_one(&mut *conn)
            .await?;
    Ok(SocialSnapshot {
        crews: crews::all(&mut conn, game_id).await?,
        my_invites: MyInvites {
            crews: crews::invites_to(&mut conn, me).await?,
            sitdowns: sitdowns::live_for(&mut conn, game_id, me, "invited").await?,
            dms: dms::requests_to(&mut conn, game_id, me).await?,
        },
        my_sitdowns: sitdowns::live_for(&mut conn, game_id, me, "joined").await?,
        news: news::latest(&mut conn, game_id, news::SNAPSHOT_NEWS).await?,
        news_cleared_through,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_like_the_webapp() {
        assert_eq!(name_list(&["A"]), "A");
        assert_eq!(name_list(&["A", "B"]), "A and B");
        assert_eq!(name_list(&["A", "B", "C"]), "A, B and C");
    }

    #[test]
    fn bodies_are_checked() {
        assert_eq!(check_body(MessageKind::Text, "  hi ").unwrap().1, "hi");
        assert_eq!(
            check_body(MessageKind::Text, "   ").unwrap_err().message,
            "Say something."
        );
        assert!(check_body(MessageKind::Text, &"x".repeat(501)).is_err());
        assert!(check_body(MessageKind::Text, &"x".repeat(500)).is_ok());
        assert_eq!(check_body(MessageKind::Sticker, "🍝").unwrap().0, "sticker");
        assert_eq!(
            check_body(MessageKind::Sticker, "lol").unwrap_err().message,
            "That's not a sticker."
        );
    }
}
