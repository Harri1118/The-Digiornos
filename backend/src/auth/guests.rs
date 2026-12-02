//! Guest accounts (tasks/todo.md #7): "Play now" makes one with a click, no signup. A guest is a
//! human account (kind 'human', so every game rule about humans applies) with the `guest` flag:
//! a generated name ("Guest 4821"), a random profile icon, and a session, as a login returns.
//! Account code, kept with auth so it moves with the accounts (tasks/db-split-plan.md).
//!
//! What a guest can't do: log in again (its password is random and never kept: the session is
//! the account), use MCP (`mcp::DigiornosMcp::account`), be an admin (`is_admin`), or play more
//! than one game at a time (limits::GUEST_GAMES). Creation is limited per IP
//! (limits::SIGNUP_GUEST) with no challenge (auth/signup.rs says why).
//!
//! Guests are temporary: the game-over loop deletes those in no game (their games torn down) and
//! idle for GUEST_IDLE_HOURS (`delete_idle`); their sessions go by cascade, and the placements
//! of their games stay without an owner (placement.account_id is ON DELETE SET NULL), like bots'.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::{Account, account_columns};
use crate::error::{ApiError, ApiResult};

/// The profile icons humans pick (webapp `src/data/profileIcons.ts`); a guest gets one at random.
const ICONS: [&str; 12] = [
    "crown",
    "spade",
    "dice",
    "gem",
    "martini",
    "briefcase",
    "flame",
    "fish",
    "car",
    "landmark",
    "pizza",
    "anchor",
];

/// Names are unique among humans (the username index): a taken one is drawn again.
const NAME_TRIES: usize = 10;

/// A new guest account and its session token (POST /auth/guest).
pub async fn create(pool: &PgPool) -> ApiResult<(String, Account)> {
    let icon = ICONS[rand::random_range(0..ICONS.len())];
    let sql = concat!(
        "INSERT INTO account (kind, username, password, avatar, guest) VALUES ('human', $1, $2, $3, true) RETURNING ",
        account_columns!()
    );
    for _ in 0..NAME_TRIES {
        let name = format!("Guest {}", rand::random_range(1000..=9999));
        let inserted: Result<Account, sqlx::Error> = sqlx::query_as(sql)
            .bind(&name)
            .bind(super::new_token())
            .bind(icon)
            .fetch_one(pool)
            .await;
        match inserted {
            Ok(account) => {
                let token = super::open_session(pool, &account).await?;
                tracing::info!(account_id = %account.id, "guest account created");
                return Ok((token, account));
            }
            Err(sqlx::Error::Database(db)) if db.is_unique_violation() => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(ApiError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "Couldn't find a free guest name: try again.",
    ))
}

/// Deletes the guests that play and host no game and whose last activity (the account's creation,
/// or its sessions' last use) is `idle` or more before `now`. Returns how many. `only`: just these
/// accounts (tests; the test database holds every other test's guests); production passes None.
pub async fn delete_idle(
    pool: &PgPool,
    now: DateTime<Utc>,
    idle: chrono::Duration,
    only: Option<&[Uuid]>,
) -> ApiResult<u64> {
    let deleted = sqlx::query(
        "DELETE FROM account a WHERE a.guest AND ($2::uuid[] IS NULL OR a.id = ANY($2)) \
           AND a.created_at <= $1 \
           AND NOT EXISTS (SELECT 1 FROM session s WHERE s.account_id = a.id AND s.last_seen_at > $1) \
           AND NOT EXISTS (SELECT 1 FROM game_player gp WHERE gp.account_id = a.id) \
           AND NOT EXISTS (SELECT 1 FROM game g WHERE g.host_account_id = a.id)",
    )
    .bind(now - idle)
    .bind(only)
    .execute(pool)
    .await?
    .rows_affected();
    if deleted > 0 {
        tracing::info!(
            deleted,
            idle_hours = idle.num_hours(),
            "idle guest accounts deleted"
        );
    }
    Ok(deleted)
}
