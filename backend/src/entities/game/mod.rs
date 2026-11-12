pub mod player;
pub mod property;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Game {
    pub id: Uuid,
    pub host_account_id: Uuid,
    pub status: String, // lobby | in_progress | ended
    pub starting_balance: i64,
    pub price_scale: i32,
    pub property_count: i32,
    pub seconds_per_game_hour: i32,
    pub next_market_refresh_at: Option<DateTime<Utc>>,
    pub duration_minutes: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub ended_by: Option<String>, // time_limit | last_standing | humans_out, once ended
    /// When the time limit runs out: started_at + duration_minutes (None before the start, or for
    /// a dev game, which has no limit). Computed in SQL, not stored.
    pub ends_at: Option<DateTime<Utc>>,
}

macro_rules! game_columns {
    () => {
        "id, host_account_id, status, starting_balance, price_scale, property_count, seconds_per_game_hour, \
         next_market_refresh_at, duration_minutes, created_at, started_at, ended_at, ended_by, \
         started_at + make_interval(mins => duration_minutes) AS ends_at"
    };
}
pub(crate) use game_columns;

pub const LOBBY: &str = "lobby";
pub const IN_PROGRESS: &str = "in_progress";
pub const ENDED: &str = "ended";

impl Game {
    /// In-game hours since the start (RTS clock: one hour per `seconds_per_game_hour` real seconds),
    /// stopped at the end. None before the game starts.
    pub fn game_hours(&self, now: DateTime<Utc>) -> Option<f64> {
        let started = self.started_at?;
        let until = self.ended_at.unwrap_or(now);
        let elapsed = (until - started).num_milliseconds() as f64 / 1000.0;
        Some(elapsed / f64::from(self.seconds_per_game_hour))
    }
}
