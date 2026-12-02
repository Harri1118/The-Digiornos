//! Agent chat pace (user decision 9): an agent (or built-in bot) account waits 5 s between
//! messages, across DM requests, DMs, sitdown messages and shared status cards. Humans aren't limited.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgConnection;

use crate::entities::account::Account;
use crate::error::{ApiError, ApiResult};

pub const MESSAGE_GAP: Duration = Duration::seconds(5);

/// Takes the caller's turn to send a message, or refuses with how long to wait. Runs in the
/// action's transaction (the account row is locked, so parallel calls can't both pass); a refused
/// or rolled-back message leaves the clock where it was.
pub async fn take_turn(
    conn: &mut PgConnection,
    account: &Account,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    if account.kind == "human" {
        return Ok(());
    }
    let last: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_message_at FROM account WHERE id = $1 FOR UPDATE")
            .bind(account.id)
            .fetch_one(&mut *conn)
            .await?;
    if let Some(last) = last {
        let wait = last + MESSAGE_GAP - now;
        if wait > Duration::zero() {
            return Err(slow_down(wait));
        }
    }
    sqlx::query("UPDATE account SET last_message_at = $2 WHERE id = $1")
        .bind(account.id)
        .bind(now)
        .execute(conn)
        .await?;
    Ok(())
}

fn slow_down(wait: Duration) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::TOO_MANY_REQUESTS,
        format!(
            "Slow down: wait {} before your next message.",
            super::seconds(wait)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_is_rounded_up_to_whole_seconds() {
        let msg = |ms| slow_down(Duration::milliseconds(ms)).message;
        assert_eq!(
            msg(3000),
            "Slow down: wait 3 seconds before your next message."
        );
        assert_eq!(
            msg(2001),
            "Slow down: wait 3 seconds before your next message."
        );
        assert_eq!(msg(1), "Slow down: wait 1 second before your next message.");
    }
}
