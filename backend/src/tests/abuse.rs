//! Abuse protection (limits.rs, auth/signup.rs): rate limits per IP and per account (REST and
//! MCP), the signup throttle and challenge, the caps on games per account, expiring lobbies and
//! the host's cancel. (The cancel's WebSocket side is in tests/live.rs.)

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, HeaderName, Method, Request, StatusCode, header},
};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::auth::signup::tests::solve;
use crate::auth::signup::{self, Signups};
use crate::auth::{self, NewAccount};
use crate::game::game_over::{self, LobbyClosed};
use crate::game::{self, NewGame, events};
use crate::limits::{self, Guard};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::mcp::{Client, mcp_on};
use crate::tests::{human, lobby, test_pool, token, unique_username};

/// The router with the real limits (×`scale`), the challenge on, and X-Real-IP as the client IP.
pub(super) fn guarded(pool: &PgPool, scale: f64) -> (Router, Arc<Guard>) {
    let guard = Arc::new(Guard::new(
        scale,
        Some(HeaderName::from_static("x-real-ip")),
        Signups::new(b"test secret".to_vec(), scale),
    ));
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: Arc::new(FakeParcels::new()),
        guard: guard.clone(),
    });
    (app, guard)
}

/// An address no other test uses.
pub(super) fn unique_ip() -> String {
    let b = Uuid::new_v4().into_bytes();
    format!("10.{}.{}.{}", b[0], b[1], b[2])
}

