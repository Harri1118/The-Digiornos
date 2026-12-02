//! Guest "Play now" (auth/guests.rs, bots::quick_game): a guest account in one call, a quick game
//! against bots, the per-IP limit, a guest's caps and what it may not do, and the cleanup of idle
//! guests.

use std::sync::atomic::Ordering;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth;
use crate::game::{self, NewGame, game_over};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::abuse::{assert_429, guarded, send, unique_ip};
use crate::tests::mcp::{Client, mcp_on};
use crate::tests::{call, human, test_app, test_pool, token};

/// POST /auth/guest → (token, account).
async fn new_guest(app: &axum::Router) -> (String, Value) {
    let (status, body) = call(app, Method::POST, "/auth/guest", None, None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    (
        body["token"].as_str().unwrap().to_owned(),
        body["account"].clone(),
    )
}

fn uuid(v: &Value) -> Uuid {
    v.as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn play_now_makes_a_guest_and_a_started_game_against_three_bots() {
    let pool = test_pool().await;
    let app = test_app().await;
    let (token, account) = new_guest(&app).await;
    assert_eq!(account["kind"], "human");
    assert_eq!(account["guest"], true);
    let name = account["username"].as_str().unwrap();
    let digits = name.strip_prefix("Guest ").expect("Guest <n>");
    assert!(
        digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()),
        "{name}"
    );
    assert!(account["avatar"].is_string(), "a profile icon: {account}");

    // The session works like a login's.
    let (status, me) = call(&app, Method::GET, "/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (me["id"].clone(), me["is_admin"].clone()),
        (account["id"].clone(), json!(false))
    );

    let (status, game) = call(&app, Method::POST, "/games/quick", Some(&token), None).await;
    assert_eq!(status, StatusCode::CREATED, "{game}");
    assert_eq!(game["status"], "in_progress");
    assert_eq!(game["host_account_id"], account["id"]);
    assert_eq!(game["duration_minutes"], 10);
    let id = game["id"].as_str().unwrap();

    let (status, snap) = call(
        &app,
        Method::GET,
        &format!("/games/{id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{snap}");
    let players = snap["players"].as_array().unwrap();
    assert_eq!(players.len(), 4);
    let me = players.iter().find(|p| p["id"] == snap["me"]).unwrap();
    assert_eq!(
        (me["account_id"].clone(), me["kind"].clone()),
        (account["id"].clone(), json!("human"))
    );
    assert_eq!(players.iter().filter(|p| p["kind"] == "bot").count(), 3);
    let difficulties: Vec<String> =
        sqlx::query_scalar("SELECT difficulty FROM game_bot WHERE game_id = $1")
            .bind(uuid(&game["id"]))
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(difficulties, vec!["normal"; 3]);
}

#[tokio::test]
async fn a_logged_in_human_gets_the_quick_game_under_their_own_account() {
    let pool = test_pool().await;
    let app = test_app().await;
    let me = human(&pool).await;
    let t = token(&pool, &me).await;
    let (status, game) = call(&app, Method::POST, "/games/quick", Some(&t), None).await;
    assert_eq!(status, StatusCode::CREATED, "{game}");
    assert_eq!(game["host_account_id"], json!(me.id));
    assert_eq!(game["status"], "in_progress");
    // Humans may play 3 games at once: a second quick game is fine.
    let (status, _) = call(&app, Method::POST, "/games/quick", Some(&t), None).await;
    assert_eq!(status, StatusCode::CREATED);
    // No login, no quick game.
    let (status, _) = call(&app, Method::POST, "/games/quick", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_ip_may_make_ten_guests_an_hour() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, 1.0);
    let ip = unique_ip();
    for i in 0..10 {
        let (status, _, body) =
            send(&app, Method::POST, "/auth/guest", None, Some(&ip), None).await;
        assert_eq!(status, StatusCode::CREATED, "guest {i}: {body}");
    }
    let (status, headers, body) =
        send(&app, Method::POST, "/auth/guest", None, Some(&ip), None).await;
    assert_429(
        status,
        &headers,
        &body,
        "Too many guest accounts from your address",
    );
    // No challenge, and another address has its own allowance.
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/guest",
        None,
        Some(&unique_ip()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn a_guest_plays_one_game_at_a_time() {
    let pool = test_pool().await;
    let app = test_app().await;
    let fake = FakeParcels::new();
    let (t, account) = new_guest(&app).await;
    let (status, _) = call(&app, Method::POST, "/games/quick", Some(&t), None).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = call(&app, Method::POST, "/games/quick", Some(&t), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("guests play one game at a time"),
        "{body}"
    );
    // Nor a lobby of their own, nor someone else's.
    let (status, _) = call(&app, Method::POST, "/games", Some(&t), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let host = human(&pool).await;
    let other = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    let guest = auth::account_for_token(&pool, &t).await.unwrap().unwrap();
    let err = game::join_game(&pool, &fake, &guest, other.id)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    // The refused quick game left nothing behind: one game, the started one.
    let hosted: i64 = sqlx::query_scalar("SELECT count(*) FROM game WHERE host_account_id = $1")
        .bind(uuid(&account["id"]))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hosted, 1);
}

#[tokio::test]
async fn a_quick_game_that_fails_midway_deletes_its_lobby() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let me = human(&pool).await;
    fake.down.store(true, Ordering::SeqCst); // the join can't get a starting property
    let err = crate::bots::quick_game(&pool, &fake, &me)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_GATEWAY, "{}", err.message);
    let hosted: i64 = sqlx::query_scalar("SELECT count(*) FROM game WHERE host_account_id = $1")
        .bind(me.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hosted, 0, "no lobby left to count against the caps");
    // Back up: the next try works (no open lobby in the way).
    fake.down.store(false, Ordering::SeqCst);
    let game = crate::bots::quick_game(&pool, &fake, &me).await.unwrap();
    assert_eq!(game.status, "in_progress");
}

#[tokio::test]
async fn guests_cant_log_in_use_mcp_or_be_admins() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = test_app().await;
    let (t, account) = new_guest(&app).await;

    // No password to log in with (whatever is tried).
    let username = account["username"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/auth/login",
        None,
        Some(json!({ "username": username, "password": "" })),
    )
    .await;
    assert!(status.is_client_error());

    // MCP refuses a guest session, however it's sent.
    let (mut client, _) = Client::connect(&app, Some(&t)).await;
    let err = client.call("list_games", json!({})).await.unwrap_err();
    assert!(
        err.starts_with("Guest accounts play in the browser only"),
        "{err}"
    );
    let (mut client, _) = Client::connect(&app, None).await;
    let err = client
        .call("quick_game", json!({ "session_token": t }))
        .await
        .unwrap_err();
    assert!(
        err.starts_with("Guest accounts play in the browser only"),
        "{err}"
    );

    // Not an admin, even named like one.
    let mut guest = auth::account_for_token(&pool, &t).await.unwrap().unwrap();
    let (status, _) = call(&app, Method::GET, "/admin/profiles", Some(&t), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    guest.username = "test-admin-1".into();
    assert!(!auth::is_admin(&guest));
}

#[tokio::test]
async fn an_agent_gets_a_quick_game_over_mcp() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = test_app().await;
    let (mut agent, _) = Client::connect(&app, None).await;
    agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap();
    let game = agent.call("quick_game", json!({})).await.unwrap();
    assert_eq!(game["status"], "in_progress", "{game}");
    let bots: i64 = sqlx::query_scalar("SELECT count(*) FROM game_bot WHERE game_id = $1")
        .bind(uuid(&game["id"]))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(bots, 3);
}

/// Moves an account's creation and every session's last use `hours` into the past.
async fn age(pool: &PgPool, account: Uuid, hours: i64) {
    let then = Utc::now() - Duration::hours(hours);
    sqlx::query("UPDATE account SET created_at = $2 WHERE id = $1")
        .bind(account)
        .bind(then)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE session SET created_at = $2, last_seen_at = $2 WHERE account_id = $1")
        .bind(account)
        .bind(then)
        .execute(pool)
        .await
        .unwrap();
}

async fn exists(pool: &PgPool, account: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM account WHERE id = $1)")
        .bind(account)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn idle_guests_without_a_game_are_deleted_with_their_sessions() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let idle_hours = 24;
    let idle = Duration::hours(idle_hours);
    let mut guests = Vec::new();
    for _ in 0..4 {
        guests.push(auth::guests::create(&pool).await.unwrap().1);
    }
    let [gone, playing, fresh, active] = [&guests[0], &guests[1], &guests[2], &guests[3]];
    let ids: Vec<Uuid> = guests.iter().map(|g| g.id).collect();
    // `gone`: idle, no game, a placement from an earlier game.
    age(&pool, gone.id, idle_hours + 1).await;
    sqlx::query(
        "INSERT INTO placement (account_id, place, players, net_worth, ended_by, game_hours) \
         VALUES ($1, 1, 4, 1000, 'time_limit', 5)",
    )
    .bind(gone.id)
    .execute(&pool)
    .await
    .unwrap();
    // `playing`: idle, but in a lobby it hosts.
    age(&pool, playing.id, idle_hours + 1).await;
    let lobby = game::create_game(&pool, playing, NewGame::default())
        .await
        .unwrap();
    game::join_game(&pool, &fake, playing, lobby.id)
        .await
        .unwrap();
    // `active`: made long ago, but its session was used an hour ago.
    age(&pool, active.id, idle_hours + 1).await;
    sqlx::query(
        "UPDATE session SET last_seen_at = now() - interval '1 hour' WHERE account_id = $1",
    )
    .bind(active.id)
    .execute(&pool)
    .await
    .unwrap();

    let deleted = auth::guests::delete_idle(&pool, Utc::now(), idle, Some(&ids))
        .await
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(!exists(&pool, gone.id).await);
    for g in [playing, fresh, active] {
        assert!(exists(&pool, g.id).await, "{}", g.username);
    }
    let (sessions, placements): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM session WHERE account_id = $1), \
                (SELECT count(*) FROM placement WHERE account_id = $1)",
    )
    .bind(gone.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((sessions, placements), (0, 0));

    // Its game torn down (here: the lobby cancelled), `playing` goes on the next pass.
    game_over::close_lobby(
        &pool,
        &fake,
        lobby.id,
        None,
        game_over::LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await
    .unwrap();
    let deleted = auth::guests::delete_idle(&pool, Utc::now(), idle, Some(&ids))
        .await
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(!exists(&pool, playing.id).await);
    assert!(exists(&pool, fresh.id).await && exists(&pool, active.id).await);
    // Registered humans are never touched, however idle.
    let me = human(&pool).await;
    age(&pool, me.id, idle_hours * 10).await;
    let deleted = auth::guests::delete_idle(&pool, Utc::now(), idle, Some(&[me.id]))
        .await
        .unwrap();
    assert_eq!(deleted, 0);
}
