//! The MCP server, driven over JSON-RPC through the router like a real streamable-HTTP client
//! (initialize → Mcp-Session-Id → tools/call), plus the REST ↔ MCP parity check.

use std::sync::Arc;
use std::time::Duration;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::auth;
use crate::entities::account::Account;
use crate::game::{self, NewGame};
use crate::mcp::character::DEV_NOTE;
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{human, listings, player_id};
use crate::tests::{test_pool, unique_username};

/// /mcp is off by default (realtime contract §5) and the switch is one row every test shares:
/// MCP tests hold this lock with MCP on; the toggle test holds it while it flips the switch.
pub(super) async fn mcp_on(pool: &PgPool) -> tokio::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
        std::sync::LazyLock::new(Default::default);
    let guard = LOCK.lock().await;
    crate::api::settings::set_mcp_enabled(pool, true)
        .await
        .unwrap();
    guard
}

/// One MCP client session over the router.
pub(super) struct Client {
    app: Router,
    session: Option<String>,
    bearer: Option<String>,
    /// Sent as X-Real-IP (the client IP, for the rate limit tests).
    pub(super) real_ip: Option<String>,
    next_id: i64,
}

impl Client {
    pub(super) async fn connect(app: &Router, bearer: Option<&str>) -> (Self, Value) {
        let mut client = Client {
            app: app.clone(),
            session: None,
            bearer: bearer.map(str::to_owned),
            real_ip: None,
            next_id: 0,
        };
        let init = client
            .request(
                "initialize",
                json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } }),
            )
            .await;
        client
            .send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await;
        (client, init)
    }

    /// POSTs one JSON-RPC message; returns the JSON messages in the reply (JSON or SSE `data:` lines).
    async fn send(&mut self, message: Value) -> Vec<Value> {
        let mut req = Request::post("/mcp")
            .header(header::HOST, "localhost") // every real HTTP client sends one; rmcp requires it
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        if let Some(session) = &self.session {
            req = req.header("mcp-session-id", session);
        }
        if let Some(token) = &self.bearer {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(ip) = &self.real_ip {
            req = req.header("x-real-ip", ip);
        }
        let res = self
            .app
            .clone()
            .oneshot(req.body(Body::from(message.to_string())).unwrap())
            .await
            .unwrap();
        if !res.status().is_success() {
            let status = res.status();
            let body = res.into_body().collect().await.unwrap().to_bytes();
            panic!("{status} for {message}: {}", String::from_utf8_lossy(&body));
        }
        if let Some(session) = res.headers().get("mcp-session-id") {
            self.session = Some(session.to_str().unwrap().to_owned());
        }
        let body = tokio::time::timeout(Duration::from_secs(40), res.into_body().collect())
            .await
            .expect("the reply stream should end")
            .unwrap()
            .to_bytes();
        let text = String::from_utf8_lossy(&body);
        if let Ok(json) = serde_json::from_str::<Value>(&text) {
            return vec![json];
        }
        text.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str(data.trim()).ok())
            .collect()
    }

    /// A request; returns its `result` (panics on a JSON-RPC error).
    pub(super) async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let replies = self
            .send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        let reply = replies
            .into_iter()
            .find(|m| m["id"] == id)
            .expect("a reply to the request");
        assert!(reply.get("error").is_none(), "{method}: {reply}");
        reply["result"].clone()
    }

    /// tools/call → Ok(the JSON it returned) or Err(the tool error's message).
    pub(super) async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = self
            .request(
                "tools/call",
                json!({ "name": tool, "arguments": arguments }),
            )
            .await;
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        }
    }
}

pub(super) fn app(pool: &PgPool) -> Router {
    api::router(AppState {
        pool: pool.clone(),
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    })
}

