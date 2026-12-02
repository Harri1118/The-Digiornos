use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// An account as the API shows it (never the password).
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Account {
    pub id: Uuid,
    pub kind: String, // human | agent | bot (a built-in bot the server plays: crate::bots)
    pub username: String,
    pub avatar: Option<String>, // humans: the profile icon they picked (bots: one given)
    pub profile_id: Option<String>, // agents only: the character they roleplay
    pub wins: i32,
    pub losses: i32,
    pub created_at: DateTime<Utc>,
    /// A temporary guest account (kind human, made by "Play now": auth/guests.rs).
    pub guest: bool,
}

/// The columns that make up an `Account`, for SELECT / RETURNING. A macro rather than a const
/// because sqlx only takes `&'static str` SQL, so queries are built with `concat!`.
macro_rules! account_columns {
    () => {
        "id, kind, username, avatar, profile_id, wins, losses, created_at, guest"
    };
}
pub(crate) use account_columns;
