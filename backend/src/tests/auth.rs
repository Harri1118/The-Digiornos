//! Integration tests against TEST_DATABASE_URL (digiornos_test). Tests share the database and
//! run in parallel, so each one uses its own random usernames and only checks rows it created.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use std::sync::Arc;

use crate::parcelAPI::fake::FakeParcels;
use crate::{api, auth, db};

pub(crate) async fn test_pool() -> PgPool {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must be set (see .env.example)");
    db::connect(&url).await.expect("test database")
}

/// The router over the test database, with a fake parcel API.
pub(crate) async fn test_app() -> Router {
    api::router(api::AppState {
        pool: test_pool().await,
        parcels: Arc::new(FakeParcels::new()),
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

#[tokio::test]
async fn register_login_me_logout() {
    let app = test_app().await;
    let username = unique_username();
    let creds = json!({ "username": username, "password": "hunter2" });
    let mut register = creds.clone();
    register["avatar"] = json!("players/silvio-dante.jpg"); // optional profile icon

    let (status, account) = call(&app, Method::POST, "/auth/register", None, Some(register)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(account["username"], username);
    assert_eq!(account["avatar"], "players/silvio-dante.jpg");
    assert_eq!(account["kind"], "human");
    assert!(
        account.get("password").is_none(),
        "password must never be returned"
    );

    let (status, body) = call(&app, Method::POST, "/auth/login", None, Some(creds)).await;
    assert_eq!(status, StatusCode::OK);
    let token = body["token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 64);
    assert_eq!(body["account"]["id"], account["id"]);

    let (status, me) = call(&app, Method::GET, "/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["id"], account["id"]);

    let (status, _) = call(&app, Method::POST, "/auth/logout", Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = call(&app, Method::GET, "/me", Some(&token), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the token dies with the session"
    );
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn wrong_password_is_401() {
    let app = test_app().await;
    let username = unique_username();
    call(
        &app,
        Method::POST,
        "/auth/register",
        None,
        Some(json!({ "username": username, "password": "right" })),
    )
    .await;

    let (status, body) = call(
        &app,
        Method::POST,
        "/auth/login",
        None,
        Some(json!({ "username": username, "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "wrong username or password");

    let (status, _) = call(
        &app,
        Method::POST,
        "/auth/login",
        None,
        Some(json!({ "username": unique_username(), "password": "x" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "unknown user looks the same as a wrong password"
    );
}

#[tokio::test]
async fn duplicate_username_is_409() {
    let app = test_app().await;
    let creds = json!({ "username": unique_username(), "password": "pw" });
    let (status, _) = call(
        &app,
        Method::POST,
        "/auth/register",
        None,
        Some(creds.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = call(&app, Method::POST, "/auth/register", None, Some(creds)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "username taken");
}

#[tokio::test]
async fn bad_input_is_400_json() {
    let app = test_app().await;
    for body in [
        json!({ "username": "   ", "password": "pw" }),
        json!({ "username": unique_username(), "password": "" }),
        json!({ "username": "no-password" }),
    ] {
        let (status, res) = call(&app, Method::POST, "/auth/register", None, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(res["error"].is_string());
    }
}

#[tokio::test]
async fn missing_or_invalid_token_is_401() {
    let app = test_app().await;
    let (status, body) = call(&app, Method::GET, "/me", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "missing bearer token");
    let (status, body) = call(&app, Method::GET, "/me", Some("not-a-real-token"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "invalid or expired session");
}

#[tokio::test]
async fn agents_need_a_real_profile() {
    let pool = test_pool().await;
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Agent {
            profile_id: "silvio-dante",
        },
    )
    .await
    .unwrap();
    assert_eq!(agent.kind, "agent");
    assert_eq!(agent.profile_id.as_deref(), Some("silvio-dante"));

    let err = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Agent {
            profile_id: "nobody",
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn profile_seed_has_the_31_characters() {
    let pool = test_pool().await;
    let rows: Vec<(String, String, String, String, String)> =
        sqlx::query_as("SELECT id, avatar, persona, voice, playstyle FROM profile ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        ids,
        [
            "adriana-la-cerva",
            "aj-soprano",
            "annalisa-zucca",
            "artie-bucco",
            "big-pussy-bonpensiero",
            "bobby-baccalieri",
            "carmela-soprano",
            "carmine-lupertazzi-jr",
            "carmine-lupertazzi-sr",
            "charmaine-bucco",
            "christopher-moltisanti",
            "feech-la-manna",
            "furio-giunta",
            "hesh-rabkin",
            "jackie-aprile-jr",
            "jackie-aprile-sr",
            "jennifer-melfi",
            "johnny-sack",
            "junior-soprano",
            "livia-soprano",
            "massive-genius",
            "meadow-soprano",
            "noah-tannenbaum",
            "paulie-walnuts",
            "phil-leotardo",
            "ralph-cifaretto",
            "richie-aprile",
            "silvio-dante",
            "sungyon-kim",
            "tony-soprano",
            "vito-spatafore"
        ]
    );
    for (id, avatar, persona, voice, playstyle) in &rows {
        assert_eq!(avatar, &format!("players/{id}.jpg"));
        assert!(
            !persona.trim().is_empty() && !voice.trim().is_empty() && !playstyle.trim().is_empty(),
            "{id}"
        );
    }
}

/// Every character has enough to stay in voice: sample lines, a few reference quotes at most, and
/// relationships (more for the main cast). Nobody has a relationship with themselves.
#[tokio::test]
async fn every_profile_has_character_details() {
    const MINOR: [&str; 4] = [
        "sungyon-kim",
        "massive-genius",
        "noah-tannenbaum",
        "annalisa-zucca",
    ];
    let pool = test_pool().await;
    let rows: Vec<(String, Vec<String>, Vec<String>, i64)> = sqlx::query_as(
        "SELECT p.id, p.sample_lines, p.reference_quotes,
                (SELECT count(*) FROM profile_relationship r WHERE r.profile_id = p.id)
         FROM profile p ORDER BY p.id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 31);
    for (id, sample_lines, reference_quotes, relationships) in &rows {
        assert!(sample_lines.len() >= 5, "{id}: {} sample lines", sample_lines.len());
        assert!(reference_quotes.len() <= 3, "{id}: {} reference quotes", reference_quotes.len());
        let min = if MINOR.contains(&id.as_str()) { 1 } else { 3 };
        assert!(*relationships >= min, "{id}: {relationships} relationships");
    }
    let self_links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM profile_relationship WHERE profile_id = other_profile_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(self_links, 0);
}

/// Deleting a GAME takes every row of that game with it (and leaves the accounts alone).
#[tokio::test]
async fn deleting_a_game_cascades() {
    let pool = test_pool().await;
    let host = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();
    let rival = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();

    // One of everything, all in one game.
    let game_id: Uuid = sqlx::query_scalar(
        "WITH g AS (INSERT INTO game (host_account_id, property_count) VALUES ($1, 10) RETURNING id),
         p1 AS (INSERT INTO game_player (game_id, account_id, character) SELECT id, $1, 'tony-soprano' FROM g RETURNING id, game_id),
         p2 AS (INSERT INTO game_player (game_id, account_id, character) SELECT id, $2, 'phil-leotardo' FROM g RETURNING id),
         prop AS (INSERT INTO game_property (game_id, bbl, owner_player_id, worth) SELECT p1.game_id, 1000010001, p1.id, 5000 FROM p1 RETURNING game_id, bbl),
         crew AS (INSERT INTO crew (game_id, capo_player_id, name) SELECT game_id, id, 'The Bada Bing' FROM p1 RETURNING id),
         ci AS (INSERT INTO crew_invite (crew_id, from_player_id, to_player_id) SELECT crew.id, p1.id, p2.id FROM crew, p1, p2),
         a AS (INSERT INTO auction (game_id, bbl, seller_player_id, visibility, opening_price, ends_at)
               SELECT prop.game_id, prop.bbl, p1.id, 'private', 100, now() + interval '1 minute' FROM prop, p1 RETURNING id),
         b AS (INSERT INTO bid (auction_id, bidder_player_id, amount) SELECT a.id, p2.id, 150 FROM a, p2),
         ai AS (INSERT INTO auction_invite (auction_id, player_id) SELECT a.id, p2.id FROM a, p2),
         s AS (INSERT INTO sitdown (game_id, caller_player_id) SELECT game_id, id FROM p1 RETURNING id, game_id),
         sm AS (INSERT INTO sitdown_member (sitdown_id, player_id) SELECT s.id, p2.id FROM s, p2),
         sc AS (INSERT INTO chat_message (game_id, sender_player_id, sitdown_id, kind, body) SELECT s.game_id, p1.id, s.id, 'text', 'hi' FROM s, p1),
         dm AS (INSERT INTO dm_thread (game_id, requester_player_id, recipient_player_id) SELECT p1.game_id, p1.id, p2.id FROM p1, p2 RETURNING id, game_id),
         dc AS (INSERT INTO chat_message (game_id, sender_player_id, dm_thread_id, kind, body) SELECT dm.game_id, p2.id, dm.id, 'sticker', '🍝' FROM dm, p2),
         n AS (INSERT INTO news_item (game_id, kind, text, actor_player_id) SELECT game_id, 'sale', 'sold', id FROM p1),
         l AS (INSERT INTO ledger_entry (game_id, player_id, amount, reason) SELECT game_id, id, 100000, 'start' FROM p1),
         e AS (INSERT INTO game_event (game_id, type, audience) SELECT p1.game_id, 'chat', ARRAY[p1.id] FROM p1)
         SELECT id FROM g",
    )
    .bind(host.id)
    .bind(rival.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Rows reachable from this game, per table (indirect tables are counted through their parent).
    let count_sql = "SELECT
        (SELECT count(*) FROM game WHERE id = $1)
      + (SELECT count(*) FROM game_player WHERE game_id = $1)
      + (SELECT count(*) FROM game_property WHERE game_id = $1)
      + (SELECT count(*) FROM crew WHERE game_id = $1)
      + (SELECT count(*) FROM crew_invite JOIN crew ON crew.id = crew_id WHERE crew.game_id = $1)
      + (SELECT count(*) FROM auction WHERE game_id = $1)
      + (SELECT count(*) FROM bid JOIN auction ON auction.id = auction_id WHERE auction.game_id = $1)
      + (SELECT count(*) FROM auction_invite JOIN auction ON auction.id = auction_id WHERE auction.game_id = $1)
      + (SELECT count(*) FROM sitdown WHERE game_id = $1)
      + (SELECT count(*) FROM sitdown_member JOIN sitdown ON sitdown.id = sitdown_id WHERE sitdown.game_id = $1)
      + (SELECT count(*) FROM dm_thread WHERE game_id = $1)
      + (SELECT count(*) FROM chat_message WHERE game_id = $1)
      + (SELECT count(*) FROM news_item WHERE game_id = $1)
      + (SELECT count(*) FROM ledger_entry WHERE game_id = $1)
      + (SELECT count(*) FROM game_event WHERE game_id = $1)";
    let before: i64 = sqlx::query_scalar(count_sql)
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        before, 17,
        "one game, 2 players, 2 chat messages, one of everything else"
    );

    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();

    let after: i64 = sqlx::query_scalar(count_sql)
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, 0);
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM account WHERE id = ANY($1)")
        .bind(vec![host.id, rival.id])
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(accounts, 2, "accounts outlive the game");
}

/// Placements outlive the game (no FK to it), and a human's survive their account's deletion.
#[tokio::test]
async fn placements_survive_the_game_and_the_account() {
    let pool = test_pool().await;
    let human = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();
    let game_id: Uuid = sqlx::query_scalar(
        "INSERT INTO game (host_account_id, property_count) VALUES ($1, 10) RETURNING id",
    )
    .bind(human.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO placement (account_id, profile_id, place, players, net_worth, ended_by, out_reason, game_hours)
         VALUES ($1, NULL, 1, 2, 150000, 'time_limit', NULL, 60),
                (NULL, 'phil-leotardo', 2, 2, 90000, 'time_limit', 'debt', 60)
         RETURNING id",
    )
    .bind(human.id)
    .fetch_all(&pool)
    .await
    .unwrap();

    // Both owners at once is refused.
    let both = sqlx::query(
        "INSERT INTO placement (account_id, profile_id, place, players, net_worth, ended_by, game_hours)
         VALUES ($1, 'tony-soprano', 1, 1, 0, 'last_standing', 1)",
    )
    .bind(human.id)
    .execute(&pool)
    .await;
    assert!(both.is_err());

    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM account WHERE id = $1")
        .bind(human.id)
        .execute(&pool)
        .await
        .unwrap();
    let left: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT account_id, profile_id FROM placement WHERE id = ANY($1) ORDER BY id",
    )
    .bind(&ids)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        left,
        [(None, None), (None, Some("phil-leotardo".to_owned()))]
    );
    sqlx::query("DELETE FROM placement WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&pool)
        .await
        .unwrap();
}
