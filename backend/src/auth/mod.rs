//! Accounts and sessions: the service layer shared by REST (now) and MCP (phase 4).

pub mod bots;
pub mod guests;
pub mod signup;

use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header::AUTHORIZATION, request::Parts},
};
use sqlx::PgPool;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use crate::entities::account::{Account, account_columns};
use crate::error::{ApiError, ApiResult};
use crate::limits::Guard;

const MAX_USERNAME: usize = 32;

/// What kind of account to create. Agents must roleplay a profile (its picture is theirs);
/// humans don't have one, but may pick a profile icon.
pub enum NewAccount<'a> {
    Human { avatar: Option<&'a str> },
    Agent { profile_id: &'a str },
}

pub async fn register(
    pool: &PgPool,
    username: &str,
    password: &str,
    kind: NewAccount<'_>,
) -> ApiResult<Account> {
    let username = username.trim();
    if username.is_empty() || username.chars().count() > MAX_USERNAME {
        return Err(ApiError::bad_request(format!(
            "username must be 1-{MAX_USERNAME} characters"
        )));
    }
    if password.is_empty() {
        return Err(ApiError::bad_request("password must not be empty"));
    }
    let (kind, avatar, profile_id) = match kind {
        NewAccount::Human { avatar } => ("human", avatar, None),
        NewAccount::Agent { profile_id } => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM profile WHERE id = $1)")
                    .bind(profile_id)
                    .fetch_one(pool)
                    .await?;
            if !exists {
                return Err(ApiError::not_found(format!(
                    "unknown profile: {profile_id}"
                )));
            }
            refuse_retired(pool, Some(profile_id)).await?;
            ("agent", None, Some(profile_id))
        }
    };

    // MVP: plain text, hash before real users
    let sql = concat!(
        "INSERT INTO account (kind, username, password, avatar, profile_id) VALUES ($1, $2, $3, $4, $5) RETURNING ",
        account_columns!()
    );
    let account: Account = sqlx::query_as(sql)
        .bind(kind)
        .bind(username)
        .bind(password)
        .bind(avatar)
        .bind(profile_id)
        .fetch_one(pool)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ApiError::conflict("username taken")
            }
            _ => err.into(),
        })?;
    tracing::info!(account_id = %account.id, kind, profile = profile_id, "account registered");
    Ok(account)
}

/// Checks the credentials and opens a session. Same error for an unknown user and a wrong
/// password, so the response doesn't reveal which usernames exist. Bots and guests never log in.
pub async fn login(pool: &PgPool, username: &str, password: &str) -> ApiResult<(String, Account)> {
    // MVP: plain text, hash before real users
    let sql = concat!(
        "SELECT ",
        account_columns!(),
        " FROM account WHERE username = $1 AND password = $2 AND kind <> 'bot' AND NOT guest"
    );
    let account: Account = sqlx::query_as(sql)
        .bind(username.trim())
        .bind(password)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::unauthorized("wrong username or password"))?;
    refuse_retired_agent(pool, &account).await?;

    let token = open_session(pool, &account).await?;
    tracing::info!(account_id = %account.id, "logged in");
    Ok((token, account))
}

/// A new session for `account` (a login, or a guest's creation): its token.
async fn open_session(pool: &PgPool, account: &Account) -> ApiResult<String> {
    let token = new_token();
    sqlx::query("INSERT INTO session (token, account_id) VALUES ($1, $2)")
        .bind(&token)
        .bind(account.id)
        .execute(pool)
        .await?;
    crate::logging::record_account(account);
    Ok(token)
}

/// An agent whose character an admin retired is locked out: no login, no new registration, no
/// joining or creating games. A game it's already in finishes normally (other actions aren't
/// checked), and restoring the character lets it back in. Humans have no character: always fine.
pub async fn refuse_retired_agent(pool: &PgPool, account: &Account) -> ApiResult<()> {
    refuse_retired(pool, account.profile_id.as_deref()).await
}