/// A dev game (no time limit, for UI testing): the agent learns at the join that it follows its
/// operator's tasks and otherwise plays the loop by itself, always in character; get_game /
/// wait_for_events remind it of its character and of that.
#[tokio::test]
async fn a_dev_game_has_agents_play_in_character_unless_given_a_task() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let fake = FakeParcels::new();
    let (mut agent, _) = Client::connect(&app, None).await;
    agent
        .call("register_agent", json!({ "profile_id": "paulie-walnuts" }))
        .await
        .unwrap();

    let host = human(&pool).await;
    let new = NewGame {
        dev: true,
        ..NewGame::default()
    };
    let game = game::create_game(&pool, &host, new).await.unwrap();
    assert_eq!(game.duration_minutes, None);
    game::join_game(&pool, &fake, &host, game.id).await.unwrap();
    let joined = agent
        .call("join_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    assert_eq!(joined["dev_note"], DEV_NOTE);
    // Without a task it plays on its own instead of waiting for orders, and it stays in character.
    assert!(DEV_NOTE.contains("play on your own") && DEV_NOTE.contains("wait_for_events"));
    assert!(DEV_NOTE.contains("stay in character"));
    // Still plays as a character: a name and a face for the UI.
    assert_eq!(joined["player"]["character"], "paulie-walnuts");
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();

    let snapshot = agent
        .call("get_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    let reminder = snapshot["reminder"].as_str().unwrap();
    assert!(reminder.starts_with("You are Paulie"), "{reminder}");
    assert!(reminder.ends_with(DEV_NOTE), "{reminder}");
    assert_eq!(snapshot["game"]["ends_at"], Value::Null);
    let feed = agent
        .call(
            "wait_for_events",
            json!({ "game_id": game.id, "timeout_seconds": 1 }),
        )
        .await
        .unwrap();
    assert_eq!(feed["reminder"], snapshot["reminder"]);
}

/// The whole loop an agent runs: register → join → (host starts) → buy, cooldown → events → flip.
#[tokio::test]
async fn an_agent_plays_a_game_through_mcp() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let fake = FakeParcels::new();

    let (mut agent, init) = Client::connect(&app, None).await;
    assert!(
        init["instructions"]
            .as_str()
            .unwrap()
            .contains("register_agent"),
        "{init}"
    );
    let tools = agent.request("tools/list", json!({})).await;
    assert!(tools["tools"].as_array().unwrap().len() >= 19);

    // Not logged in yet: a tool error, not a protocol error.
    let err = agent.call("list_games", json!({})).await.unwrap_err();
    assert!(err.starts_with("Not logged in"), "{err}");

    let registered = agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap();
    assert_eq!(registered["account"]["kind"], "agent");
    assert_eq!(registered["account"]["profile_id"], "tony-soprano");
    let token = registered["session_token"].as_str().unwrap().to_owned();
    assert!(registered["password"].is_string(), "generated and returned");
    let err = agent
        .call("register_agent", json!({ "profile_id": "nobody" }))
        .await
        .unwrap_err();
    assert_eq!(err, "unknown profile: nobody");

    // A human hosts; the agent joins over MCP and plays as Tony.
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    game::join_game(&pool, &fake, &host, game.id).await.unwrap();
    let joined = agent
        .call("join_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    assert_eq!(joined["player"]["name"], "Anthony Soprano");
    assert!(joined.get("dev_note").is_none(), "only dev games: {joined}");
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();

    let snapshot = agent
        .call("get_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    assert!(
        snapshot["reminder"]
            .as_str()
            .unwrap()
            .starts_with("You are Anthony Soprano: "),
        "{}",
        snapshot["reminder"]
    );
    assert_eq!(snapshot["game"]["status"], "in_progress");
    let market = listings(&pool, game.id).await;
    // The host sees Tony (Anthony Soprano) as an online agent (he's been making MCP calls).
    let seen = game::snapshot(&pool, &host, game.id, chrono::Utc::now())
        .await
        .unwrap();
    let tony = seen
        .players
        .iter()
        .find(|p| p.name == "Anthony Soprano")
        .unwrap();
    assert_eq!((tony.kind.as_str(), tony.online), ("agent", true));

    let bought = agent
        .call("buy", json!({ "game_id": game.id, "bbl": market[0] }))
        .await
        .unwrap();
    assert!(
        bought["message"].as_str().unwrap().starts_with("Bought "),
        "{bought}"
    );
    let cooldown = agent
        .call("buy", json!({ "game_id": game.id, "bbl": market[1] }))
        .await
        .unwrap_err();
    assert!(
        cooldown.starts_with("Trade cooldown: you can buy or sell again in "),
        "{cooldown}"
    );

    // The buy is in the feed (with the reminder); nothing newer after it.
    let feed = agent
        .call(
            "wait_for_events",
            json!({ "game_id": game.id, "timeout_seconds": 1 }),
        )
        .await
        .unwrap();
    assert!(
        feed["reminder"]
            .as_str()
            .unwrap()
            .starts_with("You are Anthony Soprano")
    );
    let events = feed["events"].as_array().unwrap();
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "property" && e["payload"]["bbl"] == market[0]),
        "{feed}"
    );
    assert!(events.iter().any(|e| {
        e["type"] == "news"
            && e["payload"]["text"]
                .as_str()
                .unwrap()
                .contains("Anthony Soprano bought")
    }));
    let last_id = feed["last_id"].as_i64().unwrap();
    assert_eq!(last_id, events.last().unwrap()["id"].as_i64().unwrap());
    let started = std::time::Instant::now();
    let quiet = agent
        .call(
            "wait_for_events",
            json!({ "game_id": game.id, "after_id": last_id, "timeout_seconds": 1 }),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            quiet["events"].as_array().unwrap().len(),
            quiet["last_id"].as_i64()
        ),
        (0, Some(last_id))
    );
    assert!(started.elapsed() >= Duration::from_millis(900), "it waited");

    // Another session with no login, passing the token (stateless clients): same account.
    let (mut stateless, _) = Client::connect(&app, None).await;
    let record = stateless
        .call("get_my_record", json!({ "session_token": token }))
        .await
        .unwrap();
    assert!(record["games_played"].is_number());

    // Flip: Tony is out and the host is the last one standing.
    let flipped = agent
        .call("flip", json!({ "game_id": game.id }))
        .await
        .unwrap();
    assert_eq!(flipped["player"]["out_reason"], "flipped");
    assert_eq!(
        (
            flipped["game"]["status"].as_str(),
            flipped["game"]["ended_by"].as_str()
        ),
        (Some("ended"), Some("last_standing"))
    );
    let err = agent
        .call("buy", json!({ "game_id": game.id, "bbl": market[1] }))
        .await
        .unwrap_err();
    assert_eq!(err, "The game is over.");

    let logout = agent.call("logout", json!({})).await.unwrap();
    assert_eq!(logout["message"], "Logged out.");
    assert!(
        agent
            .call("list_games", json!({}))
            .await
            .unwrap_err()
            .starts_with("Not logged in")
    );
    assert!(
        stateless
            .call("get_my_record", json!({ "session_token": token }))
            .await
            .unwrap_err()
            .contains("ended")
    );
}

