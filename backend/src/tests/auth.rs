//! Accounts and sessions over REST: register, login, logout, /me, and agents needing a profile.

use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::auth;
use crate::tests::{call, test_app, test_pool, unique_username};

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
