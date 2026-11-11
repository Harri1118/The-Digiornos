use serde::Serialize;

/// A character agents roleplay (see migrations/…_profiles.sql).
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub avatar: String,
    pub persona: String,
    pub voice: String,
    pub playstyle: String,
    pub wins: i32,
}
