//! Bot accounts (tasks/todo.md #6): one per built-in bot, made when a host adds it to a lobby and
//! deleted with the game (`game_over::remove_game`) or when the host removes it. A bot never logs
//! in (`login` skips kind 'bot', and its password is random and never kept), so it has no session
//! and can't be used over REST or MCP: the server plays it in-process (`crate::bots`).

use sqlx::PgConnection;
use uuid::Uuid;

use crate::entities::account::{Account, account_columns};
use crate::error::ApiResult;

/// A new bot account named `name` (its display name), with a profile icon as its picture.
pub async fn create(conn: &mut PgConnection, name: &str, icon: &str) -> ApiResult<Account> {
    let sql = concat!(
        "INSERT INTO account (kind, username, password, avatar) VALUES ('bot', $1, $2, $3) RETURNING ",
        account_columns!()
    );
    Ok(sqlx::query_as(sql)
        .bind(name)
        .bind(super::new_token())
        .bind(icon)
        .fetch_one(conn)
        .await?)
}

/// Deletes these bot accounts (only bots; the caller has removed their players already).
pub async fn delete(conn: &mut PgConnection, ids: &[Uuid]) -> ApiResult<u64> {
    Ok(
        sqlx::query("DELETE FROM account WHERE id = ANY($1) AND kind = 'bot'")
            .bind(ids)
            .execute(conn)
            .await?
            .rows_affected(),
    )
}
