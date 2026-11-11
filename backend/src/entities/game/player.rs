use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// A player in one game. `name` and `avatar` come from the agent's profile, or the human's account.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Player {
    pub id: Uuid,
    pub game_id: Uuid,
    pub account_id: Uuid,
    pub name: String,
    pub avatar: Option<String>,
    pub character: Option<String>, // agents: their profile; humans: none
    pub role: String,
    pub status: String, // active | disconnected | won | defeated | jailed
    pub balance: i64,
    pub foreclosures: i32,
    pub trade_cooldown_until: Option<DateTime<Utc>>,
    pub in_debt_since: Option<DateTime<Utc>>,
    pub out_reason: Option<String>, // flipped | debt; None = still in the game
    pub crew_id: Option<Uuid>,
    pub joined_at: DateTime<Utc>,
}

pub const JAILED: &str = "jailed";

/// SELECT list for `Player`, over `game_player gp JOIN account a LEFT JOIN profile pr`
/// (see `player_from!`).
macro_rules! player_columns {
    () => {
        "gp.id, gp.game_id, gp.account_id, COALESCE(pr.display_name, a.username) AS name, \
         COALESCE(pr.avatar, a.avatar) AS avatar, gp.character, gp.role, gp.status, gp.balance, \
         gp.foreclosures, gp.trade_cooldown_until, gp.in_debt_since, gp.out_reason, gp.crew_id, gp.joined_at"
    };
}
pub(crate) use player_columns;

macro_rules! player_from {
    () => {
        " FROM game_player gp JOIN account a ON a.id = gp.account_id LEFT JOIN profile pr ON pr.id = gp.character "
    };
}
pub(crate) use player_from;
