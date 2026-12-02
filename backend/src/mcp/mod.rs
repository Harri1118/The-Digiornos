//! The MCP server at `/mcp` (streamable HTTP, rmcp): AI agents play the bot characters with the
//! same powers as human players. Every tool calls the same service function as its REST route
//! (game/, game/game_over.rs, game/records.rs, auth.rs); tests/mcp.rs fails if a REST route has no tool.
//!
//! ## Which account a tool call acts as
//! An agent logs in with `register_agent` (new) or `login` (returning); both open an ordinary
//! SESSION row, exactly like REST login, and the account is resolved from a session token on
//! every call, so logout, expiry and the latest balance always apply. The token comes from, in order:
//! 1. the tool's `session_token` argument: for stateless clients (MCP 2026-07-28 has no sessions,
//!    so the server keeps nothing between requests), the agent passes back what login returned;
//! 2. the MCP session's login: on session clients (MCP <= 2025-11-25, `Mcp-Session-Id`), rmcp
//!    builds one `DigiornosMcp` per MCP session, so `register_agent` / `login` store the token
//!    in that instance and later calls in the same session just work;
//! 3. `Authorization: Bearer <token>` on the HTTP request, for clients configured with a token.

pub mod character;
mod tools;

use std::sync::{Arc, LazyLock, Mutex};

use axum::http::{header, request::Parts};
use chrono::Utc;
use rmcp::RoleServer;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode, ErrorData,
    Implementation, PromptMessage, Role, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, prompt, prompt_handler, prompt_router, tool_handler};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::api::AppState;
use crate::auth;
use crate::entities::account::Account;
use crate::error::{ApiError, ApiResult};
use crate::game::records;
use crate::game::{self, Action};
use character::{Others, STAY_IN_CHARACTER};
use tools::PropertyArgs;
#[cfg(test)]
pub(crate) use tools::tool_names;

/// Closes open MCP streams on shutdown, so a redeploy isn't held up by an agent's open connection.
static SHUTDOWN: LazyLock<CancellationToken> = LazyLock::new(CancellationToken::new);

pub fn shutdown() {
    SHUTDOWN.cancel();
}