/// One request with an optional client IP; the status, headers and JSON body.
pub(super) async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    ip: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(ip) = ip {
        req = req.header("x-real-ip", ip);
    }
    let req = match body {
        Some(body) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

/// A challenge from the server, answered.
async fn solved(app: &Router, ip: &str) -> (String, String) {
    let (status, _, c) = send(app, Method::GET, "/auth/challenge", None, Some(ip), None).await;
    assert_eq!(status, StatusCode::OK);
    let question = c["question"].as_str().unwrap();
    (
        c["token"].as_str().unwrap().to_owned(),
        solve(question).to_string(),
    )
}

pub(super) fn assert_429(status: StatusCode, headers: &HeaderMap, body: &Value, what: &str) {
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    let error = body["error"].as_str().unwrap();
    assert!(
        error.starts_with(what) && error.contains("try again in"),
        "{error}"
    );
    let retry: u64 = headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(retry >= 1);
}

// ---- rate limits ----

/// Rate tests run at a tenth of the real limits: the bucket refills slowly enough that the time
/// the requests take doesn't change the count much (the burst, plus at most `SLACK` refilled).
pub(super) const SCALE: f64 = 0.1;
const SLACK: usize = 3;

fn burst(rate: limits::Rate) -> usize {
    (rate.burst * SCALE).max(1.0) as usize
}

/// Sends `request` until it's refused (429), at most burst + SLACK times; returns how many got
/// through and the refusal.
pub(super) async fn until_refused<F, Fut>(
    rate: limits::Rate,
    mut request: F,
) -> (usize, (StatusCode, HeaderMap, Value))
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (StatusCode, HeaderMap, Value)>,
{
    for passed in 0..=burst(rate) + SLACK {
        let res = request().await;
        if res.0 == StatusCode::TOO_MANY_REQUESTS {
            assert!(passed >= burst(rate), "refused after {passed}");
            return (passed, res);
        }
    }
    panic!("never refused");
}

#[tokio::test]
async fn an_ip_gets_its_burst_then_429_with_retry_after() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, SCALE);
    let ip = unique_ip();
    let (_, (status, headers, body)) = until_refused(limits::IP, || {
        send(&app, Method::GET, "/profiles", None, Some(&ip), None)
    })
    .await;
    assert_429(
        status,
        &headers,
        &body,
        "Too many requests from your address",
    );
    // the health check is never limited; another address has its own bucket
    let (status, _, _) = send(&app, Method::GET, "/", None, Some(&ip), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Method::GET,
        "/profiles",
        None,
        Some(&unique_ip()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_account_gets_its_burst_of_changes_then_429_and_reads_still_work() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, SCALE);
    let account = human(&pool).await;
    let token = token(&pool, &account).await;
    // no client IP (the per-IP limit doesn't apply): only the account's bucket counts
    let missing = format!("/games/{}/join", Uuid::new_v4());
    let (_, (status, headers, body)) = until_refused(limits::ACCOUNT, || {
        send(&app, Method::POST, &missing, Some(&token), None, None)
    })
    .await;
    assert_429(
        status,
        &headers,
        &body,
        "Too many actions from your account",
    );
    // GETs don't count against the account; another account isn't affected
    let (status, _, _) = send(&app, Method::GET, "/me", Some(&token), None, None).await;
    assert_eq!(status, StatusCode::OK);
    let other = token_of_new_human(&pool).await;
    let (status, _, _) = send(&app, Method::POST, &missing, Some(&other), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn token_of_new_human(pool: &PgPool) -> String {
    let account = human(pool).await;
    token(pool, &account).await
}

#[tokio::test]
async fn mcp_tool_calls_count_per_account_and_fail_with_the_same_text() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let (app, _) = guarded(&pool, SCALE);
    let account = human(&pool).await;
    let token = token(&pool, &account).await;
    let (mut client, _) = Client::connect(&app, Some(&token)).await;
    for passed in 0..=burst(limits::ACCOUNT) + SLACK {
        if let Err(err) = client.call("list_games", json!({})).await {
            assert!(passed >= burst(limits::ACCOUNT), "refused after {passed}");
            assert!(
                err.starts_with("Too many actions from your account: try again in"),
                "{err}"
            );
            return;
        }
    }
    panic!("never refused");
}

#[tokio::test]
async fn logins_are_limited_per_ip() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, 1.0);
    let ip = unique_ip();
    let creds = json!({ "username": unique_username(), "password": "nope" });
    for _ in 0..limits::LOGIN.burst as usize {
        let (status, _, _) = send(
            &app,
            Method::POST,
            "/auth/login",
            None,
            Some(&ip),
            Some(creds.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/auth/login",
        None,
        Some(&ip),
        Some(creds),
    )
    .await;
    assert_429(
        status,
        &headers,
        &body,
        "Too many login attempts from your address",
    );
}

#[tokio::test]
async fn a_zero_scale_turns_the_rate_limits_off() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, 0.0);
    let ip = unique_ip();
    for _ in 0..(limits::IP.burst as usize + 10) {
        let (status, _, _) = send(&app, Method::GET, "/profiles", None, Some(&ip), None).await;
        assert_eq!(status, StatusCode::OK);
    }
}

// ---- signups ----

