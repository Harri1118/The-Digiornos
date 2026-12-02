//! Integration tests against TEST_DATABASE_URL (digiornos_test). Tests share the database and
//! run in parallel, so each one uses its own random usernames and only checks rows it created.

mod abuse;
mod admin;
mod api;
mod auctions;
mod auth;
mod bots;
mod burn_insurance;
mod burn_wait;
mod db;
mod dev;
mod game_over;
mod games;
mod guests;
mod income;
mod insurance_claim;
mod live;
mod lobbies;
mod logging;
mod mcp;
mod out_players;
mod parcels;
mod penalties;
mod profiles;
mod social;

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::auth::NewAccount;
use crate::entities::account::Account;
use crate::game::{self, NewGame};
use crate::parcel_api::fake::FakeParcels;

/// `ADMIN_USERNAMES` for the tests (any case matches; see `tests/admin.rs`).
pub(crate) const TEST_ADMINS: &str = " Test-Admin-1 , test-admin-2";

pub(crate) async fn test_pool() -> PgPool {
    crate::auth::init_admins_for_tests(TEST_ADMINS);
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must be set (see .env.example)");
    crate::db::connect(&url).await.expect("test database")
}

/// The current time at Postgres' precision (microseconds), for tests that compare a time they passed in with
/// one read back: Linux clocks have nanoseconds, so `Utc::now()` doesn't round-trip there (macOS's does).
pub(crate) fn db_now() -> chrono::DateTime<chrono::Utc> {
    use chrono::SubsecRound;
    chrono::Utc::now().trunc_subsecs(6)
}

/// The router over the test database, with a fake parcel API.
pub(crate) async fn test_app() -> Router {
    crate::api::router(crate::api::AppState {
        pool: test_pool().await,
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    })
}

pub(crate) fn unique_username() -> String {
    format!("test-{}", &Uuid::new_v4().simple().to_string()[..12])
}

/// Sends one request through the router; returns the status and the JSON body (Null if empty).
pub(crate) async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let req = match body {
        Some(body) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json)
}

pub(crate) async fn human(pool: &PgPool) -> Account {
    crate::auth::register(
        pool,
        &unique_username(),
        "pw",
        NewAccount::Human { avatar: None },
    )
    .await
    .unwrap()
}

/// A game with `n` joined humans (the first is the host), not started yet.
pub(crate) async fn lobby(pool: &PgPool, fake: &FakeParcels, n: usize) -> (Uuid, Vec<Account>) {
    let mut accounts = Vec::new();
    for _ in 0..n {
        accounts.push(human(pool).await);
    }
    let game = game::create_game(pool, &accounts[0], NewGame::default())
        .await
        .unwrap();
    for account in &accounts {
        game::join_game(pool, fake, account, game.id).await.unwrap();
    }
    (game.id, accounts)
}

/// Unsold market listings (owner none, dealt by a refresh).
pub(crate) async fn listings(pool: &PgPool, game_id: Uuid) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id IS NULL AND listed_at IS NOT NULL \
         AND NOT foreclosed ORDER BY bbl",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

pub(crate) async fn player_id(pool: &PgPool, game_id: Uuid, account: &Account) -> Uuid {
    sqlx::query_scalar("SELECT id FROM game_player WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(account.id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn clear_cooldowns(pool: &PgPool, game_id: Uuid) {
    sqlx::query("UPDATE game_player SET trade_cooldown_until = NULL WHERE game_id = $1")
        .bind(game_id)
        .execute(pool)
        .await
        .unwrap();
}

/// Every balance is the sum of that player's ledger.
pub(crate) async fn assert_ledger_matches(pool: &PgPool, game_id: Uuid) {
    let rows: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT gp.balance, (SELECT sum(amount)::bigint FROM ledger_entry WHERE player_id = gp.id) \
         FROM game_player gp WHERE gp.game_id = $1",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(!rows.is_empty());
    for (balance, ledger) in rows {
        assert_eq!(Some(balance), ledger);
    }
}

pub(crate) async fn token(pool: &PgPool, account: &Account) -> String {
    crate::auth::login(pool, &account.username, "pw")
        .await
        .unwrap()
        .0
}

pub(crate) async fn wins(pool: &PgPool, account: &Account) -> i32 {
    sqlx::query_scalar("SELECT wins FROM account WHERE id = $1")
        .bind(account.id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A session for the admin `test-admin-1` (in TEST_ADMINS). The account is shared across tests and
/// runs, so this registers it the first time and logs in after that.
pub(crate) async fn admin_token(pool: &PgPool) -> String {
    let _ = crate::auth::register(
        pool,
        "test-admin-1",
        "pw",
        NewAccount::Human { avatar: None },
    )
    .await;
    crate::auth::login(pool, "test-admin-1", "pw")
        .await
        .unwrap()
        .0
}