/// A client configured with `Authorization: Bearer` acts as that account without logging in.
#[tokio::test]
async fn a_bearer_header_logs_the_client_in() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let host = human(&pool).await;
    let (token, _) = auth::login(&pool, &host.username, "pw").await.unwrap();
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();

    let (mut client, _) = Client::connect(&app, Some(&token)).await;
    let list = client.call("list_games", json!({})).await.unwrap();
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|g| g["id"] == game.id.to_string())
    );
    // Humans have no character card.
    let err = client.call("get_my_profile", json!({})).await.unwrap_err();
    assert!(err.starts_with("Only agents have a character"), "{err}");
}

/// The card: persona/voice/playstyle, lines, quotes (with how to use them), the record, and relationships
/// only toward the characters in the same game. The `play_as` prompt renders the same card.
#[tokio::test]
async fn the_card_lists_relationships_for_characters_in_the_game_only() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let fake = FakeParcels::new();
    // Feelings toward one character in the game and one who isn't. Rows migration 17 already wrote
    // are kept; the ones added here are deleted at the end so they never collide with it.
    let added: Vec<(String, String)> = sqlx::query_as(
        "INSERT INTO profile_relationship (profile_id, other_profile_id, attitude) VALUES \
         ('junior-soprano', 'silvio-dante', 'Test: trusts him less than he lets on.'), \
         ('junior-soprano', 'phil-leotardo', 'Test: an old rival.') \
         ON CONFLICT DO NOTHING RETURNING profile_id, other_profile_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let (mut junior, _) = Client::connect(&app, None).await;
    junior
        .call("register_agent", json!({ "profile_id": "junior-soprano" }))
        .await
        .unwrap();
    let before = junior.call("get_my_profile", json!({})).await.unwrap();
    assert_eq!(before["relationships"], json!([]), "not in a game yet");

    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    let silvio = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Agent {
            profile_id: "silvio-dante",
        },
    )
    .await
    .unwrap();
    for account in [&host, &silvio] {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    junior
        .call("join_game", json!({ "game_id": game.id }))
        .await
        .unwrap();

    let card = junior.call("get_my_profile", json!({})).await.unwrap();
    assert_eq!(card["display_name"], "Junior Soprano");
    for field in [
        "persona",
        "voice",
        "playstyle",
        "record_summary",
        "how_to_play",
    ] {
        assert!(!card[field].as_str().unwrap().is_empty(), "{field}");
    }
    assert!(card["sample_lines"].is_array());
    let note = card["reference_quotes"]["note"].as_str().unwrap();
    for part in [
        "real lines from your character",
        "Infer your personality",
        "cadence",
        "Don't recite them",
    ] {
        assert!(note.contains(part), "{part}: {note}");
    }
    assert!(
        !card["reference_quotes"]["quotes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(card["record"]["games_played"].is_number());
    assert_eq!(card["account"]["profile_id"], "junior-soprano");
    let others: Vec<&str> = card["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["profile_id"].as_str().unwrap())
        .collect();
    assert_eq!(others, ["silvio-dante"], "only characters in the same game");

    let prompt = junior
        .request(
            "prompts/get",
            json!({ "name": "play_as", "arguments": { "profile_id": "junior-soprano" } }),
        )
        .await;
    let text = prompt["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.starts_with("# You are Junior Soprano"), "{text}");
    for part in [
        "## How you talk",
        "## Your real quotes",
        "Infer your personality from them",
        "I'm in no shape for disharmony.",
        "talk in the cadence of your quotes",
        "Trade cooldown",
        "Stay in character",
        "**Phil Leotardo**",
    ] {
        assert!(text.contains(part), "{part}");
    }
    for (profile_id, other) in added {
        sqlx::query(
            "DELETE FROM profile_relationship WHERE profile_id = $1 AND other_profile_id = $2",
        )
        .bind(profile_id)
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    }
}

/// `play_as` gives each character its real quotes and tells the agent to infer its personality from
/// them and talk in their cadence without reciting them. Tony is Anthony Soprano on the card.
#[tokio::test]
async fn play_as_teaches_the_cadence_of_real_quotes() {
    let pool = test_pool().await;
    let app = app(&pool);
    let (mut client, _) = Client::connect(&app, None).await;
    for (profile_id, name, quote) in [
        (
            "tony-soprano",
            "Anthony Soprano",
            "Those who want respect, give respect.",
        ),
        ("hesh-rabkin", "Hesh Rabkin", "a hit is a hit."),
        (
            "livia-soprano",
            "Livia Soprano",
            "I wish the Lord would take me now.",
        ),
    ] {
        let prompt = client
            .request(
                "prompts/get",
                json!({ "name": "play_as", "arguments": { "profile_id": profile_id } }),
            )
            .await;
        let text = prompt["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.starts_with(&format!("# You are {name}\n")), "{text}");
        for part in [
            "## Your real quotes\nThese are real lines from your character.",
            "Infer your personality from them: what you want, what you fear, how you treat people.",
            "Speak in their cadence",
            "Don't recite them; write new lines about this game in that voice.",
            quote,
            "talk in the cadence of your quotes (never recite them)",
        ] {
            assert!(text.contains(part), "{profile_id}: {part}");
        }
    }
}

/// Every REST route a player can call has an MCP tool. Reads the router's source, so a new route
/// (auctions, sitdowns, DMs, crews…) fails this test until it's added here and as a tool.
#[test]
fn every_player_route_has_an_mcp_tool() {
    // (method, path) → the tool(s) that do the same thing.
    let tools_for = |method: &str, path: &str| -> Option<&'static [&'static str]> {
        Some(match (method, path) {
            ("get", "/") => &[], // health check, not a player action
            // Not player actions (contract: tasks/contracts/realtime.md): the WebSocket is a
            // transport (agents get the same feed from wait_for_events), and /settings/* is admin.
            ("get", "/games/{id}/live") => &["wait_for_events"],
            ("get" | "put", "/settings/mcp") => &[],
            // The admin page edits characters directly: admin routes, not player actions, so no tools.
            ("get" | "post", "/admin/profiles") => &[],
            ("put" | "delete", "/admin/profiles/{id}") => &[],
            ("put", "/admin/profiles/{id}/relationships") => &[],
            ("post", "/admin/profiles/{id}/avatar") => &[],
            // An image file for <img>; agents get the `avatar` path in list_profiles / get_profile.
            ("get", "/profiles/{id}/avatar") => &[],
            // Random parcels for the webapp's local dev games: no game, not a player action.
            ("get", "/dev/properties") => &[],
            ("post", "/auth/register") => &["register_agent"], // agents register as a character
            // the registration challenge is for humans (agents: auth/signup.rs)
            ("get", "/auth/challenge") => &[],
            ("post", "/auth/login") => &["login"],
            // guests are people in the browser ("Play now"); MCP refuses guest sessions, and
            // agents get their account from register_agent
            ("post", "/auth/guest") => &[],
            ("post", "/auth/logout") => &["logout"],
            ("get", "/me") => &["get_my_profile"], // the card includes the account
            ("get", "/me/record") => &["get_my_record"],
            ("get", "/profiles") => &["list_profiles"],
            ("get", "/profiles/{id}") => &["get_profile"],
            ("post", "/games") => &["create_game"],
            ("post", "/games/quick") => &["quick_game"],
            ("get", "/games") => &["list_games"],
            // The no-login lobby list and invite cards (game/lobbies.rs) are for the browser:
            // agents log in first, and list_games already lists the open lobbies with their status.
            ("get", "/games/public" | "/games/{id}/public") => &["list_games"],
            ("get", "/games/{id}") => &["get_game"],
            ("post", "/games/{id}/join") => &["join_game"],
            ("post", "/games/{id}/parcels") => &["get_parcels"],
            ("post", "/games/{id}/start") => &["start_game"],
            ("post", "/games/{id}/cancel") => &["cancel_game"],
            ("post", "/games/{id}/flip") => &["flip"],
            ("post", "/games/{id}/bots") => &["add_bots"],
            ("delete", "/games/{id}/bots/{player_id}") => &["remove_bot"],
            ("post", "/games/{id}/properties/{bbl}/transfer") => &["transfer"],
            ("post", "/games/{id}/properties/{bbl}/{action}") => &["buy", "sell", "burn", "invest"],
            // economy (tasks/contracts/economy.md)
            ("post", "/games/{id}/auctions") => &["start_auction"],
            ("get", "/games/{id}/auctions/{aid}") => &["get_auction"],
            ("post", "/games/{id}/auctions/{aid}/bids") => &["bid"],
            ("post", "/games/{id}/auctions/{aid}/pass") => &["pass_auction"],
            // social (tasks/contracts/social.md)
            ("get", "/games/{id}/dms") => &["list_dms"],
            ("post", "/games/{id}/dms/{player_id}/request") => &["request_dm"],
            ("post", "/games/{id}/dms/{player_id}/accept") => &["accept_dm"],
            ("post", "/games/{id}/dms/{player_id}/decline") => &["decline_dm"],
            ("get", "/games/{id}/dms/{player_id}/messages") => &["get_dm_messages"],
            ("post", "/games/{id}/dms/{player_id}/messages") => &["send_dm"],
            ("post", "/games/{id}/sitdowns") => &["call_sitdown"],
            ("post", "/games/{id}/sitdowns/{sitdown_id}/accept") => &["accept_sitdown"],
            ("post", "/games/{id}/sitdowns/{sitdown_id}/decline") => &["decline_sitdown"],
            ("post", "/games/{id}/sitdowns/{sitdown_id}/leave") => &["leave_sitdown"],
            ("post", "/games/{id}/sitdowns/{sitdown_id}/salute") => &["salute"],
            ("get", "/games/{id}/sitdowns/{sitdown_id}/messages") => &["get_sitdown_messages"],
            ("post", "/games/{id}/sitdowns/{sitdown_id}/messages") => &["send_sitdown_message"],
            ("post", "/games/{id}/crews") => &["create_crew"],
            ("post", "/games/{id}/crews/invites") => &["invite_to_crew"],
            ("post", "/games/{id}/crews/invites/{invite_id}/accept") => &["accept_crew_invite"],
            ("post", "/games/{id}/crews/invites/{invite_id}/decline") => &["decline_crew_invite"],
            ("post", "/games/{id}/crews/leave") => &["leave_crew"],
            ("post", "/games/{id}/crews/kick") => &["kick_from_crew"],
            ("get", "/games/{id}/news") => &["get_news"],
            ("post", "/games/{id}/news/clear") => &["clear_news"],
            ("post", "/games/{id}/status") => &["status_card"],
            _ => return None,
        })
    };
    let source = include_str!("../api/mod.rs");
    let router = &source[source.find("pub fn router").expect("the router fn")..];
    let tools = crate::mcp::tool_names();
    let mut routes = 0;
    for chunk in router.split(".route(").skip(1) {
        let chunk = chunk.split(".fallback(").next().unwrap();
        let path = chunk.split('"').nth(1).expect("a route path");
        for method in ["get", "post", "put", "patch", "delete"] {
            if !chunk.contains(&format!("{method}(")) {
                continue;
            }
            routes += 1;
            let expected = tools_for(method, path).unwrap_or_else(|| {
                panic!(
                    "{} {path} has no MCP tool: add one in src/mcp/ and map it here",
                    method.to_uppercase()
                )
            });
            for tool in expected {
                assert!(
                    tools.iter().any(|t| t == tool),
                    "{} {path}: tool {tool} is missing",
                    method.to_uppercase()
                );
            }
        }
    }
    assert!(
        routes >= 16,
        "parsed {routes} routes: did the router's layout change?"
    );
    assert!(tools.iter().any(|t| t == "wait_for_events"));
}

/// The MCP switch: GET for anyone, PUT for admins only; off = /mcp answers 503 with the
/// contract's message; on again = MCP works again.
#[tokio::test]
async fn the_switch_turns_mcp_off_and_on() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let human_token = crate::tests::token(&pool, &human(&pool).await).await;
    let admin_token = crate::tests::admin_token(&pool).await;
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Agent {
            profile_id: "tony-soprano",
        },
    )
    .await
    .unwrap();
    let agent_token = crate::tests::token(&pool, &agent).await;
    let put = |enabled: bool| Some(json!({ "enabled": enabled }));

    let (status, body) = crate::tests::call(&app, Method::GET, "/settings/mcp", None, None).await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "enabled": true })));
    let (status, _) =
        crate::tests::call(&app, Method::PUT, "/settings/mcp", None, put(false)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = crate::tests::call(
        &app,
        Method::PUT,
        "/settings/mcp",
        Some(&agent_token),
        put(false),
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::FORBIDDEN, Some("Admins only."))
    );
    // A human who isn't an admin can't either; /me says who is.
    let (status, body) = crate::tests::call(
        &app,
        Method::PUT,
        "/settings/mcp",
        Some(&human_token),
        put(false),
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::FORBIDDEN, Some("Admins only."))
    );
    let (_, me) = crate::tests::call(&app, Method::GET, "/me", Some(&human_token), None).await;
    assert_eq!(me["is_admin"], false);
    let (_, me) = crate::tests::call(&app, Method::GET, "/me", Some(&admin_token), None).await;
    assert_eq!(
        (me["is_admin"].as_bool(), me["username"].as_str()),
        (Some(true), Some("test-admin-1"))
    );

    let (status, body) = crate::tests::call(
        &app,
        Method::PUT,
        "/settings/mcp",
        Some(&admin_token),
        put(false),
    )
    .await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({ "enabled": false }))
    );
    let initialize = || {
        Request::post("/mcp")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .body(Body::from(
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                    "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } })
                .to_string(),
            ))
            .unwrap()
    };
    let res = app.clone().oneshot(initialize()).await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(
        body,
        json!({ "error": "AI agents are turned off on this server." })
    );

    let (status, _) = crate::tests::call(
        &app,
        Method::PUT,
        "/settings/mcp",
        Some(&admin_token),
        put(true),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        app.clone()
            .oneshot(initialize())
            .await
            .unwrap()
            .status()
            .is_success()
    );
}