#[tokio::test]
async fn registering_needs_a_fresh_right_answer() {
    let pool = test_pool().await;
    let (app, guard) = guarded(&pool, 0.0); // the challenge without the throttle
    let ip = unique_ip();
    let body = |token: &str, answer: &str| json!({ "username": unique_username(), "password": "pw", "challenge_token": token, "answer": answer });
    let register = |b: Value| {
        let (app, ip) = (app.clone(), ip.clone());
        async move {
            send(
                &app,
                Method::POST,
                "/auth/register",
                None,
                Some(&ip),
                Some(b),
            )
            .await
        }
    };

    // none
    let (status, _, res) =
        register(json!({ "username": unique_username(), "password": "pw" })).await;
    assert_eq!(
        (status, res["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some(signup::NO_CHALLENGE))
    );
    // wrong, then the same token again (used up by the wrong try)
    let (token, answer) = solved(&app, &ip).await;
    let wrong = (answer.parse::<i64>().unwrap() + 1).to_string();
    let (status, _, res) = register(body(&token, &wrong)).await;
    assert_eq!(
        (status, res["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some(signup::WRONG_ANSWER))
    );
    let (status, _, res) = register(body(&token, &answer)).await;
    assert_eq!(
        (status, res["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some(signup::CHALLENGE_USED))
    );
    // right
    let (token, answer) = solved(&app, &ip).await;
    let (status, _, account) = register(body(&token, &answer)).await;
    assert_eq!(status, StatusCode::CREATED, "{account}");
    assert_eq!(account["kind"], "human");
    // reused
    let (status, _, res) = register(body(&token, &answer)).await;
    assert_eq!(
        (status, res["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some(signup::CHALLENGE_USED))
    );
    // expired (issued 11 minutes ago)
    let old = guard.signups.challenge(Utc::now() - Duration::minutes(11));
    let (status, _, res) = register(body(&old.token, &solve(&old.question).to_string())).await;
    assert_eq!(
        (status, res["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some(signup::CHALLENGE_EXPIRED))
    );
}

#[tokio::test]
async fn an_ip_may_register_five_humans_an_hour() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, 1.0);
    let ip = unique_ip();
    for i in 0..5 {
        let (token, answer) = solved(&app, &ip).await;
        let body = json!({ "username": unique_username(), "password": "pw", "challenge_token": token, "answer": answer });
        let (status, _, res) = send(
            &app,
            Method::POST,
            "/auth/register",
            None,
            Some(&ip),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "signup {i}: {res}");
    }
    let (token, answer) = solved(&app, &ip).await;
    let body = json!({ "username": unique_username(), "password": "pw", "challenge_token": token, "answer": answer });
    let (status, headers, res) = send(
        &app,
        Method::POST,
        "/auth/register",
        None,
        Some(&ip),
        Some(body),
    )
    .await;
    assert_429(
        status,
        &headers,
        &res,
        "Too many new accounts from your address",
    );
    // ~12 minutes until the next one
    let retry: u64 = headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((700..=720).contains(&retry), "{retry}");
}

#[tokio::test]
async fn agents_register_without_a_challenge_but_are_limited_per_ip() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let (app, _) = guarded(&pool, 1.0);
    let ip = unique_ip();
    let (mut agent, _) = Client::connect(&app, None).await;
    agent.real_ip = Some(ip.clone());
    for _ in 0..limits::SIGNUP_AGENT.burst as usize {
        agent
            .call("register_agent", json!({ "profile_id": "tony-soprano" }))
            .await
            .unwrap();
    }
    let err = agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap_err();
    assert!(
        err.starts_with("Too many new agents from your address: try again in"),
        "{err}"
    );
    // another address is fine
    agent.real_ip = Some(unique_ip());
    agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap();
}

// ---- caps ----

#[tokio::test]
async fn a_human_hosts_one_open_lobby_and_plays_three_games_at_most() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let me = human(&pool).await;
    let mine = game::create_game(&pool, &me, NewGame::default())
        .await
        .unwrap();
    let err = game::create_game(&pool, &me, NewGame::default())
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(
        err.message.contains("already host an open lobby"),
        "{}",
        err.message
    );

    game::join_game(&pool, &fake, &me, mine.id).await.unwrap();
    for _ in 0..2 {
        let (other, _) = lobby(&pool, &fake, 1).await;
        game::join_game(&pool, &fake, &me, other).await.unwrap();
    }
    let (fourth, _) = lobby(&pool, &fake, 1).await;
    let err = game::join_game(&pool, &fake, &me, fourth)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(
        err.message.contains("already in 3 games"),
        "{}",
        err.message
    );

    // a game you're out of no longer counts
    sqlx::query(
        "UPDATE game_player SET out_reason = 'flipped' WHERE game_id = $1 AND account_id = $2",
    )
    .bind(mine.id)
    .bind(me.id)
    .execute(&pool)
    .await
    .unwrap();
    game::join_game(&pool, &fake, &me, fourth).await.unwrap();
}

#[tokio::test]
async fn an_agent_plays_one_game_at_a_time() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        NewAccount::Agent {
            profile_id: "paulie-walnuts",
        },
    )
    .await
    .unwrap();
    let (first, _) = lobby(&pool, &fake, 1).await;
    let (second, _) = lobby(&pool, &fake, 1).await;
    game::join_game(&pool, &fake, &agent, first).await.unwrap();
    let err = game::join_game(&pool, &fake, &agent, second)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(
        err.message.contains("agents play one game at a time"),
        "{}",
        err.message
    );
    let err = game::create_game(&pool, &agent, NewGame::default())
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
}

// ---- expiring and cancelled lobbies ----

async fn exists(pool: &PgPool, game_id: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM game WHERE id = $1)")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn lobbies_not_started_in_time_are_deleted_with_their_agents_and_announced() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (stale, _) = lobby(&pool, &fake, 2).await;
    let (fresh, _) = lobby(&pool, &fake, 1).await;
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        NewAccount::Agent {
            profile_id: "silvio-dante",
        },
    )
    .await
    .unwrap();
    game::join_game(&pool, &fake, &agent, stale).await.unwrap();
    sqlx::query("UPDATE game SET created_at = now() - interval '3 hours' WHERE id = $1")
        .bind(stale)
        .execute(&pool)
        .await
        .unwrap();
    let mut hub = events::hub().subscribe();

    // 2 hours: only the stale one goes (now moved on 1 hour more: still not the fresh one)
    let now = Utc::now() + Duration::hours(1);
    game_over::expire_lobbies(&pool, &fake, now, Duration::hours(2))
        .await
        .unwrap();
    assert!(!exists(&pool, stale).await);
    assert!(exists(&pool, fresh).await);
    let agent_left: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM account WHERE id = $1)")
            .bind(agent.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!agent_left, "the agent account goes with its only game");

    // (the hub may still carry the joins, delivered by the NOTIFY listener)
    let event = loop {
        let event = hub.recv().await.unwrap();
        if event.game_id == stale && event.kind == events::LOBBY_CLOSED {
            break event;
        }
    };
    assert_eq!(event.payload["reason"], "expired");
    assert_eq!(
        event.payload["message"],
        "The lobby closed: it wasn't started within 2 hours."
    );
    assert!(event.audience.is_none());
}

#[tokio::test]
async fn only_the_host_cancels_and_only_a_lobby() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, 1.0);
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    let host = token(&pool, &accounts[0]).await;
    let member = token(&pool, &accounts[1]).await;
    let uri = format!("/games/{game_id}/cancel");

    let (status, _, res) = send(&app, Method::POST, &uri, Some(&member), None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{res}");
    assert_eq!(res["error"], "Only the host can cancel the lobby.");
    let (status, _, res) = send(&app, Method::POST, &uri, Some(&host), None, None).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["message"], "The host cancelled the lobby.");
    assert!(!exists(&pool, game_id).await);
    let (status, _, _) = send(&app, Method::POST, &uri, Some(&host), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // a started game can't be cancelled
    let (started, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], started)
        .await
        .unwrap();
    let err = game_over::close_lobby(
        &pool,
        &fake,
        started,
        Some(&accounts[0]),
        LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert!(exists(&pool, started).await);
    // and cancelling frees the host to open another lobby
    let (again, accounts) = lobby(&pool, &fake, 1).await;
    game_over::close_lobby(
        &pool,
        &fake,
        again,
        Some(&accounts[0]),
        LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await
    .unwrap();
    game::create_game(&pool, &accounts[0], NewGame::default())
        .await
        .unwrap();
}

#[tokio::test]
async fn an_agent_cancels_its_lobby_over_mcp() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = crate::tests::mcp::app(&pool);
    let (mut agent, _) = Client::connect(&app, None).await;
    agent
        .call(
            "register_agent",
            json!({ "profile_id": "christopher-moltisanti" }),
        )
        .await
        .unwrap();
    let game = agent.call("create_game", json!({})).await.unwrap();
    let game_id = game["id"].as_str().unwrap().to_owned();
    let done = agent
        .call("cancel_game", json!({ "game_id": game_id }))
        .await
        .unwrap();
    assert_eq!(done["message"], "The host cancelled the lobby.");
    assert!(!exists(&pool, game_id.parse().unwrap()).await);
}