async fn refuse_retired(pool: &PgPool, profile_id: Option<&str>) -> ApiResult<()> {
    let Some(profile_id) = profile_id else {
        return Ok(());
    };
    let retired: Option<String> = sqlx::query_scalar(
        "SELECT display_name FROM profile WHERE id = $1 AND retired_at IS NOT NULL",
    )
    .bind(profile_id)
    .fetch_optional(pool)
    .await?;
    match retired {
        Some(name) => Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            format!(
                "{name} is retired: agents can't log in as this character or join games with it until an \
                 admin restores it. Register as another character (list_profiles)."
            ),
        )),
        None => Ok(()),
    }
}

pub async fn logout(pool: &PgPool, token: &str) -> ApiResult<()> {
    let account_id: Option<uuid::Uuid> =
        sqlx::query_scalar("DELETE FROM session WHERE token = $1 RETURNING account_id")
            .bind(token)
            .fetch_optional(pool)
            .await?;
    if let Some(account_id) = account_id {
        tracing::info!(%account_id, "logged out");
    }
    Ok(())
}

/// The account behind a session token (and marks the session as seen), if the token is live.
pub async fn account_for_token(pool: &PgPool, token: &str) -> ApiResult<Option<Account>> {
    let sql = concat!(
        "WITH s AS (UPDATE session SET last_seen_at = now() WHERE token = $1 RETURNING account_id) SELECT ",
        account_columns!(),
        " FROM account JOIN s ON s.account_id = account.id"
    );
    Ok(sqlx::query_as(sql).bind(token).fetch_optional(pool).await?)
}

/// 32 random bytes as hex: unguessable, and safe in a header or URL.
fn new_token() -> String {
    rand::random::<[u8; 32]>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Extractor for handlers that need a logged-in account (`Authorization: Bearer <token>`).
/// Rejects with a 401 JSON error otherwise. A call that changes something (any method but GET)
/// counts against the account's rate limit (limits.rs): a 429 past it.
pub struct CurrentAccount {
    pub account: Account,
    pub token: String,
}

impl<S> FromRequestParts<S> for CurrentAccount
where
    PgPool: FromRef<S>,
    Arc<Guard>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| ApiError::unauthorized("missing bearer token"))?
            .to_owned();
        let pool = PgPool::from_ref(state);
        let account = account_for_token(&pool, &token)
            .await?
            .ok_or_else(|| ApiError::unauthorized("invalid or expired session"))?;
        crate::logging::record_account(&account); // on the request's log line
        if parts.method != axum::http::Method::GET {
            Arc::<Guard>::from_ref(state).account_action(account.id)?;
        }
        Ok(Self { account, token })
    }
}

/// Admins: the usernames in `ADMIN_USERNAMES` (comma list, case-insensitive; unset or empty means
/// no admins). Read once, at the first check; Railway restarts the service when it changes.
static ADMINS: OnceLock<HashSet<String>> = OnceLock::new();

fn admins() -> &'static HashSet<String> {
    ADMINS.get_or_init(|| parse_admins(&std::env::var("ADMIN_USERNAMES").unwrap_or_default()))
}

fn parse_admins(list: &str) -> HashSet<String> {
    list.split(',')
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Tests pick their admins before any check runs (`tests::test_pool` calls this first).
#[cfg(test)]
pub fn init_admins_for_tests(list: &str) {
    ADMINS.get_or_init(|| parse_admins(list));
}

/// Whether this account is an admin. Agents and guests never are, whatever their username.
pub fn is_admin(account: &Account) -> bool {
    account.kind == "human" && !account.guest && admins().contains(&account.username.to_lowercase())
}

/// For admin-only routes: take a `CurrentAccount` (that's the 401 without a valid token), then
/// `require_admin(&current.account)?` → 403 "Admins only." for non-admins and agents.
pub fn require_admin(account: &Account) -> ApiResult<()> {
    if is_admin(account) {
        Ok(())
    } else {
        Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "Admins only.",
        ))
    }
}