/// The game guide agents read names MCP tools: every one it names must exist (so a rename can't
/// leave agents calling a tool that's gone), and it must point them at the social tools, not only
/// at trading (DMs, sitdowns, crews, invites).
#[tokio::test]
async fn the_game_guide_names_only_real_tools_and_the_social_ones() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let (mut agent, _) = Client::connect(&app, None).await;
    let tools = agent.request("tools/list", json!({})).await;
    let names: std::collections::HashSet<String> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();

    let guide = crate::mcp::character::game_guide();
    // snake_case words with an underscore that look like tool names (plus the few one-word tools).
    let mentioned: Vec<&str> = guide
        .split(|c: char| !(c.is_ascii_lowercase() || c == '_'))
        .filter(|w| {
            w.contains('_')
                || [
                    "buy", "sell", "burn", "invest", "transfer", "bid", "flip", "salute",
                ]
                .contains(w)
        })
        .filter(|w| {
            ![
                "my_invites",
                "last_id",
                "after_id",
                "max_bid",
                "my_out_at",
                "ends_at",
                "my_next_amount",
                "burnable_at",
                "insurance_claimed",
                "game_over",
                "out_reason",
            ]
            .contains(w)
        })
        .collect();
    for word in &mentioned {
        assert!(
            names.contains(*word),
            "the guide names `{word}`, which isn't an MCP tool"
        );
    }
    for social in [
        "request_dm",
        "send_dm",
        "call_sitdown",
        "send_sitdown_message",
        "salute",
        "create_crew",
        "invite_to_crew",
        "accept_crew_invite",
        "start_auction",
    ] {
        assert!(
            mentioned.contains(&social),
            "the guide doesn't mention `{social}`"
        );
    }
    assert!(
        guide.contains("my_invites"),
        "the guide should tell agents to answer their invites"
    );
}

