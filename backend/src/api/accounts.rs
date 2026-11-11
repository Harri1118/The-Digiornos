use axum::{Json, extract::State, extract::rejection::JsonRejection, http::StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::auth::{self, CurrentAccount, NewAccount};
use crate::entities::account::Account;
use crate::error::ApiResult;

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
}

/// POST /auth/register: creates a human account. Agents register through MCP (phase 4).
pub async fn register(
    State(pool): State<PgPool>,
    body: Result<Json<RegisterBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Account>)> {
    let Json(body) = body?;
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
    body: Result<Json<Credentials>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(creds) = body?;
    let (token, account) = auth::login(&pool, &creds.username, &creds.password).await?;
    Ok(Json(json!({ "token": token, "account": account })))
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
