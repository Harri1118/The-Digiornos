use axum::{Json, extract::State, extract::rejection::JsonRejection, http::StatusCode};
use serde::Deserialize;
use sqlx::PgPool;

use crate::auth::{self, NewAccount};
use crate::entities::account::Account;
use crate::error::ApiResult;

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
