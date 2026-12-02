use std::sync::Arc;

use axum::{Extension, Json, extract::State, extract::rejection::JsonRejection, http::StatusCode};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::auth::signup::Challenge;
use crate::auth::{self, CurrentAccount, NewAccount};
use crate::entities::account::Account;
use crate::error::ApiResult;
use crate::limits::{ClientIp, Guard};

/// Body of login.
#[derive(Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct RegisterBody {
    pub username: String,
    pub password: String,
    pub avatar: Option<String>, // the profile icon they picked (optional)
    /// From GET /auth/challenge, with the answer to its question (auth/signup.rs).
    pub challenge_token: Option<String>,
    pub answer: Option<String>,
}

/// GET /auth/challenge: a question to answer when registering (auth/signup.rs).
pub async fn challenge(State(guard): State<Arc<Guard>>) -> Json<Challenge> {
    Json(guard.signups.challenge(Utc::now()))
}

/// POST /auth/register: creates a human account (with a solved challenge, at most
/// limits::SIGNUP_HUMAN per IP). Agents register through MCP.
pub async fn register(
    State(pool): State<PgPool>,
    State(guard): State<Arc<Guard>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    body: Result<Json<RegisterBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Account>)> {
    let Json(body) = body?;
    guard.signups.check(
        body.challenge_token.as_deref(),
        body.answer.as_deref(),
        Utc::now(),
    )?;
    guard.signups.human_signup(ip)?;
    let avatar = body.avatar.as_deref();
    let account = auth::register(
        &pool,
        &body.username,
        &body.password,
        NewAccount::Human { avatar },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(account)))
}

/// POST /auth/login → `{ token, account }`.
pub async fn login(
    State(pool): State<PgPool>,
    State(guard): State<Arc<Guard>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    body: Result<Json<Credentials>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    guard.signups.login(ip)?;
    let Json(creds) = body?;
    let (token, account) = auth::login(&pool, &creds.username, &creds.password).await?;
    Ok(Json(json!({ "token": token, "account": account })))
}

/// POST /auth/guest ("Play now") → 201 `{ token, account }`: a temporary guest account and its
/// session, like a login (auth/guests.rs). No challenge; at most limits::SIGNUP_GUEST per IP.
pub async fn guest(
    State(pool): State<PgPool>,
    State(guard): State<Arc<Guard>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    guard.signups.guest_signup(ip)?;
    let (token, account) = auth::guests::create(&pool).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "token": token, "account": account })),
    ))
}

/// POST /auth/logout: ends the session whose token made the call.
pub async fn logout(State(pool): State<PgPool>, current: CurrentAccount) -> ApiResult<StatusCode> {
    auth::logout(&pool, &current.token).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /me: the logged-in account, plus `is_admin` (the webapp shows the Admin tab).
#[derive(Serialize)]
pub struct Me {
    #[serde(flatten)]
    pub account: Account,
    pub is_admin: bool,
}

pub async fn me(current: CurrentAccount) -> Json<Me> {
    let is_admin = auth::is_admin(&current.account);
    Json(Me {
        account: current.account,
        is_admin,
    })
}
