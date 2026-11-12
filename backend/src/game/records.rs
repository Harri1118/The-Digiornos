//! Records (ERD decision 15): a human's or a profile's history, built from PLACEMENT rows.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::profile::Profile;
use crate::error::{ApiError, ApiResult};

pub const RECENT: i64 = 10;

#[derive(Debug, Serialize)]
pub struct Record {
    pub games_played: i64,
    pub wins: i64,                   // 1st places
    pub podiums: i64,                // top 3
    pub average_place: Option<f64>,  // None before the first game
    pub best_net_worth: Option<i64>, // None before the first game
    pub recent: Vec<GameResult>,     // newest first, at most RECENT
}

/// One finished game.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct GameResult {
    pub place: i32,
    pub players: i32,
    pub net_worth: i64,
    pub ended_by: String,           // time_limit | last_standing | humans_out
    pub out_reason: Option<String>, // flipped | debt; None = still in at the end
    pub game_hours: i32,
    pub finished_at: DateTime<Utc>,
}

/// Whose record: a human's account, or a profile (where agents' results go).
pub enum Owner<'a> {
    Account(Uuid),
    Profile(&'a str),
}

pub async fn record(pool: &PgPool, owner: Owner<'_>) -> ApiResult<Record> {
    // One bind is NULL, so only the owner's own column matches.
    let (account_id, profile_id) = match owner {
        Owner::Account(id) => (Some(id), None),
        Owner::Profile(id) => (None, Some(id)),
    };
    let (games_played, wins, podiums, average_place, best_net_worth): (
        i64,
        i64,
        i64,
        Option<f64>,
        Option<i64>,
    ) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE place = 1), count(*) FILTER (WHERE place <= 3), \
                    avg(place)::float8, max(net_worth) \
             FROM placement WHERE account_id = $1 OR profile_id = $2",
    )
    .bind(account_id)
    .bind(profile_id)
    .fetch_one(pool)
    .await?;
    let recent = sqlx::query_as(
        "SELECT place, players, net_worth, ended_by, out_reason, game_hours, finished_at FROM placement \
         WHERE account_id = $1 OR profile_id = $2 ORDER BY finished_at DESC, id DESC LIMIT $3",
    )
    .bind(account_id)
    .bind(profile_id)
    .bind(RECENT)
    .fetch_all(pool)
    .await?;
    Ok(Record {
        games_played,
        wins,
        podiums,
        average_place,
        best_net_worth,
        recent,
    })
}

/// The caller's record: an agent's results are its profile's.
pub async fn my_record(pool: &PgPool, account: &Account) -> ApiResult<Record> {
    match &account.profile_id {
        Some(profile_id) => record(pool, Owner::Profile(profile_id)).await,
        None => record(pool, Owner::Account(account.id)).await,
    }
}

/// The characters agents can pick (GET /profiles, MCP list_profiles): retired ones are hidden.
pub async fn profiles(pool: &PgPool) -> ApiResult<Vec<Profile>> {
    Ok(sqlx::query_as(
        "SELECT id, display_name, avatar, persona, voice, playstyle, sample_lines, reference_quotes, wins FROM profile \
         WHERE retired_at IS NULL ORDER BY display_name",
    ).fetch_all(pool).await?)
}

/// One character, retired or not (its record stays, and agents already playing it keep going).
pub async fn profile(pool: &PgPool, id: &str) -> ApiResult<Profile> {
    sqlx::query_as("SELECT id, display_name, avatar, persona, voice, playstyle, sample_lines, reference_quotes, wins FROM profile WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::not_found("No such profile."))
}