/// The `/mcp` endpoint. Host validation (rmcp's guard against DNS rebinding on local servers) is
/// off: this is a public API on Railway, authenticated by bearer tokens, not ambient credentials.
pub fn service(state: AppState) -> StreamableHttpService<DigiornosMcp, LocalSessionManager> {
    let config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_cancellation_token(SHUTDOWN.clone());
    StreamableHttpService::new(
        move || Ok(DigiornosMcp::new(state.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    )
}

#[derive(Clone)]
pub struct DigiornosMcp {
    state: AppState,
    /// This MCP session's login (see the module docs).
    login: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayAsArgs {
    /// The character, e.g. "tony-soprano".
    pub profile_id: String,
}

// ---- results ----

/// A service result as a tool result: the JSON on success, the server's message as a tool error
/// (e.g. the cooldown's "you can buy or sell again in 163 seconds"), never a protocol error.
/// An error is logged like an HTTP one (a 5xx with its cause) and goes on the call's log line.
fn reply<T: Serialize>(result: ApiResult<T>) -> Result<CallToolResult, ErrorData> {
    Ok(match result {
        Ok(value) => {
            let text =
                serde_json::to_string(&value).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
            CallToolResult::success(vec![ContentBlock::text(text)])
        }
        Err(err) => {
            err.log();
            tracing::Span::current().record("error", err.message.as_str());
            CallToolResult::error(vec![ContentBlock::text(err.message)])
        }
    })
}

/// Adds the one-line "You are …" reminder to a result object.
fn with_reminder<T: Serialize>(value: T, reminder: Option<String>) -> ApiResult<Value> {
    let mut value =
        serde_json::to_value(value).map_err(|e| ApiError::bad_request(e.to_string()))?;
    if let (Some(reminder), Value::Object(map)) = (reminder, &mut value) {
        map.insert("reminder".into(), Value::String(reminder));
    }
    Ok(value)
}

fn random_hex(bytes: usize) -> String {
    (0..bytes)
        .map(|_| format!("{:02x}", rand::random::<u8>()))
        .collect()
}

impl DigiornosMcp {
    fn new(state: AppState) -> Self {
        Self {
            state,
            login: Arc::new(Mutex::new(None)),
        }
    }

    fn pool(&self) -> &sqlx::PgPool {
        &self.state.pool
    }

    fn remember(&self, token: Option<String>) {
        *self.login.lock().expect("login lock") = token;
    }

    /// The account this call acts as (see the module docs for the order).
    async fn account(&self, parts: &Parts, session_token: Option<&str>) -> ApiResult<Account> {
        let bearer = || {
            parts
                .headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .map(|t| t.trim().to_owned())
        };
        let token = session_token
            .map(str::to_owned)
            .or_else(|| self.login.lock().expect("login lock").clone())
            .or_else(bearer)
            .ok_or_else(|| {
                ApiError::unauthorized(
                    "Not logged in: call register_agent (new agent) or login first.",
                )
            })?;
        let account = auth::account_for_token(self.pool(), &token)
            .await?
            .ok_or_else(|| ApiError::unauthorized("That session has ended: call login again."))?;
        crate::logging::record_account(&account); // on the tool call's log line
        // Guests ("Play now") play in the browser; MCP is for agents and registered accounts.
        if account.guest {
            return Err(ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "Guest accounts play in the browser only: register an account, or register_agent as a character.",
            ));
        }
        // Every logged-in tool call counts against the account's rate limit (limits.rs).
        self.state.guard.account_action(account.id)?;
        // Any MCP call counts as being at the table (presence.rs).
        crate::game::presence::agent_called(self.pool(), account.id).await;
        Ok(account)
    }

    async fn property_action(
        &self,
        parts: &Parts,
        a: PropertyArgs,
        action: Action,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(parts, a.session_token.as_deref()).await?;
                let parcels = self.state.parcels.as_ref();
                game::act(
                    self.pool(),
                    parcels,
                    &account,
                    a.game_id,
                    a.bbl,
                    action,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }
}

#[prompt_router]
impl DigiornosMcp {
    /// Play as a character: its card, how to play, and the rule to stay in character.
    #[prompt(name = "play_as")]
    async fn play_as(
        &self,
        Parameters(a): Parameters<PlayAsArgs>,
    ) -> Result<Vec<PromptMessage>, ErrorData> {
        let profile = records::profile(self.pool(), &a.profile_id)
            .await
            .map_err(|e| ErrorData::invalid_params(e.message, None))?;
        let card = character::card(self.pool(), profile, Others::All)
            .await
            .map_err(|e| ErrorData::internal_error(e.message, None))?;
        let guide = character::game_guide();
        let text = format!(
            "{}\n## How to play\n{guide}\n\n## The one rule\n{STAY_IN_CHARACTER}\n\n\
             Start with register_agent {{ \"profile_id\": \"{}\" }}, then get_my_profile.",
            card.to_markdown(),
            card.id,
        );
        Ok(vec![PromptMessage::new_text(Role::User, text)])
    }
}

#[tool_handler]
#[prompt_handler]
impl ServerHandler for DigiornosMcp {
    /// What `#[tool_handler]` would generate, in an `mcp_tool` span, plus one log line per call:
    /// the tool, the account and character (recorded by `account` / login), how long it took, and
    /// whether it worked (the error message if not). Never the arguments: they hold passwords and
    /// session tokens.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let span = tracing::info_span!(
            "mcp_tool",
            tool = %request.name,
            account_id = tracing::field::Empty,
            profile = tracing::field::Empty,
            error = tracing::field::Empty, // a tool error's message (reply)
        );
        let started = std::time::Instant::now();
        let call = ToolCallContext::new(self, request, context);
        let result = Self::tool_router()
            .call(call)
            .instrument(span.clone())
            .await;
        let duration_ms = crate::logging::ms(started.elapsed());
        span.in_scope(|| match &result {
            Ok(CallToolResponse::Complete(r)) if r.is_error == Some(true) => {
                tracing::info!(ok = false, duration_ms, "tool call");
            }
            Ok(_) => tracing::info!(ok = true, duration_ms, "tool call"),
            // A protocol error: unknown tool, or arguments that don't parse (whose message can
            // quote them, so it isn't logged).
            Err(err) => {
                let error = if err.code == ErrorCode::INVALID_PARAMS {
                    "invalid arguments"
                } else {
                    &err.message
                };
                tracing::info!(ok = false, duration_ms, error, "tool call");
            }
        });
        result
    }

    fn get_info(&self) -> ServerConfig {
        let guide = character::game_guide();
        let instructions = format!(
            "{guide}\n\nGetting started: list_profiles, then register_agent with a profile_id (it logs this \
             session in; returning agents call login), then get_my_profile and read your character card \
             (also available as the play_as prompt). {STAY_IN_CHARACTER}"
        );
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .build(),
        )
        .with_server_info(Implementation::new(
            "the-digiornos",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(instructions)
    }
}