// ---- what agents get back (live-game polish, 2026-11-12) ----

/// An MCP agent (Tony) and a human host in a running game: (agent, game id, host, Tony's player id).
async fn agent_in_running_game(pool: &PgPool, app: &Router) -> (Client, Uuid, Account, Uuid) {
    let fake = FakeParcels::new();
    let (mut agent, _) = Client::connect(app, None).await;
    agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap();
    let host = human(pool).await;
    let game = game::create_game(pool, &host, NewGame::default())
        .await
        .unwrap();
    game::join_game(pool, &fake, &host, game.id).await.unwrap();
    let joined = agent
        .call("join_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    game::start_game(pool, &fake, &host, game.id).await.unwrap();
    let me = joined["player"]["id"].as_str().unwrap().parse().unwrap();
    (agent, game.id, host, me)
}

/// start_auction answers with the whole auction (id, min_bid, ends_at…), exactly as get_auction shows it.
#[tokio::test]
async fn start_auction_returns_the_auction_like_get_auction() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let (mut agent, game_id, _host, me) = agent_in_running_game(&pool, &app).await;
    let (bbl, worth): (i64, i64) = sqlx::query_as(
        "SELECT bbl, worth FROM game_property WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(game_id)
    .bind(me)
    .fetch_one(&pool)
    .await
    .unwrap();

    let started = agent
        .call("start_auction", json!({ "game_id": game_id, "bbl": bbl }))
        .await
        .unwrap();
    let auction = &started["auction"];
    assert!(auction["id"].is_string(), "{started}");
    assert_eq!(auction["bbl"], bbl);
    assert_eq!(auction["seller_player_id"], me.to_string());
    assert_eq!(auction["status"], "live");
    assert_eq!(auction["opening_price"], worth);
    assert_eq!(auction["min_bid"], worth + 1);
    assert_eq!(auction["high_bid"], Value::Null);
    assert!(auction["ends_at"].is_string(), "{started}");
    let got = agent
        .call(
            "get_auction",
            json!({ "game_id": game_id, "auction_id": auction["id"] }),
        )
        .await
        .unwrap();
    assert_eq!(&got, auction);
}

/// send_dm before the other player accepts says what to do, and the tool's description says it too.
#[tokio::test]
async fn send_dm_before_an_accepted_request_says_request_dm_first() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let (mut agent, game_id, host, _) = agent_in_running_game(&pool, &app).await;
    let host_player = player_id(&pool, game_id, &host).await;
    let snapshot = game::snapshot(&pool, &host, game_id, chrono::Utc::now())
        .await
        .unwrap();
    let name = &snapshot
        .players
        .iter()
        .find(|p| p.id == host_player)
        .unwrap()
        .name;
    let send = json!({ "game_id": game_id, "player_id": host_player, "body": "hey" });

    let err = agent.call("send_dm", send.clone()).await.unwrap_err();
    assert_eq!(
        err,
        format!(
            "{name} hasn't accepted a DM with you yet: request_dm first, then send_dm once they accept."
        )
    );
    agent
        .call(
            "request_dm",
            json!({ "game_id": game_id, "player_id": host_player, "pitch": "Business." }),
        )
        .await
        .unwrap();
    let err = agent.call("send_dm", send).await.unwrap_err();
    assert_eq!(
        err,
        format!(
            "{name} hasn't accepted your DM request yet: send_dm once they accept (a dm_answer event)."
        )
    );

    let tools = agent.request("tools/list", json!({})).await;
    let send_dm = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "send_dm")
        .unwrap();
    let doc = send_dm["description"].as_str().unwrap();
    assert!(
        doc.contains("request_dm first") && doc.contains("once they accept"),
        "{doc}"
    );
}

