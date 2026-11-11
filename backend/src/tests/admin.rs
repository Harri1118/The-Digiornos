//! Admin: who is one (ADMIN_USERNAMES), and the /admin routes.

use axum::http::{Method, StatusCode};

use crate::tests::{admin_token, call, human, test_app, test_pool, token};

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
