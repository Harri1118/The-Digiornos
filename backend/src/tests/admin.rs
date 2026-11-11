//! Admin: who is one (ADMIN_USERNAMES), and the /admin routes that edit characters directly.
//! Each test creates its own `test-*` characters (the seed tests skip them) and deletes them at the end.

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::auth::{self, NewAccount};
use crate::game::{self, NewGame};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::mcp::{Client, app, mcp_on};
use crate::tests::{admin_token, call, human, test_app, test_pool, token, unique_username};

#[tokio::test]
async fn me_says_who_is_admin() {
    let app = test_app().await;
    let pool = test_pool().await;

    let admin = admin_token(&pool).await;
    let (status, me) = call(&app, Method::GET, "/me", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["username"], "test-admin-1");
    assert_eq!(
        me["is_admin"], true,
        "listed as \"Test-Admin-1\": any case matches"
    );

    let someone = human(&pool).await;
    let (_, me) = call(
        &app,
        Method::GET,
        "/me",
        Some(&token(&pool, &someone).await),
        None,
    )
    .await;
    assert_eq!(me["is_admin"], false);
}

/// A fresh character id + display name, and a valid create body for it.
fn new_character() -> (String, Value) {
    let hex = &Uuid::new_v4().simple().to_string()[..10];
    let id = format!("test-{hex}");
    let body = json!({
        "id": id,
        "display_name": format!("Test Character {hex}"),
        "persona": "A test character.",
        "voice": "Short and flat.",
        "playstyle": "Buys everything.",
        "sample_lines": ["  First line.  ", "", "Second line."],
        "reference_quotes": ["A quote."],
    });
    (id, body)
}