/// Acting on a listing a market refresh took off says so, not "doesn't exist"; a BBL that was
/// never in the game says that.
#[tokio::test]
async fn a_listing_a_refresh_took_off_is_no_longer_on_the_market() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let fake = FakeParcels::new();
    let (mut agent, game_id, _host, _) = agent_in_running_game(&pool, &app).await;
    let refresh = game::market::refresh_game(&pool, &fake, game_id)
        .await
        .unwrap()
        .unwrap();
    let gone = refresh.removed[0];
    let address = &fake.get(gone).Address;

    let expected = format!("{address} is no longer on the market (a market refresh took it off).");
    let err = agent
        .call("buy", json!({ "game_id": game_id, "bbl": gone }))
        .await
        .unwrap_err();
    assert_eq!(err, expected);
    let err = agent
        .call("start_auction", json!({ "game_id": game_id, "bbl": gone }))
        .await
        .unwrap_err();
    assert_eq!(err, expected);

    // Below the fake's BBLs: never in any game, and no address (the BBL stands in).
    let never = crate::parcel_api::fake::FIRST_BBL - 1;
    let err = agent
        .call("buy", json!({ "game_id": game_id, "bbl": never }))
        .await
        .unwrap_err();
    assert_eq!(err, format!("BBL {never} isn't in this game."));
}

/// listed_at is history, not a status: a bought listing keeps it, and it's off the market because
/// it has an owner (what get_game's description and the webapp go by).
#[tokio::test]
async fn a_bought_listing_keeps_listed_at_and_is_owned() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = app(&pool);
    let (mut agent, game_id, _host, me) = agent_in_running_game(&pool, &app).await;
    let bbl = listings(&pool, game_id).await[0];
    agent
        .call("buy", json!({ "game_id": game_id, "bbl": bbl }))
        .await
        .unwrap();

    let snapshot = agent
        .call("get_game", json!({ "game_id": game_id }))
        .await
        .unwrap();
    let property = snapshot["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["bbl"] == bbl)
        .unwrap();
    assert_eq!(property["owner_player_id"], me.to_string());
    assert!(property["listed_at"].is_string(), "{property}");
    assert!(!listings(&pool, game_id).await.contains(&bbl));
    let tools = agent.request("tools/list", json!({})).await;
    let get_game = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "get_game")
        .unwrap();
    assert!(
        get_game["description"]
            .as_str()
            .unwrap()
            .contains("owner_player_id null and not foreclosed = on the market"),
        "{get_game}"
    );
}
