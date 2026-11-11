use axum::{Json, extract::State, extract::rejection::JsonRejection, http::StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use super::Credentials;
use crate::auth::{self, CurrentAccount};
use crate::error::ApiResult;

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