/// Removes a test character for good (tests only: the app retires, never deletes).
async fn cleanup(pool: &PgPool, id: &str) {
    sqlx::query("DELETE FROM account WHERE profile_id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM profile WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

/// An agent session playing `profile_id` (agents are never admins, even when their username is listed).
async fn agent_token(pool: &PgPool, username: &str, profile_id: &str) -> String {
    let _ = auth::register(pool, username, "pw", NewAccount::Agent { profile_id }).await;
    auth::login(pool, username, "pw").await.unwrap().0
}

#[tokio::test]
async fn only_admins_get_in() {
    let app = test_app().await;
    let pool = test_pool().await;
    let someone = token(&pool, &human(&pool).await).await;
    // "test-admin-2" is in TEST_ADMINS, but this account is an agent.
    let agent = agent_token(&pool, "test-admin-2", "tony-soprano").await;
    let (id, body) = new_character();

    let routes = [
        (Method::GET, "/admin/profiles".to_owned(), None),
        (Method::POST, "/admin/profiles".to_owned(), Some(body)),
        (
            Method::PUT,
            "/admin/profiles/tony-soprano".to_owned(),
            Some(json!({ "persona": "hacked" })),
        ),
        (
            Method::DELETE,
            "/admin/profiles/tony-soprano".to_owned(),
            None,
        ),
        (
            Method::PUT,
            "/admin/profiles/tony-soprano/relationships".to_owned(),
            Some(json!([])),
        ),
    ];
    for (method, uri, body) in routes {
        let (status, _) = call(&app, method.clone(), &uri, None, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        for who in [&someone, &agent] {
            let (status, err) = call(&app, method.clone(), &uri, Some(who), body.clone()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(err["error"], "Admins only.");
        }
    }
    let (status, _, _) = raw(
        &app,
        "/admin/profiles/tony-soprano/avatar",
        &someone,
        png(10),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, me) = call(&app, Method::GET, "/me", Some(&agent), None).await;
    assert_eq!(me["is_admin"], false);

    // Nothing changed.
    let (_, tony) = call(&app, Method::GET, "/profiles/tony-soprano", None, None).await;
    assert_ne!(tony["profile"]["persona"], "hacked");
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM profile WHERE id = $1)")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!exists);
}

#[tokio::test]
async fn create_edit_and_validation() {
    let app = test_app().await;
    let pool = test_pool().await;
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    let post = |body: Value| {
        let (app, admin) = (app.clone(), admin.clone());
        async move {
            call(
                &app,
                Method::POST,
                "/admin/profiles",
                Some(&admin),
                Some(body),
            )
            .await
        }
    };

    let (status, created) = post(body.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["id"], id);
    assert_eq!(created["avatar"], format!("players/{id}.jpg"));
    assert_eq!(
        created["sample_lines"],
        json!(["First line.", "Second line."])
    );
    assert_eq!(created["retired"], false);
    assert_eq!(created["relationships"], json!([]));

    // Listed (with everyone, alphabetical by display name).
    let (status, list) = call(&app, Method::GET, "/admin/profiles", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    let list = list.as_array().unwrap();
    assert!(list.iter().any(|p| p["id"] == id.as_str()));
    let names: Vec<String> = list
        .iter()
        .map(|p| p["display_name"].as_str().unwrap().to_owned())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
    let tony = list.iter().find(|p| p["id"] == "tony-soprano").unwrap();
    assert!(!tony["relationships"].as_array().unwrap().is_empty());
    assert!(tony["persona"].is_string() && tony["wins"].is_number());

    // Validation: every error says what's wrong.
    let with = |field: &str, value: Value| {
        let mut b = body.clone();
        b["id"] = json!(format!("{id}-x"));
        b["display_name"] = json!(format!("{} X", body["display_name"].as_str().unwrap()));
        b[field] = value;
        b
    };
    let cases = [
        (
            body.clone(),
            StatusCode::CONFLICT,
            format!("A profile with id \"{id}\" already exists."),
        ),
        (
            with(
                "display_name",
                json!(body["display_name"].as_str().unwrap().to_uppercase()),
            ),
            StatusCode::CONFLICT,
            format!(
                "Another profile is already called \"{}\".",
                body["display_name"].as_str().unwrap().to_uppercase()
            ),
        ),
        (
            with("id", json!("Tony_Soprano")),
            StatusCode::BAD_REQUEST,
            "id must be kebab-case".into(),
        ),
        (
            with("display_name", json!("  ")),
            StatusCode::BAD_REQUEST,
            "display_name must be 1-60 characters.".into(),
        ),
        (
            with("persona", json!(" ")),
            StatusCode::BAD_REQUEST,
            "persona must not be empty.".into(),
        ),
        (
            with("voice", json!("")),
            StatusCode::BAD_REQUEST,
            "voice must not be empty.".into(),
        ),
        (
            with("playstyle", json!("")),
            StatusCode::BAD_REQUEST,
            "playstyle must not be empty.".into(),
        ),
        (
            with("reference_quotes", json!(vec!["q"; 11])),
            StatusCode::BAD_REQUEST,
            "reference_quotes: at most 10 (got 11).".into(),
        ),
        (
            with("reference_quotes", json!(["one", "two\nlines"])),
            StatusCode::BAD_REQUEST,
            "reference_quotes: quote 2 must be one line.".into(),
        ),
    ];
    for (body, expected_status, expected) in cases {
        let (status, err) = post(body).await;
        assert_eq!(status, expected_status, "{err}");
        let message = err["error"].as_str().unwrap();
        assert!(message.starts_with(&expected), "{message}");
    }
    let (status, _) = post(json!({ "id": "test-missing-fields" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Edit: only what's sent changes; the id can't.
    let uri = format!("/admin/profiles/{id}");
    let (status, edited) = call(
        &app,
        Method::PUT,
        &uri,
        Some(&admin),
        Some(json!({ "voice": "Loud now.", "reference_quotes": ["New quote."] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["voice"], "Loud now.");
    assert_eq!(edited["reference_quotes"], json!(["New quote."]));
    assert_eq!(edited["persona"], "A test character.");
    let (status, err) = call(
        &app,
        Method::PUT,
        &uri,
        Some(&admin),
        Some(json!({ "id": "test-other" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap()
            .contains("id can't be changed")
    );
    let (status, err) = call(
        &app,
        Method::PUT,
        &uri,
        Some(&admin),
        Some(json!({ "persona": "" })),
    )
    .await;
    assert_eq!(
        (status, err["error"].as_str().unwrap()),
        (StatusCode::BAD_REQUEST, "persona must not be empty.")
    );
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/profiles/test-nobody",
        Some(&admin),
        Some(json!({ "voice": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    cleanup(&pool, &id).await;
}

#[tokio::test]
async fn relationships_are_replaced() {
    let app = test_app().await;
    let pool = test_pool().await;
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    call(
        &app,
        Method::POST,
        "/admin/profiles",
        Some(&admin),
        Some(body),
    )
    .await;
    let uri = format!("/admin/profiles/{id}/relationships");
    let put = |list: Value| {
        let (app, admin, uri) = (app.clone(), admin.clone(), uri.clone());
        async move { call(&app, Method::PUT, &uri, Some(&admin), Some(list)).await }
    };

    let (status, profile) = put(json!([
        { "other_profile_id": "tony-soprano", "attitude": "Fears him." },
        { "other_profile_id": "silvio-dante", "attitude": "  Likes his impressions.  " },
    ]))
    .await;
    assert_eq!(status, StatusCode::OK, "{profile}");
    assert_eq!(
        profile["relationships"],
        json!([
            { "other_profile_id": "tony-soprano", "attitude": "Fears him." },
            { "other_profile_id": "silvio-dante", "attitude": "Likes his impressions." },
        ]),
        "by the other's display name: Anthony Soprano, Silvio Dante"
    );

    let (_, profile) =
        put(json!([{ "other_profile_id": "paulie-walnuts", "attitude": "Avoids him." }])).await;
    assert_eq!(
        profile["relationships"],
        json!([{ "other_profile_id": "paulie-walnuts", "attitude": "Avoids him." }])
    );

    let bad = [
        (
            json!([{ "other_profile_id": id, "attitude": "Loves myself." }]),
            "Relationship 1: a character can't have a relationship with itself.",
        ),
        (
            json!([{ "other_profile_id": "test-nobody", "attitude": "?" }]),
            "No profile with id \"test-nobody\".",
        ),
        (
            json!([{ "other_profile_id": "tony-soprano", "attitude": " " }]),
            "Relationship 1 (\"tony-soprano\"): the attitude must not be empty.",
        ),
        (
            json!([
                { "other_profile_id": "tony-soprano", "attitude": "a" },
                { "other_profile_id": "tony-soprano", "attitude": "b" },
            ]),
            "Relationship 2: \"tony-soprano\" is listed twice; keep one.",
        ),
    ];
    for (list, expected) in bad {
        let (status, err) = put(list).await;
        assert_eq!(
            (status, err["error"].as_str().unwrap()),
            (StatusCode::BAD_REQUEST, expected)
        );
    }
    // A refused list changes nothing.
    let (_, list) = call(&app, Method::GET, "/admin/profiles", Some(&admin), None).await;
    let mine = list
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(mine["relationships"].as_array().unwrap().len(), 1);

    let (_, profile) = put(json!([])).await;
    assert_eq!(profile["relationships"], json!([]));
    cleanup(&pool, &id).await;
}

#[tokio::test]
async fn retire_hides_the_character_and_restore_brings_it_back() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    call(
        &app,
        Method::POST,
        "/admin/profiles",
        Some(&admin),
        Some(body),
    )
    .await;

    // An agent already playing the character before it's retired.
    let (mut playing, _) = Client::connect(&app, None).await;
    playing
        .call("register_agent", json!({ "profile_id": id }))
        .await
        .unwrap();

    let (status, retired) = call(
        &app,
        Method::DELETE,
        &format!("/admin/profiles/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(retired["retired"], true);
    assert!(retired["retired_at"].is_string());

    let listed = |profiles: &Value| {
        profiles
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == id.as_str())
    };
    let (_, public) = call(&app, Method::GET, "/profiles", None, None).await;
    assert!(!listed(&public), "hidden from GET /profiles");
    let (_, all) = call(&app, Method::GET, "/admin/profiles", Some(&admin), None).await;
    assert!(listed(&all), "the admin list keeps retired ones");
    let (mut agent, _) = Client::connect(&app, None).await;
    let mcp_list = agent.call("list_profiles", json!({})).await.unwrap();
    assert!(!listed(&mcp_list), "hidden from MCP list_profiles");
    let err = agent
        .call("register_agent", json!({ "profile_id": id }))
        .await
        .unwrap_err();
    assert!(err.contains("retired"), "{err}");

    // Records stay readable, and the agent already playing it keeps going.
    let (status, _) = call(&app, Method::GET, &format!("/profiles/{id}"), None, None).await;
    assert_eq!(status, StatusCode::OK);
    let card = playing.call("get_my_profile", json!({})).await.unwrap();
    assert_eq!(card["id"], id.as_str());

    // Restore.
    let (status, restored) = call(
        &app,
        Method::PUT,
        &format!("/admin/profiles/{id}"),
        Some(&admin),
        Some(json!({ "retired": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (restored["retired"].clone(), restored["retired_at"].clone()),
        (json!(false), Value::Null)
    );
    let (_, public) = call(&app, Method::GET, "/profiles", None, None).await;
    assert!(listed(&public));
    agent
        .call("register_agent", json!({ "profile_id": id }))
        .await
        .unwrap();

    cleanup(&pool, &id).await;
}

#[tokio::test]
async fn retiring_a_character_locks_out_its_agent_accounts() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let fake = FakeParcels::new();
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    let (_, created) = call(
        &app,
        Method::POST,
        "/admin/profiles",
        Some(&admin),
        Some(body),
    )
    .await;
    let name = created["display_name"].as_str().unwrap().to_owned();
    let locked_out = format!(
        "{name} is retired: agents can't log in as this character or join games with it until an admin \
         restores it. Register as another character (list_profiles)."
    );

    // An agent account for the character, logged in (REST token + an MCP session), already in a
    // running game, and a lobby it hasn't joined yet.
    let username = unique_username();
    let agent = auth::register(
        &pool,
        &username,
        "pw",
        NewAccount::Agent { profile_id: &id },
    )
    .await
    .unwrap();
    let session = auth::login(&pool, &username, "pw").await.unwrap().0;
    let (mut mcp, _) = Client::connect(&app, Some(&session)).await;
    let host = human(&pool).await;
    let playing = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    for account in [&host, &agent] {
        game::join_game(&pool, &fake, account, playing.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &host, playing.id)
        .await
        .unwrap();
    let lobby = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/admin/profiles/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // No login, REST or MCP (a wrong password still gets the usual 401).
    let creds = json!({ "username": username, "password": "pw" });
    let (status, body) = call(&app, Method::POST, "/auth/login", None, Some(creds)).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::FORBIDDEN, Some(locked_out.as_str()))
    );
    let wrong = json!({ "username": username, "password": "nope" });
    let (status, _) = call(&app, Method::POST, "/auth/login", None, Some(wrong)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (mut fresh, _) = Client::connect(&app, None).await;
    let err = fresh
        .call("login", json!({ "username": username, "password": "pw" }))
        .await
        .unwrap_err();
    assert!(err.contains(&locked_out), "{err}");
    // No new account for the character.
    let err = fresh
        .call("register_agent", json!({ "profile_id": id }))
        .await
        .unwrap_err();
    assert!(err.contains(&locked_out), "{err}");

    // The existing session can't join or create games, over REST or MCP.
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/games/{}/join", lobby.id),
        Some(&session),
        None,
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::FORBIDDEN, Some(locked_out.as_str()))
    );
    let (status, _) = call(
        &app,
        Method::POST,
        "/games",
        Some(&session),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for (tool, args) in [
        ("join_game", json!({ "game_id": lobby.id })),
        ("create_game", json!({})),
    ] {
        let err = mcp.call(tool, args).await.unwrap_err();
        assert!(err.contains(&locked_out), "{tool}: {err}");
    }

    // The game it's already in carries on: it still plays, and the game ends normally with it in the standings.
    let home: i64 =
        sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = (SELECT id FROM game_player WHERE game_id = $1 AND account_id = $2)")
            .bind(playing.id)
            .bind(agent.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let now = chrono::Utc::now();
    game::act(
        &pool,
        &fake,
        &agent,
        playing.id,
        home,
        game::Action::Sell,
        now,
    )
    .await
    .unwrap();
    mcp.call("get_game", json!({ "game_id": playing.id }))
        .await
        .unwrap();
    let started_at = sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
        "SELECT started_at FROM game WHERE id = $1",
    )
    .bind(playing.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let end = started_at + chrono::Duration::minutes(10);
    assert!(
        crate::game::game_over::check_game(&pool, playing.id, end)
            .await
            .unwrap()
    );
    let snap = game::snapshot(&pool, &host, playing.id, end).await.unwrap();
    let standings = snap.standings.unwrap();
    assert!(
        standings
            .iter()
            .any(|s| s.character.as_deref() == Some(id.as_str()) && s.out_reason.is_none())
    );

    // Restored: back in.
    call(
        &app,
        Method::PUT,
        &format!("/admin/profiles/{id}"),
        Some(&admin),
        Some(json!({ "retired": false })),
    )
    .await;
    let creds = json!({ "username": username, "password": "pw" });
    let (status, _) = call(&app, Method::POST, "/auth/login", None, Some(creds)).await;
    assert_eq!(status, StatusCode::OK);
    mcp.call("join_game", json!({ "game_id": lobby.id }))
        .await
        .unwrap();

    for game_id in [playing.id, lobby.id] {
        sqlx::query("DELETE FROM game WHERE id = $1")
            .bind(game_id)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM placement WHERE profile_id = $1")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    cleanup(&pool, &id).await;
}

/// A tiny "PNG": the signature plus padding (the server only sniffs the first bytes).
fn png(len: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(len, 0);
    bytes
}

/// POSTs raw bytes (an image upload); returns status, headers and the body bytes.
async fn raw(
    app: &Router,
    uri: &str,
    token: &str,
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = Request::post(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(body))
        .unwrap();
    send(app, req).await
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

#[tokio::test]
async fn avatar_upload_and_serve() {
    let app = test_app().await;
    let pool = test_pool().await;
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    call(
        &app,
        Method::POST,
        "/admin/profiles",
        Some(&admin),
        Some(body),
    )
    .await;
    let upload = format!("/admin/profiles/{id}/avatar");
    let serve = format!("/profiles/{id}/avatar");

    // Nothing uploaded yet: the webapp uses the bundled picture (or initials).
    let (status, _, _) = send(&app, Request::get(&serve).body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let picture = png(5_000);
    let (status, _, profile) = raw(&app, &upload, &admin, picture.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let profile: Value = serde_json::from_slice(&profile).unwrap();
    let avatar = profile["avatar"].as_str().unwrap().to_owned();
    assert!(avatar.starts_with(&format!("{serve}?v=")), "{avatar}");

    let (status, headers, bytes) =
        send(&app, Request::get(&avatar).body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, picture);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=86400");
    let etag = headers[header::ETAG].clone();
    let (status, _, _) = send(
        &app,
        Request::get(&serve)
            .header(header::IF_NONE_MATCH, etag)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);

    // GET /profiles shows the new path, so every client picks the picture up.
    let (_, public) = call(&app, Method::GET, "/profiles", None, None).await;
    let listed = public
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(listed["avatar"], avatar.as_str());

    // A new upload changes the version (caches refresh).
    let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0];
    jpg.resize(100, 0);
    let (_, _, profile) = raw(&app, &upload, &admin, jpg.clone()).await;
    let profile: Value = serde_json::from_slice(&profile).unwrap();
    assert_ne!(profile["avatar"], avatar.as_str());
    let (_, headers, bytes) = send(&app, Request::get(&serve).body(Body::empty()).unwrap()).await;
    assert_eq!(
        (headers[header::CONTENT_TYPE].to_str().unwrap(), bytes),
        ("image/jpeg", jpg)
    );

    // Refused: not an image, too big, no such profile.
    let error = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["error"].clone();
    let (status, _, err) = raw(&app, &upload, &admin, b"GIF89a....".to_vec()).await;
    assert_eq!(
        (status, error(&err)),
        (
            StatusCode::BAD_REQUEST,
            json!("Pictures must be JPG, PNG or WebP files.")
        )
    );
    let (status, _, err) = raw(&app, &upload, &admin, png(2 * 1024 * 1024 + 1)).await;
    assert_eq!(
        (status, error(&err)),
        (
            StatusCode::PAYLOAD_TOO_LARGE,
            json!("Pictures must be 2 MB or smaller.")
        )
    );
    let (status, _, _) = raw(&app, &upload, &admin, png(2 * 1024 * 1024)).await;
    assert_eq!(status, StatusCode::OK, "exactly 2 MB is fine");
    let (status, _, _) = raw(&app, "/admin/profiles/test-nobody/avatar", &admin, png(100)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    cleanup(&pool, &id).await;
}

#[tokio::test]
async fn the_character_card_reflects_edits() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let admin = admin_token(&pool).await;
    let (id, body) = new_character();
    call(
        &app,
        Method::POST,
        "/admin/profiles",
        Some(&admin),
        Some(body),
    )
    .await;

    let (mut agent, _) = Client::connect(&app, None).await;
    agent
        .call("register_agent", json!({ "profile_id": id }))
        .await
        .unwrap();
    let card = agent.call("get_my_profile", json!({})).await.unwrap();
    assert_eq!(card["persona"], "A test character.");

    call(
        &app,
        Method::PUT,
        &format!("/admin/profiles/{id}"),
        Some(&admin),
        Some(json!({
            "display_name": format!("Renamed {id}"),
            "persona": "A sharper persona.",
            "sample_lines": ["Brand new line."],
            "reference_quotes": ["Brand new quote."],
        })),
    )
    .await;
    let card = agent.call("get_my_profile", json!({})).await.unwrap();
    assert_eq!(card["display_name"], format!("Renamed {id}"));
    assert_eq!(card["persona"], "A sharper persona.");
    assert_eq!(card["sample_lines"], json!(["Brand new line."]));
    assert_eq!(
        card["reference_quotes"]["quotes"],
        json!(["Brand new quote."])
    );

    cleanup(&pool, &id).await;
}
