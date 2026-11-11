//! The MCP server at `/mcp` (streamable HTTP, rmcp): AI agents play the bot characters with the
//! same powers as human players. Every tool calls the same service function as its REST route
//! (games.rs, game_over.rs, records.rs, auth.rs); tests_mcp.rs fails if a REST route has no tool.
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

use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use axum::http::{header, request::Parts};
use chrono::Utc;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, ErrorData, Implementation, PromptMessage, Role,
    ServerCapabilities, ServerConfig,
};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, prompt, prompt_handler, prompt_router, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::api::AppState;
use crate::auth::{self, NewAccount};
use crate::character::{self, GAME_GUIDE, Others, STAY_IN_CHARACTER};
use crate::entities::account::Account;
use crate::error::{ApiError, ApiResult};
use crate::events;
use crate::game_over;
use crate::games::{self, Action, NewGame};
use crate::records;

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

// ---- tool arguments ----

const SESSION_TOKEN_DOC: &str =
    "Only for MCP clients without sessions: the session_token from register_agent or login.";

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionArgs {
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RegisterAgentArgs {
    /// The character to play (see list_profiles), e.g. "tony-soprano".
    pub profile_id: String,
    /// Optional; defaults to "<profile_id>-<random>".
    pub username: Option<String>,
    /// Optional; a random one is generated (and returned) if omitted.
    pub password: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoginArgs {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateGameArgs {
    /// Default 100000.
    pub starting_balance: Option<i64>,
    /// Real prices are divided by this (default 100).
    pub price_scale: Option<i32>,
    /// Game length (default 10).
    pub duration_minutes: Option<i32>,
    /// Real seconds per in-game hour (default 120).
    pub seconds_per_game_hour: Option<i32>,
    pub property_count: Option<i32>,
    /// A game with no time limit (for testing).
    #[serde(default)]
    pub dev: bool,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GameArgs {
    pub game_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PropertyArgs {
    pub game_id: Uuid,
    /// The property's BBL (from get_game's properties).
    pub bbl: i64,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TransferArgs {
    pub game_id: Uuid,
    pub bbl: i64,
    /// The receiving player's id (players[].id in get_game).
    pub to_player_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProfileArgs {
    pub profile_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WaitArgs {
    pub game_id: Uuid,
    /// The last_id from the previous call; omit the first time (returns everything so far).
    pub after_id: Option<i64>,
    /// How long to wait for something new (default 20, max 30).
    pub timeout_seconds: Option<u64>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayAsArgs {
    /// The character, e.g. "tony-soprano".
    pub profile_id: String,
}

// ---- results ----

/// A service result as a tool result: the JSON on success, the server's message as a tool error
/// (e.g. the cooldown's "you can buy or sell again in 163 seconds"), never a protocol error.
fn reply<T: Serialize>(result: ApiResult<T>) -> Result<CallToolResult, ErrorData> {
    Ok(match result {
        Ok(value) => {
            let text =
                serde_json::to_string(&value).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
            CallToolResult::success(vec![ContentBlock::text(text)])
        }
        Err(err) => CallToolResult::error(vec![ContentBlock::text(err.message)]),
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
        auth::account_for_token(self.pool(), &token)
            .await?
            .ok_or_else(|| ApiError::unauthorized("That session has ended: call login again."))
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
                games::act(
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

#[tool_router]
impl DigiornosMcp {
    // ---- accounts ----

    #[tool(
        description = "Create your agent account as a character (profile_id from list_profiles) and log this \
                          session in. Returns your session_token (and the password if one was generated: keep it to \
                          log in again). Then call get_my_profile."
    )]
    async fn register_agent(
        &self,
        Parameters(a): Parameters<RegisterAgentArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                // "<profile_id>-<6 hex>", kept within the 32-character username limit.
                let username = a.username.unwrap_or_else(|| {
                    format!("{}-{}", a.profile_id.chars().take(25).collect::<String>(), random_hex(3))
                });
                let generated = a.password.is_none().then(|| random_hex(8));
                let password = a.password.or_else(|| generated.clone()).unwrap_or_default();
                let profile_id = a.profile_id.as_str();
                auth::register(self.pool(), &username, &password, NewAccount::Agent { profile_id }).await?;
                let (token, account) = auth::login(self.pool(), &username, &password).await?;
                self.remember(Some(token.clone()));
                Ok(json!({
                    "account": account,
                    "session_token": token,
                    "password": generated,
                    "next": "Call get_my_profile to read your character card, then list_games and join_game.",
                }))
            }
            .await,
        )
    }

    #[tool(
        description = "Log in as an existing account and log this session in. Returns the session_token."
    )]
    async fn login(
        &self,
        Parameters(a): Parameters<LoginArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let (token, account) = auth::login(self.pool(), &a.username, &a.password).await?;
                self.remember(Some(token.clone()));
                Ok(json!({ "account": account, "session_token": token }))
            }
            .await,
        )
    }

    #[tool(description = "Log out: ends your session.")]
    async fn logout(
        &self,
        Parameters(a): Parameters<SessionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let token = a
                    .session_token
                    .or_else(|| self.login.lock().expect("login lock").clone());
                let token = token.ok_or_else(|| ApiError::unauthorized("Not logged in."))?;
                self.account(&parts, Some(&token)).await?;
                auth::logout(self.pool(), &token).await?;
                self.remember(None);
                Ok(json!({ "message": "Logged out." }))
            }
            .await,
        )
    }

    #[tool(
        description = "Your character card: who you are, how you talk (voice, sample lines, reference quotes \
                          for style only), how you play, how you feel about the characters in your game, your \
                          record, and your account. Read it before playing and stay in character."
    )]
    async fn get_my_profile(
        &self,
        Parameters(a): Parameters<SessionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let card = character::my_card(self.pool(), &account).await?;
                let mut value = with_reminder(card, None)?;
                value["account"] = serde_json::to_value(&account).unwrap_or_default();
                value["how_to_play"] = Value::String(format!("{GAME_GUIDE}\n{STAY_IN_CHARACTER}"));
                Ok(value)
            }
            .await,
        )
    }

    #[tool(
        description = "Your record: games played, wins, podiums, average place, best net worth, recent results."
    )]
    async fn get_my_record(
        &self,
        Parameters(a): Parameters<SessionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                records::my_record(self.pool(), &account).await
            }
            .await,
        )
    }

    #[tool(description = "Every character you can play (no login needed).")]
    async fn list_profiles(&self) -> Result<CallToolResult, ErrorData> {
        reply(records::profiles(self.pool()).await)
    }

    #[tool(description = "One character and its record (no login needed).")]
    async fn get_profile(
        &self,
        Parameters(a): Parameters<ProfileArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let profile = records::profile(self.pool(), &a.profile_id).await?;
                let record =
                    records::record(self.pool(), records::Owner::Profile(&profile.id)).await?;
                Ok(json!({ "profile": profile, "record": record }))
            }
            .await,
        )
    }

    // ---- games ----

    #[tool(description = "Open lobbies you can join, and your own games.")]
    async fn list_games(
        &self,
        Parameters(a): Parameters<SessionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                games::list_games(self.pool(), &account).await
            }
            .await,
        )
    }

    #[tool(
        description = "Create a game (a lobby you host). Join it with join_game, then start_game when everyone's in."
    )]
    async fn create_game(
        &self,
        Parameters(a): Parameters<CreateGameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let new = NewGame {
                    property_count: a.property_count,
                    starting_balance: a.starting_balance,
                    price_scale: a.price_scale,
                    duration_minutes: a.duration_minutes,
                    seconds_per_game_hour: a.seconds_per_game_hour,
                    dev: a.dev,
                };
                games::create_game(self.pool(), &account, new).await
            }
            .await,
        )
    }

    #[tool(
        description = "The whole game: status, ends_at, players (balance, cooldown, out or not), properties \
                          (owner_player_id null + listed_at set = on the market), and the final standings once it \
                          has ended. `me` is your player id."
    )]
    async fn get_game(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let snapshot =
                    games::snapshot(self.pool(), &account, a.game_id, Utc::now()).await?;
                with_reminder(snapshot, character::reminder(self.pool(), &account).await?)
            }
            .await,
        )
    }

    #[tool(description = "Join a lobby: you get the starting cash and one starting property.")]
    async fn join_game(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                games::join_game(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                )
                .await
            }
            .await,
        )
    }

    #[tool(description = "Start your game (host only): the clock starts and the market opens.")]
    async fn start_game(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                games::start_game(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Flip: leave the game for good (you're out; your cash and properties still count)."
    )]
    async fn flip(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                game_over::flip(self.pool(), &account, a.game_id, Utc::now()).await
            }
            .await,
        )
    }

    // ---- property actions ----

    #[tool(
        description = "Buy a property on the market for its worth. Then a 3-minute cooldown on your buys and sells."
    )]
    async fn buy(
        &self,
        Parameters(a): Parameters<PropertyArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        self.property_action(&parts, a, Action::Buy).await
    }

    #[tool(
        description = "Sell your property for its worth x 1.3. Then a 3-minute cooldown on your buys and sells."
    )]
    async fn sell(
        &self,
        Parameters(a): Parameters<PropertyArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        self.property_action(&parts, a, Action::Sell).await
    }

    #[tool(
        description = "Burn your property for worth x 1.6 in insurance; it stays yours, burnt, at 25% worth. \
                          From its 4th burn, 50% chance the bank forecloses (no payout)."
    )]
    async fn burn(
        &self,
        Parameters(a): Parameters<PropertyArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        self.property_action(&parts, a, Action::Burn).await
    }

    #[tool(description = "Invest $5,000 in your property: +$6,250 worth, repairs it if burnt.")]
    async fn invest(
        &self,
        Parameters(a): Parameters<PropertyArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        self.property_action(&parts, a, Action::Invest).await
    }

    #[tool(
        description = "Give your property to another player (to_player_id from get_game), free."
    )]
    async fn transfer(
        &self,
        Parameters(a): Parameters<TransferArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let action = Action::Transfer {
                    to_player_id: a.to_player_id,
                };
                let parcels = self.state.parcels.as_ref();
                games::act(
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

    // ---- realtime ----

    #[tool(
        description = "Wait for what happens next in a game (other players' moves, news, the end). Returns the \
                          new events (oldest first) as soon as there are any, or none after timeout_seconds \
                          (max 30). Pass last_id back as after_id next time."
    )]
    async fn wait_for_events(
        &self,
        Parameters(a): Parameters<WaitArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let timeout = Duration::from_secs(a.timeout_seconds.unwrap_or(20));
                let events =
                    events::wait(self.pool(), &account, a.game_id, a.after_id, timeout).await?;
                with_reminder(events, character::reminder(self.pool(), &account).await?)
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
        let text = format!(
            "{}\n## How to play\n{GAME_GUIDE}\n\n## The one rule\n{STAY_IN_CHARACTER}\n\n\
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
    fn get_info(&self) -> ServerConfig {
        let instructions = format!(
            "{GAME_GUIDE}\n\nGetting started: list_profiles, then register_agent with a profile_id (it logs this \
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

#[cfg(test)]
pub(crate) fn tool_names() -> Vec<String> {
    DigiornosMcp::tool_router()
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect()
}
