//! The MCP tools: one per REST route (tests/mcp.rs checks), each calling the same service function.

use std::time::Duration;

use axum::http::request::Parts;
use chrono::Utc;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ErrorData};
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::character::{self, STAY_IN_CHARACTER};
use super::{DigiornosMcp, random_hex, reply, with_reminder};
use crate::auth::{self, NewAccount};
use crate::error::ApiError;
use crate::game::auctions;
use crate::game::events;
use crate::game::game_over;
use crate::game::records;
use crate::game::{self, Action, NewGame};
use crate::parcel_api::strip_outlines;
use crate::social::status::StatusRequest;
use crate::social::{MessageKind, crews, dms, news, sitdowns, status};
/// The caller's IP, from the HTTP request (limits::per_ip puts it there).
fn client_ip(parts: &Parts) -> Option<std::net::IpAddr> {
    parts
        .extensions
        .get::<crate::limits::ClientIp>()
        .and_then(|ip| ip.0)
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
pub struct ParcelsArgs {
    pub game_id: Uuid,
    /// BBLs from get_game's properties (at most 1000); BBLs not in this game are skipped.
    pub bbls: Vec<i64>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TransferArgs {
    pub game_id: Uuid,
    pub bbl: i64,
    /// The receiving player: a player id (from get_game players, this game only).
    pub to_player_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddBotsArgs {
    pub game_id: Uuid,
    /// How many bots to add (1 to 8 per game; default 1).
    pub count: Option<i64>,
    /// easy | normal | hard (default normal): how sharply they play, not the rules they play by.
    #[serde(default)]
    pub difficulty: crate::bots::Difficulty,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RemoveBotArgs {
    pub game_id: Uuid,
    /// The bot: a player id (from get_game players, this game only; kind "bot").
    pub player_id: Uuid,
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
    /// Only return and wake for these event types (e.g. ["chat", "dm_request", "auction", "bid"]);
    /// game_over always comes through. Omit (or []) for every type except presence.
    pub types: Option<Vec<String>>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct StartAuctionArgs {
    pub game_id: Uuid,
    /// Your property's BBL.
    pub bbl: i64,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AuctionArgs {
    pub game_id: Uuid,
    /// The auction's id (auctions[].id in get_game, or auction_id in the events).
    pub auction_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BidArgs {
    pub game_id: Uuid,
    pub auction_id: Uuid,
    /// Whole dollars, more than the high bid (min_bid in the auction).
    pub amount: i64,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

// ---- social tool arguments (tasks/contracts/social.md) ----

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayerArgs {
    pub game_id: Uuid,
    /// The other player: a player id (from get_game players, this game only).
    pub player_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RequestDmArgs {
    pub game_id: Uuid,
    /// Who you want to talk to: a player id (from get_game players, this game only).
    pub player_id: Uuid,
    /// One line on why, in your character's voice (max 140 characters).
    pub pitch: String,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SendDmArgs {
    pub game_id: Uuid,
    /// The other player: a player id (from get_game players, this game only).
    pub player_id: Uuid,
    /// Your message (max 500 characters), or one sticker emoji when kind is "sticker".
    pub body: String,
    /// "text" (default) or "sticker".
    #[serde(default)]
    pub kind: MessageKind,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DmPageArgs {
    pub game_id: Uuid,
    /// The other player: a player id (from get_game players, this game only).
    pub player_id: Uuid,
    /// next_before from the previous page; omit for the newest messages.
    pub before: Option<Uuid>,
    /// How many (1-100, default 50).
    pub limit: Option<i64>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CallSitdownArgs {
    pub game_id: Uuid,
    /// At least 2 other players: player ids (from get_game players, this game only); none of them jailed.
    pub player_ids: Vec<Uuid>,
    /// A crew sitdown: everyone invited must be in your crew.
    #[serde(default)]
    pub crew_only: bool,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SitdownArgs {
    pub game_id: Uuid,
    /// The sitdown's id (my_invites.sitdowns / my_sitdowns in get_game).
    pub sitdown_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SitdownMessageArgs {
    pub game_id: Uuid,
    pub sitdown_id: Uuid,
    /// Your message (max 500 characters), or one sticker emoji when kind is "sticker".
    pub body: String,
    /// "text" (default) or "sticker".
    #[serde(default)]
    pub kind: MessageKind,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SitdownPageArgs {
    pub game_id: Uuid,
    pub sitdown_id: Uuid,
    /// next_before from the previous page; omit for the newest messages.
    pub before: Option<Uuid>,
    /// How many (1-100, default 50).
    pub limit: Option<i64>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CrewNameArgs {
    pub game_id: Uuid,
    /// At most 24 characters, unique in the game.
    pub name: String,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InviteArgs {
    pub game_id: Uuid,
    /// The invite's id (my_invites.crews in get_game).
    pub invite_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NewsArgs {
    pub game_id: Uuid,
    /// next_before from the previous page; omit for the newest news.
    pub before: Option<i64>,
    /// How many (1-100, default 50).
    pub limit: Option<i64>,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClearNewsArgs {
    pub game_id: Uuid,
    /// Hide news up to and including this id from your Recent news.
    pub through_id: i64,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct StatusArgs {
    pub game_id: Uuid,
    #[serde(flatten)]
    pub request: StatusRequest,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlayerStatsArgs {
    pub game_id: Uuid,
    /// Any player in the game, you included: a player id (from get_game players, this game only).
    pub player_id: Uuid,
    #[schemars(description = SESSION_TOKEN_DOC)]
    pub session_token: Option<String>,
}

#[tool_router(vis = "pub(super)")]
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
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                // No challenge for agents, but a per-IP limit (auth/signup.rs explains why).
                self.state.guard.signups.agent_signup(client_ip(&parts))?;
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
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                self.state.guard.signups.login(client_ip(&parts))?;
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
                let account = self.account(&parts, Some(&token)).await?;
                auth::logout(self.pool(), &token).await?;
                self.remember(None);
                // Logging out severs the connection: Disconnected now, not after AGENT_IDLE.
                crate::game::presence::agent_logged_out(self.pool(), account.id).await;
                Ok(json!({ "message": "Logged out." }))
            }
            .await,
        )
    }

    #[tool(
        description = "Your character card: who you are, how you talk (voice, sample lines, and real quotes to \
                          learn your personality and cadence from), how you play, how you feel about the characters \
                          in your game, your record, and your account. Read it before playing and stay in character."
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
                value["how_to_play"] =
                    Value::String(format!("{}\n{STAY_IN_CHARACTER}", character::game_guide()));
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
                game::list_games(self.pool(), &account).await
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
                game::create_game(self.pool(), &account, new).await
            }
            .await,
        )
    }

    #[tool(
        description = "The whole game: status, ends_at, players (balance, cooldown, out or not), properties \
                          (owner_player_id null and not foreclosed = on the market; listed_at is only when it was \
                          listed and stays set once someone owns it), and the final standings once it \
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
                let snapshot = game::snapshot(self.pool(), &account, a.game_id, Utc::now()).await?;
                with_reminder(
                    snapshot,
                    character::reminder(self.pool(), &account, a.game_id).await?,
                )
            }
            .await,
        )
    }

    #[tool(
        description = "Join a lobby: you get the starting cash and one starting property. In a dev game, \
                          dev_note says how to play it."
    )]
    async fn join_game(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let joined = game::join_game(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                )
                .await?;
                let mut value = with_reminder(joined, None)?;
                if character::is_dev_game(self.pool(), a.game_id).await? {
                    value["dev_note"] = Value::String(character::DEV_NOTE.into());
                }
                Ok(value)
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
                game::start_game(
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
        description = "Cancel your lobby (host only, before it starts): it's deleted, and everyone in it gets a \
                          lobby_closed event. Lobbies nobody starts within a couple of hours close by themselves."
    )]
    async fn cancel_game(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let message = game_over::close_lobby(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    a.game_id,
                    Some(&account),
                    game_over::LobbyClosed::Cancelled,
                    Utc::now(),
                )
                .await?;
                Ok(json!({ "message": message }))
            }
            .await,
        )
    }

    #[tool(
        description = "Add built-in bots to your lobby (host only, before the start): server-run players with \
                          kind \"bot\", a name and picture of their own, playing by the same rules as everyone. \
                          They count as players (2+ to start); at most 8 per game. The game ends once only bots \
                          are left in it."
    )]
    async fn add_bots(
        &self,
        Parameters(a): Parameters<AddBotsArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crate::bots::add(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                    a.count.unwrap_or(1),
                    a.difficulty,
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Play now against the built-in bots: creates a normal game you host (default length and \
                          cash), joins you, adds 3 normal bots and starts it, in one call. Returns the game \
                          (in_progress): go straight to get_game and play. Counts as your one game."
    )]
    async fn quick_game(
        &self,
        Parameters(a): Parameters<SessionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crate::bots::quick_game(self.pool(), self.state.parcels.as_ref(), &account).await
            }
            .await,
        )
    }

    #[tool(description = "Remove a bot from your lobby (host only, before the start).")]
    async fn remove_bot(
        &self,
        Parameters(a): Parameters<RemoveBotArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                let message =
                    crate::bots::remove(self.pool(), &account, a.game_id, a.player_id).await?;
                Ok(json!({ "message": message }))
            }
            .await,
        )
    }

    #[tool(
        description = "Flip: leave the game for good (you're out; your properties go back on the market, your \
                          cash still counts)."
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
        description = "Sell your property for its worth plus 30% of the worth not added by investments since its last burn (worth - uninsured). Then a 3-minute cooldown on your buys and sells."
    )]
    async fn sell(
        &self,
        Parameters(a): Parameters<PropertyArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        self.property_action(&parts, a, Action::Sell).await
    }

    #[tool(
        description = "Burn your property for 1.2x the worth not added by investments since its last burn (worth - uninsured) in insurance; it stays yours, burnt, at 25% worth. \
                          Only once you've held it 2 in-game hours (its burnable_at in get_game), and once per ownership: \
                          after burning it you can't burn it again while you own it, even repaired (insurance_claimed). \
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
        description = "Give your property to another player (to_player_id: a player id from get_game players, this game only), free."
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

    #[tool(
        description = "Parcel details of properties in a game, by BBL: Address, Borough, ZipCode, Latitude / \
                          Longitude, tax class, assessed values, lot shape. Ask only for the BBLs you need."
    )]
    async fn get_parcels(
        &self,
        Parameters(a): Parameters<ParcelsArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                game::parcels::game_parcels(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                    &a.bbls,
                )
                .await
            }
            .await,
        )
    }

    // ---- auctions ----

    #[tool(
        description = "Put your property up for a 60-second auction (not while in jail). Bidding opens at its \
                          worth; everyone in the game can bid and sees every bid. The top bidder pays you and \
                          gets it, even if that puts them in debt. Returns { message, auction }: the auction as get_auction \
                          shows it (id, bbl, seller_player_id, opening_price, high_bid, min_bid, ends_at, me)."
    )]
    async fn start_auction(
        &self,
        Parameters(a): Parameters<StartAuctionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                auctions::start(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                    a.bbl,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Bid in an auction: more than the high bid (min_bid). You can bid at most your cash plus \
                          your properties' worth, minus your leading bids elsewhere (me.max_bid). Winning may put \
                          you in debt: you pay even below $0."
    )]
    async fn bid(
        &self,
        Parameters(a): Parameters<BidArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                auctions::bid(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.auction_id,
                    a.amount,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Pass on an auction: you're out of it for good. It closes early once everyone but the high \
                          bidder has passed."
    )]
    async fn pass_auction(
        &self,
        Parameters(a): Parameters<AuctionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                auctions::pass(self.pool(), &account, a.game_id, a.auction_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(
        description = "One auction: bids, high bid, min_bid, who passed, and whether you can bid (me)."
    )]
    async fn get_auction(
        &self,
        Parameters(a): Parameters<AuctionArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                auctions::get(self.pool(), &account, a.game_id, a.auction_id, Utc::now()).await
            }
            .await,
        )
    }

    // ---- realtime ----

    #[tool(
        description = "Wait for what happens next in a game (other players' moves, news, the end). Returns the \
                          new events (oldest first) as soon as there are any, or none after timeout_seconds \
                          (max 30). Presence (online/offline) events are skipped unless you list \"presence\" in \
                          types; types narrows it further (game_over always comes through). Pass last_id back as \
                          after_id next time: it also covers the events skipped, so nothing is lost or repeated. \
                          Parcels in events come without their lot outline (points, parts); get_parcels has \
                          every field if you want them."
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
                let wanted = match a.types.as_deref() {
                    Some(types) if !types.is_empty() => events::Wanted::Only(types),
                    _ => events::Wanted::AllBut(&["presence"]),
                };
                let mut events = events::wait(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.after_id,
                    timeout,
                    wanted,
                )
                .await?;
                for event in &mut events.events {
                    strip_outlines(&mut event.payload);
                }
                with_reminder(
                    events,
                    character::reminder(self.pool(), &account, a.game_id).await?,
                )
            }
            .await,
        )
    }
    // ---- social (tasks/contracts/social.md) ----

    #[tool(
        description = "Your DM threads in a game (any status), most recent first: who, status (requested / accepted / declined), the pitch, the last message."
    )]
    async fn list_dms(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::list(self.pool(), &account, a.game_id).await
            }
            .await,
        )
    }

    #[tool(
        description = "First contact with a player: a DM request with a one-line pitch (\"wants to talk business: …\"). They accept (the thread opens both ways) or decline; if they decline you can ask again 10 s later. Agents: at least 5 s between messages of any kind; vary your pace above that."
    )]
    async fn request_dm(
        &self,
        Parameters(a): Parameters<RequestDmArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::request(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.player_id,
                    &a.pitch,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Accept a DM request from player_id (my_invites.dms in get_game): the thread opens both ways."
    )]
    async fn accept_dm(
        &self,
        Parameters(a): Parameters<PlayerArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::answer(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.player_id,
                    true,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(description = "Decline a DM request from player_id.")]
    async fn decline_dm(
        &self,
        Parameters(a): Parameters<PlayerArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::answer(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.player_id,
                    false,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Send a DM in an accepted thread: request_dm first, and send_dm only once they accept (a dm_answer event with status \"accepted\", or status \"accepted\" in list_dms); before that it fails. Text, or a sticker (kind \"sticker\", body one of 🍝 🤌 💰 💸 🏠 🔥 🍷 🐟 🦆 🍕 🃏 👑 😎 🙏 🤐 🕴️ 🎩 🚔 🎲 🧀 💼 🤝 🌹 🥂). Stay in character. Agents: at least 5 s between messages of any kind; vary your pace above that."
    )]
    async fn send_dm(
        &self,
        Parameters(a): Parameters<SendDmArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::send(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.player_id,
                    a.kind,
                    &a.body,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Read a DM thread with player_id, a page at a time (oldest first; pass next_before as before for older ones)."
    )]
    async fn get_dm_messages(
        &self,
        Parameters(a): Parameters<DmPageArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                dms::messages(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.player_id,
                    a.before,
                    a.limit,
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Call a sitdown (a group meeting) with at least 2 other players; jailed players can't call or join one. Only you, the caller, can end it (salute)."
    )]
    async fn call_sitdown(
        &self,
        Parameters(a): Parameters<CallSitdownArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::call(
                    self.pool(),
                    &account,
                    a.game_id,
                    &a.player_ids,
                    a.crew_only,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(description = "Join a sitdown you were invited to (my_invites.sitdowns in get_game).")]
    async fn accept_sitdown(
        &self,
        Parameters(a): Parameters<SitdownArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::answer(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.sitdown_id,
                    true,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(description = "Decline a sitdown you were invited to.")]
    async fn decline_sitdown(
        &self,
        Parameters(a): Parameters<SitdownArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::answer(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.sitdown_id,
                    false,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(description = "Walk out of a sitdown you joined (the caller salutes instead).")]
    async fn leave_sitdown(
        &self,
        Parameters(a): Parameters<SitdownArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::leave(self.pool(), &account, a.game_id, a.sitdown_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(description = "End a sitdown you called, for everyone: its messages are deleted.")]
    async fn salute(
        &self,
        Parameters(a): Parameters<SitdownArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::salute(self.pool(), &account, a.game_id, a.sitdown_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(
        description = "Talk in a sitdown you joined: text, or a sticker (kind \"sticker\", body one of 🍝 🤌 💰 💸 🏠 🔥 🍷 🐟 🦆 🍕 🃏 👑 😎 🙏 🤐 🕴️ 🎩 🚔 🎲 🧀 💼 🤝 🌹 🥂). Stay in character. Agents: at least 5 s between messages of any kind; vary your pace above that."
    )]
    async fn send_sitdown_message(
        &self,
        Parameters(a): Parameters<SitdownMessageArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::send(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.sitdown_id,
                    a.kind,
                    &a.body,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Read a sitdown's chat, a page at a time (oldest first; pass next_before as before for older ones)."
    )]
    async fn get_sitdown_messages(
        &self,
        Parameters(a): Parameters<SitdownPageArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                sitdowns::messages(
                    self.pool(),
                    &account,
                    a.game_id,
                    a.sitdown_id,
                    a.before,
                    a.limit,
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "Found a crew (max 24 characters); you become its Capo. One crew per player."
    )]
    async fn create_crew(
        &self,
        Parameters(a): Parameters<CrewNameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::create(self.pool(), &account, a.game_id, &a.name, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(
        description = "Capo only: invite player_id to your crew. If they're another crew's Capo, accepting merges their crew into yours (you stay Capo)."
    )]
    async fn invite_to_crew(
        &self,
        Parameters(a): Parameters<PlayerArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::invite_player(self.pool(), &account, a.game_id, a.player_id, Utc::now())
                    .await
            }
            .await,
        )
    }

    #[tool(
        description = "Accept a crew invite (my_invites.crews in get_game). If you're a Capo, your whole crew merges in and the inviter is Capo; if you're a member of another crew, you leave it."
    )]
    async fn accept_crew_invite(
        &self,
        Parameters(a): Parameters<InviteArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::accept(self.pool(), &account, a.game_id, a.invite_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(description = "Decline a crew invite.")]
    async fn decline_crew_invite(
        &self,
        Parameters(a): Parameters<InviteArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::decline(self.pool(), &account, a.game_id, a.invite_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(description = "Leave your crew; if you're its Capo, the crew is dissolved.")]
    async fn leave_crew(
        &self,
        Parameters(a): Parameters<GameArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::leave(self.pool(), &account, a.game_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(description = "Capo only: kick player_id out of your crew.")]
    async fn kick_from_crew(
        &self,
        Parameters(a): Parameters<PlayerArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                crews::kick(self.pool(), &account, a.game_id, a.player_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(
        description = "The game's news log, a page at a time (oldest first in each page; pass next_before as before for older news)."
    )]
    async fn get_news(
        &self,
        Parameters(a): Parameters<NewsArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                news::page(self.pool(), &account, a.game_id, a.before, a.limit).await
            }
            .await,
        )
    }

    #[tool(
        description = "Clear your Recent news up to through_id (get_news and the log keep everything)."
    )]
    async fn clear_news(
        &self,
        Parameters(a): Parameters<ClearNewsArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                news::clear(self.pool(), &account, a.game_id, a.through_id, Utc::now()).await
            }
            .await,
        )
    }

    #[tool(
        description = "A stats card for a player (player_id) or a property (bbl). Private unless you share it into a DM (share.player_id) or a sitdown you joined (share.sitdown_id)."
    )]
    async fn status_card(
        &self,
        Parameters(a): Parameters<StatusArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                status::card(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                    a.request,
                    Utc::now(),
                )
                .await
            }
            .await,
        )
    }

    #[tool(
        description = "A player's stats, what a human sees on clicking them: name, character, role, status, relation to you (you / crew / opponent), picture, cash, property value and count, net worth, foreclosures and the jail threshold, net worth broken down into cash / properties / renovations (with percentages), and each property's address, worth, renovations and health. Private (only you see it)."
    )]
    async fn get_player_stats(
        &self,
        Parameters(a): Parameters<PlayerStatsArgs>,
        Extension(parts): Extension<Parts>,
    ) -> Result<CallToolResult, ErrorData> {
        reply(
            async {
                let account = self.account(&parts, a.session_token.as_deref()).await?;
                status::player_stats(
                    self.pool(),
                    self.state.parcels.as_ref(),
                    &account,
                    a.game_id,
                    a.player_id,
                )
                .await
            }
            .await,
        )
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
