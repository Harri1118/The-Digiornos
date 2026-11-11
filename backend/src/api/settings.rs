//! Server settings (tasks/contracts/realtime.md §5): for now the MCP on/off switch. Admin routes,
//! not player actions, so they have no MCP tool (the parity test excludes /settings/*).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;

use crate::api::trace::Quiet;
use crate::auth::{self, CurrentAccount};
use crate::error::{ApiError, ApiResult};
use crate::logging::Throttle;

pub const MCP_OFF: &str = "AI agents are turned off on this server.";

#[derive(Debug, Serialize, Deserialize)]
pub struct McpSetting {
    pub enabled: bool,
}

/// Whether AI agents may use /mcp (off unless a human turned it on).
pub async fn mcp_enabled(pool: &PgPool) -> ApiResult<bool> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM server_setting WHERE key = 'mcp_enabled'")
            .fetch_optional(pool)
            .await?;
    Ok(value.and_then(|v| v.as_bool()).unwrap_or(false))
}

pub async fn set_mcp_enabled(pool: &PgPool, enabled: bool) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO server_setting (key, value) VALUES ('mcp_enabled', $1) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(json!(enabled))
    .execute(pool)
    .await?;
    Ok(())
}

/// GET /settings/mcp (no login needed: the webapp shows the switch).
pub async fn get_mcp(State(pool): State<PgPool>) -> ApiResult<Json<McpSetting>> {
    Ok(Json(McpSetting {
        enabled: mcp_enabled(&pool).await?,
    }))
}

/// PUT /settings/mcp { enabled }: admins only (the /admin page; agents never are).
pub async fn put_mcp(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    body: Result<Json<McpSetting>, JsonRejection>,
) -> ApiResult<Json<McpSetting>> {
    auth::require_admin(&current.account)?;
    let Json(setting) = body?;
    set_mcp_enabled(&pool, setting.enabled).await?;
    tracing::info!(enabled = setting.enabled, "MCP switch set");
    Ok(Json(setting))
}

/// In front of /mcp: 503 with MCP_OFF while it's switched off (checked on every request, so the
/// switch takes effect at once; requests already running finish). Logged at info at most once a
/// minute (with how many were refused meanwhile): an agent retrying in a loop can't flood the logs.
pub async fn mcp_gate(State(pool): State<PgPool>, request: Request, next: Next) -> Response {
    static REFUSALS: Throttle = Throttle::new(Duration::from_secs(60));
    match mcp_enabled(&pool).await {
        Ok(true) => next.run(request).await,
        Ok(false) => {
            if let Some(suppressed) = REFUSALS.allow() {
                tracing::info!(
                    status = 503,
                    suppressed,
                    "MCP is switched off: refusing /mcp requests"
                );
            }
            let mut response = ApiError::new(StatusCode::SERVICE_UNAVAILABLE, MCP_OFF).response();
            response.extensions_mut().insert(Quiet);
            response
        }
        Err(err) => err.into_response(),
    }
}
