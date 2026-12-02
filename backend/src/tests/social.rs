//! Social: DMs + DM requests, sitdowns, crews, news, status cards, the agent pace, audiences
//! (tasks/contracts/social.md). Most flows go through the router (status codes + messages);
//! the timing rules call the services with a chosen `now`.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{call, player_id, test_pool, token, unique_username};
use crate::auth::{self, NewAccount};
use crate::entities::account::Account;
use crate::game;
use crate::parcel_api::fake::FakeParcels;
use crate::social::{MessageKind, dms, sitdowns};

/// One running game: the router, and each player's account, token, player id and name.
struct Game {
    pool: PgPool,
    app: Router,
    id: Uuid,
    players: Vec<P>,
}

struct P {
    account: Account,
    token: String,
    id: Uuid,
    name: String,
}

impl Game {
    /// A started game with `humans` humans (the first hosts) and agents playing `agents`.
    async fn start(humans: usize, agents: &[&str]) -> Self {
        let pool = test_pool().await;
        let fake = Arc::new(FakeParcels::new());
        let mut accounts = Vec::new();
        for _ in 0..humans {
            accounts.push(super::human(&pool).await);
        }
        for profile_id in agents {
            let agent = auth::register(
                &pool,
                &unique_username(),
                "pw",
                NewAccount::Agent { profile_id },
            )
            .await
            .unwrap();
            accounts.push(agent);
        }
        let id = game::create_game(&pool, &accounts[0], game::NewGame::default())
            .await
            .unwrap()
            .id;
        for a in &accounts {
            game::join_game(&pool, fake.as_ref(), a, id).await.unwrap();
        }
        game::start_game(&pool, fake.as_ref(), &accounts[0], id)
            .await
            .unwrap();
        let mut players = Vec::new();
        for account in accounts {
            let pid = player_id(&pool, id, &account).await;
            let name: String = sqlx::query_scalar(
                "SELECT COALESCE(pr.display_name, a.username) FROM game_player gp JOIN account a ON a.id = gp.account_id \
                 LEFT JOIN profile pr ON pr.id = gp.character WHERE gp.id = $1",
            )
            .bind(pid)
            .fetch_one(&pool)
            .await
            .unwrap();
            players.push(P {
                token: token(&pool, &account).await,
                account,
                id: pid,
                name,
            });
        }
        let app = crate::api::router(crate::api::AppState {
            pool: pool.clone(),
            parcels: fake,
            guard: crate::limits::Guard::off(),
        });
        Game {
            pool,
            app,
            id,
            players,
        }
    }

    fn p(&self, i: usize) -> &P {
        &self.players[i]
    }

    async fn post(&self, who: usize, path: &str, body: Value) -> (StatusCode, Value) {
        let uri = format!("/games/{}{path}", self.id);
        call(
            &self.app,
            Method::POST,
            &uri,
            Some(&self.p(who).token),
            Some(body),
        )
        .await
    }

    async fn get(&self, who: usize, path: &str) -> (StatusCode, Value) {
        let uri = format!("/games/{}{path}", self.id);
        call(&self.app, Method::GET, &uri, Some(&self.p(who).token), None).await
    }

    /// `who` asks `to` for a DM and `to` accepts.
    async fn open_dm(&self, who: usize, to: usize) {
        let (s, b) = self
            .post(
                who,
                &format!("/dms/{}/request", self.p(to).id),
                json!({ "pitch": "Business." }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        let (s, b) = self
            .post(to, &format!("/dms/{}/accept", self.p(who).id), json!({}))
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }

    /// Every event of this game that player `who` may see (audience NULL or containing them).
    async fn events_for(&self, who: usize) -> Vec<(String, Value)> {
        sqlx::query_as(
            "SELECT type, payload FROM game_event WHERE game_id = $1 \
             AND (audience IS NULL OR $2 = ANY(audience)) ORDER BY id",
        )
        .bind(self.id)
        .bind(self.p(who).id)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn news_texts(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 ORDER BY id")
            .bind(self.id)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    async fn sitdown_messages_in_db(&self, sitdown: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM chat_message WHERE sitdown_id = $1::uuid")
            .bind(sitdown)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

fn err(b: &Value) -> &str {
    b["error"].as_str().unwrap_or_default()
}

// ---- DMs ----

#[tokio::test]
async fn a_dm_request_is_accepted_then_the_thread_opens_both_ways() {
    let g = Game::start(3, &[]).await;
    let (a, b) = (g.p(0), g.p(1));
    // first contact must be a request
    let (s, body) = g
        .post(
            0,
            &format!("/dms/{}/messages", b.id),
            json!({ "body": "hey" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(
        err(&body),
        format!(
            "{} hasn't accepted a DM with you yet: request_dm first, then send_dm once they accept.",
            b.name
        )
    );

    let (s, body) = g
        .post(
            0,
            &format!("/dms/{}/request", b.id),
            json!({ "pitch": "  Got a proposition.  " }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert_eq!(body["message"], format!("Request sent to {}.", b.name));
    assert_eq!(body["thread"]["status"], "requested");
    assert_eq!(body["thread"]["pitch"], "Got a proposition.");
    assert_eq!(body["thread"]["player_id"], b.id.to_string());

    // B sees it in the snapshot; neither side can write yet
    let (_, snap) = g.get(1, "").await;
    assert_eq!(
        snap["my_invites"]["dms"][0]["from_player_id"],
        a.id.to_string()
    );
    assert_eq!(snap["my_invites"]["dms"][0]["pitch"], "Got a proposition.");
    let (s, body) = g
        .post(
            0,
            &format!("/dms/{}/messages", b.id),
            json!({ "body": "well?" }),
        )
        .await;
    assert_eq!(
        (s, err(&body)),
        (
            StatusCode::CONFLICT,
            &*format!(
                "{} hasn't accepted your DM request yet: send_dm once they accept (a dm_answer event).",
                b.name
            )
        )
    );
    let (_, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "body": "who's this" }),
        )
        .await;
    assert_eq!(
        err(&body),
        format!(
            "{} asked to talk to you: accept or decline their request first.",
            a.name
        )
    );
    let (_, body) = g
        .post(
            0,
            &format!("/dms/{}/request", b.id),
            json!({ "pitch": "again" }),
        )
        .await;
    assert_eq!(
        err(&body),
        format!("You already asked {}: wait for an answer.", b.name)
    );
    let (_, body) = g
        .post(
            1,
            &format!("/dms/{}/request", a.id),
            json!({ "pitch": "me too" }),
        )
        .await;
    assert_eq!(
        err(&body),
        format!(
            "{} already asked to talk to you: accept or decline their request.",
            a.name
        )
    );
    // only the recipient answers
    let (_, body) = g.post(0, &format!("/dms/{}/accept", b.id), json!({})).await;
    assert_eq!(
        err(&body),
        format!("{} hasn't asked to talk to you.", b.name)
    );

    let (s, body) = g.post(1, &format!("/dms/{}/accept", a.id), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(
        body["message"],
        format!("You're talking to {} now.", a.name)
    );
    assert_eq!(body["thread"]["status"], "accepted");
    let (_, body) = g
        .post(
            0,
            &format!("/dms/{}/request", b.id),
            json!({ "pitch": "x" }),
        )
        .await;
    assert_eq!(err(&body), format!("You're already talking to {}.", b.name));

    // both ways, text and stickers; history pages backwards
    for (who, to, text) in [(0, b.id, "one"), (1, a.id, "two"), (0, b.id, "three")] {
        let (s, body) = g
            .post(who, &format!("/dms/{to}/messages"), json!({ "body": text }))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{body}");
    }
    let (s, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "kind": "sticker", "body": "🍝" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(body["message"]["kind"], "sticker");
    let (_, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "kind": "sticker", "body": "lol" }),
        )
        .await;
    assert_eq!(err(&body), "That's not a sticker.");
    let (s, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "kind": "card", "body": "x" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{body}");
    let (_, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "body": "   " }),
        )
        .await;
    assert_eq!(err(&body), "Say something.");
    let (_, body) = g
        .post(
            1,
            &format!("/dms/{}/messages", a.id),
            json!({ "body": "x".repeat(501) }),
        )
        .await;
    assert_eq!(err(&body), "Messages are at most 500 characters.");

    let (_, page) = g.get(1, &format!("/dms/{}/messages?limit=2", a.id)).await;
    let texts: Vec<&str> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["three", "🍝"]);
    let before = page["next_before"].as_str().unwrap();
    let (_, page) = g
        .get(
            0,
            &format!("/dms/{}/messages?limit=2&before={before}", b.id),
        )
        .await;
    let texts: Vec<&str> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["one", "two"]);
    assert!(page["next_before"].is_null());
    let (s, body) = g.get(0, &format!("/dms/{}/messages?limit=0", b.id)).await;
    assert_eq!(
        (s, err(&body)),
        (StatusCode::BAD_REQUEST, "limit must be between 1 and 100.")
    );
    let (s, body) = g
        .get(
            0,
            &format!("/dms/{}/messages?before={}", b.id, Uuid::new_v4()),
        )
        .await;
    assert_eq!(
        (s, err(&body)),
        (
            StatusCode::BAD_REQUEST,
            "before isn't an item of this list."
        )
    );

    let (_, list) = g.get(0, "/dms").await;
    assert_eq!(list["threads"].as_array().unwrap().len(), 1);
    assert_eq!(list["threads"][0]["player_id"], b.id.to_string());
    assert_eq!(list["threads"][0]["last_message"]["body"], "🍝");
}

#[tokio::test]
async fn a_declined_request_can_be_asked_again_after_10_seconds() {
    let g = Game::start(2, &[]).await;
    let (a, b) = (g.p(0), g.p(1));
    let now = Utc::now();
    dms::request(&g.pool, &a.account, g.id, b.id, "Business.", now)
        .await
        .unwrap();
    let declined = dms::answer(&g.pool, &b.account, g.id, a.id, false, now)
        .await
        .unwrap();
    assert_eq!(declined.message, format!("You turned {} down.", a.name));
    assert_eq!(declined.thread.status, "declined");

    let e = dms::send(
        &g.pool,
        &a.account,
        g.id,
        b.id,
        MessageKind::Text,
        "hi",
        now,
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.message,
        format!(
            "{} turned you down: send them a new DM request to talk.",
            b.name
        )
    );
    let e = dms::send(
        &g.pool,
        &b.account,
        g.id,
        a.id,
        MessageKind::Text,
        "hi",
        now,
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.message,
        format!(
            "You turned {} down: send them a DM request to talk.",
            a.name
        )
    );

    let e = dms::request(
        &g.pool,
        &a.account,
        g.id,
        b.id,
        "Please.",
        now + Duration::milliseconds(2500),
    )
    .await
    .unwrap_err();
    assert_eq!(e.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        e.message,
        format!(
            "{} turned you down: you can ask again in 8 seconds.",
            b.name
        )
    );

    let again = dms::request(
        &g.pool,
        &a.account,
        g.id,
        b.id,
        "Please.",
        now + Duration::seconds(10),
    )
    .await
    .unwrap();
    assert_eq!(again.thread.status, "requested");
    assert_eq!(again.thread.pitch, "Please.");
    let accepted = dms::answer(
        &g.pool,
        &b.account,
        g.id,
        a.id,
        true,
        now + Duration::seconds(11),
    )
    .await
    .unwrap();
    assert_eq!(accepted.thread.status, "accepted");

    // The one who declined can ask any time (the thread is reopened as their request).
    let g = Game::start(2, &[]).await;
    let (a, b) = (g.p(0), g.p(1));
    dms::request(&g.pool, &a.account, g.id, b.id, "Business.", now)
        .await
        .unwrap();
    dms::answer(&g.pool, &b.account, g.id, a.id, false, now)
        .await
        .unwrap();
    let theirs = dms::request(&g.pool, &b.account, g.id, a.id, "Changed my mind.", now)
        .await
        .unwrap();
    assert_eq!(theirs.thread.requested_by, b.id);
    let (_, snap) = g.get(0, "").await;
    assert_eq!(snap["my_invites"]["dms"][0]["pitch"], "Changed my mind.");
}

#[tokio::test]
async fn dm_requests_check_their_input() {
    let g = Game::start(2, &[]).await;
    let b = g.p(1).id;
    let unknown = Uuid::new_v4();
    let cases = [
        (
            b,
            json!({ "pitch": "  " }),
            StatusCode::BAD_REQUEST,
            "Add a short pitch: what's the business?".to_string(),
        ),
        (
            b,
            json!({ "pitch": "x".repeat(141) }),
            StatusCode::BAD_REQUEST,
            "Keep the pitch to 140 characters.".into(),
        ),
        (
            unknown,
            json!({ "pitch": "hi" }),
            StatusCode::NOT_FOUND,
            crate::game::no_such_player(unknown),
        ),
        (
            g.p(0).id,
            json!({ "pitch": "hi" }),
            StatusCode::CONFLICT,
            "Pick another player to talk to.".into(),
        ),
    ];
    for (to, body, status, message) in cases {
        let (s, res) = g.post(0, &format!("/dms/{to}/request"), body).await;
        assert_eq!((s, err(&res)), (status, &*message));
    }
    let (s, _) = g
        .post(
            0,
            &format!("/dms/{b}/request"),
            json!({ "pitch": "x".repeat(140) }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn a_third_player_never_sees_a_dm_or_its_events() {
    let g = Game::start(3, &[]).await;
    let (a, b, c) = (g.p(0), g.p(1), g.p(2));
    g.open_dm(0, 1).await;
    g.post(
        0,
        &format!("/dms/{}/messages", b.id),
        json!({ "body": "the secret" }),
    )
    .await;
    let (s, _) = g
        .post(
            1,
            "/status",
            json!({ "player_id": a.id, "share": { "player_id": a.id } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    // the pair sees every DM event; the third player none of them
    for who in [0, 1] {
        let kinds: Vec<String> = g.events_for(who).await.into_iter().map(|e| e.0).collect();
        for kind in ["dm_request", "dm_answer", "chat"] {
            assert!(
                kinds.iter().any(|k| k == kind),
                "player {who} misses {kind}: {kinds:?}"
            );
        }
    }
    for (kind, payload) in g.events_for(2).await {
        assert!(
            !["dm_request", "dm_answer", "chat"].contains(&kind.as_str()),
            "{kind}"
        );
        assert!(!payload.to_string().contains("the secret"));
    }
    // through the event feed too
    let feed = game::events::wait(
        &g.pool,
        &c.account,
        g.id,
        None,
        std::time::Duration::ZERO,
        game::events::Wanted::AllBut(&[]),
    )
    .await
    .unwrap();
    assert!(
        feed.events
            .iter()
            .all(|e| !["dm_request", "dm_answer", "chat"].contains(&e.kind.as_str()))
    );
    let audiences: Vec<Vec<Uuid>> = sqlx::query_scalar(
        "SELECT audience FROM game_event WHERE game_id = $1 AND type IN ('dm_request', 'dm_answer', 'chat')",
    )
    .bind(g.id)
    .fetch_all(&g.pool)
    .await
    .unwrap();
    assert!(audiences.len() >= 4);
    for mut audience in audiences {
        audience.sort();
        let mut pair = vec![a.id, b.id];
        pair.sort();
        assert_eq!(audience, pair);
    }

    // and nothing through the routes: C only ever addresses its own threads
    let (_, list) = g.get(2, "/dms").await;
    assert_eq!(list["threads"], json!([]));
    let (s, page) = g.get(2, &format!("/dms/{}/messages", a.id)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(page["thread"].is_null());
    assert_eq!(page["messages"], json!([]));
    let (_, snap) = g.get(2, "").await;
    assert_eq!(snap["my_invites"]["dms"], json!([]));
    let (s, _) = g.post(2, &format!("/dms/{}/accept", a.id), json!({})).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

// ---- the agent pace ----

#[tokio::test]
async fn agents_wait_5_seconds_between_messages_across_chats_humans_dont() {
    let g = Game::start(2, &["silvio-dante"]).await;
    let (h, h2, agent) = (g.p(0), g.p(1), g.p(2));
    let t = Utc::now();
    // the human asks, the agent accepts (answers aren't messages)
    dms::request(&g.pool, &h.account, g.id, agent.id, "Talk?", t)
        .await
        .unwrap();
    dms::answer(&g.pool, &agent.account, g.id, h.id, true, t)
        .await
        .unwrap();

    dms::send(
        &g.pool,
        &agent.account,
        g.id,
        h.id,
        MessageKind::Text,
        "one",
        t,
    )
    .await
    .unwrap();
    let e = dms::send(
        &g.pool,
        &agent.account,
        g.id,
        h.id,
        MessageKind::Text,
        "two",
        t + Duration::seconds(3),
    )
    .await
    .unwrap_err();
    assert_eq!(e.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        e.message,
        "Slow down: wait 2 seconds before your next message."
    );
    let e = dms::send(
        &g.pool,
        &agent.account,
        g.id,
        h.id,
        MessageKind::Text,
        "two",
        t + Duration::milliseconds(4500),
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.message,
        "Slow down: wait 1 second before your next message."
    );
    // a DM request counts too, and a refused message didn't move the clock
    let e = dms::request(
        &g.pool,
        &agent.account,
        g.id,
        h2.id,
        "Hi.",
        t + Duration::seconds(4),
    )
    .await
    .unwrap_err();
    assert_eq!(e.status, StatusCode::TOO_MANY_REQUESTS);
    dms::request(
        &g.pool,
        &agent.account,
        g.id,
        h2.id,
        "Hi.",
        t + Duration::seconds(5),
    )
    .await
    .unwrap();

    // ... and sitdown messages
    let sd = sitdowns::call(&g.pool, &h.account, g.id, &[h2.id, agent.id], false, t)
        .await
        .unwrap();
    sitdowns::answer(
        &g.pool,
        &agent.account,
        g.id,
        sd.sitdown.id,
        true,
        t + Duration::seconds(6),
    )
    .await
    .unwrap();
    let e = sitdowns::send(
        &g.pool,
        &agent.account,
        g.id,
        sd.sitdown.id,
        MessageKind::Text,
        "hi",
        t + Duration::seconds(7),
    )
    .await
    .unwrap_err();
    assert_eq!(
        e.message,
        "Slow down: wait 3 seconds before your next message."
    );
    sitdowns::send(
        &g.pool,
        &agent.account,
        g.id,
        sd.sitdown.id,
        MessageKind::Sticker,
        "🍷",
        t + Duration::seconds(10),
    )
    .await
    .unwrap();
    // a rule failure isn't paced (and doesn't take the turn)
    let e = dms::send(
        &g.pool,
        &agent.account,
        g.id,
        h2.id,
        MessageKind::Text,
        "x",
        t + Duration::seconds(11),
    )
    .await
    .unwrap_err();
    assert_eq!(e.status, StatusCode::CONFLICT);

    // humans aren't limited
    for text in ["a", "b", "c"] {
        dms::send(
            &g.pool,
            &h.account,
            g.id,
            agent.id,
            MessageKind::Text,
            text,
            t,
        )
        .await
        .unwrap();
    }
}

// ---- sitdowns ----

#[tokio::test]
async fn a_sitdown_runs_and_its_messages_are_gone_after_salute() {
    let g = Game::start(4, &[]).await;
    let (a, b, c, d) = (g.p(0), g.p(1), g.p(2), g.p(3));
    let unknown = Uuid::new_v4();
    let (s, body) = g
        .post(
            0,
            "/sitdowns",
            json!({ "player_ids": [b.id, a.id, unknown] }),
        )
        .await;
    assert_eq!(
        (s, err(&body)),
        (
            StatusCode::CONFLICT,
            &*format!(
                "A sitdown needs at least 2 other players. {}",
                crate::game::no_such_player(unknown)
            )
        )
    );

    let (s, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id] }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let list = format!("{} and {}", b.name, c.name);
    assert_eq!(body["message"], format!("Sitdown started with {list}."));
    let sid = body["sitdown"]["id"].as_str().unwrap().to_string();
    assert!(
        g.news_texts()
            .await
            .contains(&format!("{} called a sitdown with {list}.", a.name))
    );

    // invited: in my_invites, can't read or post yet; outsiders get 404
    let (_, snap) = g.get(1, "").await;
    assert_eq!(snap["my_invites"]["sitdowns"][0]["id"], sid.as_str());
    let (_, body) = g
        .post(
            1,
            &format!("/sitdowns/{sid}/messages"),
            json!({ "body": "hi" }),
        )
        .await;
    assert_eq!(err(&body), "Join the sitdown first.");
    let (s, body) = g.get(3, &format!("/sitdowns/{sid}/messages")).await;
    assert_eq!((s, err(&body)), (StatusCode::NOT_FOUND, "No such sitdown."));
    let (s, _) = g
        .post(3, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, body) = g
        .post(1, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    assert_eq!(
        (s, body["message"].as_str().unwrap()),
        (StatusCode::OK, "You joined the sitdown.")
    );
    let (_, body) = g
        .post(1, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    assert_eq!(err(&body), "You already answered.");
    g.post(
        0,
        &format!("/sitdowns/{sid}/messages"),
        json!({ "body": "Let's talk." }),
    )
    .await;
    let (s, _) = g
        .post(
            1,
            &format!("/sitdowns/{sid}/messages"),
            json!({ "body": "Talk." }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, page) = g.get(0, &format!("/sitdowns/{sid}/messages")).await;
    let lines: Vec<(&str, &str)> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["kind"].as_str().unwrap(), m["body"].as_str().unwrap()))
        .collect();
    let joined = format!("{} has joined the sit-down.", b.name);
    assert_eq!(
        lines,
        [
            ("system", joined.as_str()),
            ("text", "Let's talk."),
            ("text", "Talk.")
        ]
    );
    // the sitdown's chat goes to its joined members only (not C, still invited; not D)
    for (kind, payload) in g
        .events_for(3)
        .await
        .into_iter()
        .chain(g.events_for(2).await)
    {
        assert!(kind != "chat", "{payload}");
    }
    let (_, snap) = g.get(1, "").await;
    assert_eq!(snap["my_sitdowns"][0]["id"], sid.as_str());

    // only the caller ends it
    let (_, body) = g
        .post(1, &format!("/sitdowns/{sid}/salute"), json!({}))
        .await;
    assert_eq!(
        err(&body),
        "Only the player who called the sitdown can end it."
    );
    let (s, body) = g
        .post(0, &format!("/sitdowns/{sid}/salute"), json!({}))
        .await;
    assert_eq!(
        (s, body["message"].as_str().unwrap()),
        (StatusCode::OK, "Salute. The sitdown is over.")
    );
    assert_eq!(g.sitdown_messages_in_db(&sid).await, 0);
    let (s, body) = g.get(1, &format!("/sitdowns/{sid}/messages")).await;
    assert_eq!(
        (s, err(&body)),
        (StatusCode::CONFLICT, "That sitdown is over.")
    );
    let (_, body) = g
        .post(2, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    assert_eq!(err(&body), "That sitdown is over.");
    let ended: Vec<(String, Value)> = g
        .events_for(2)
        .await
        .into_iter()
        .filter(|e| e.0 == "sitdown_ended")
        .collect();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].1["reason"], "salute");
    assert!(
        g.events_for(3)
            .await
            .iter()
            .all(|e| e.0 != "sitdown_ended" && e.0 != "sitdown")
    );
    let (_, snap) = g.get(1, "").await;
    assert_eq!(snap["my_sitdowns"], json!([]));
    let _ = d;
}

#[tokio::test]
async fn members_leave_and_a_sitdown_with_nobody_left_ends_by_itself() {
    let g = Game::start(3, &[]).await;
    let (b, c) = (g.p(1), g.p(2));
    let (_, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id] }))
        .await;
    let sid = body["sitdown"]["id"].as_str().unwrap().to_string();
    g.post(1, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    g.post(2, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    let (_, body) = g
        .post(0, &format!("/sitdowns/{sid}/leave"), json!({}))
        .await;
    assert_eq!(err(&body), "You called this sitdown: Salute to end it.");

    let (s, body) = g
        .post(1, &format!("/sitdowns/{sid}/leave"), json!({}))
        .await;
    assert_eq!(
        (s, body["message"].as_str().unwrap()),
        (StatusCode::OK, "You left the sitdown.")
    );
    let (_, page) = g.get(2, &format!("/sitdowns/{sid}/messages")).await;
    let last = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["body"], format!("{} has left the sit-down.", b.name));
    assert_eq!(last["kind"], "system");
    let (s, _) = g.get(1, &format!("/sitdowns/{sid}/messages")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, body) = g
        .post(
            1,
            &format!("/sitdowns/{sid}/messages"),
            json!({ "body": "back" }),
        )
        .await;
    assert_eq!(err(&body), "No such sitdown.");

    // the last one leaving ends it: messages deleted
    g.post(2, &format!("/sitdowns/{sid}/leave"), json!({}))
        .await;
    assert_eq!(g.sitdown_messages_in_db(&sid).await, 0);
    let ended: Vec<Value> = g
        .events_for(0)
        .await
        .into_iter()
        .filter(|e| e.0 == "sitdown_ended")
        .map(|e| e.1)
        .collect();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["reason"], "empty");

    // every invitee declining ends it too
    let (_, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id] }))
        .await;
    let sid = body["sitdown"]["id"].as_str().unwrap().to_string();
    let (_, body) = g
        .post(1, &format!("/sitdowns/{sid}/decline"), json!({}))
        .await;
    assert_eq!(body["message"], "You declined the sitdown.");
    let (s, _) = g
        .post(
            0,
            &format!("/sitdowns/{sid}/messages"),
            json!({ "body": "anyone?" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    g.post(2, &format!("/sitdowns/{sid}/decline"), json!({}))
        .await;
    let (_, body) = g
        .post(0, &format!("/sitdowns/{sid}/salute"), json!({}))
        .await;
    assert_eq!(err(&body), "That sitdown is over.");
    assert_eq!(g.sitdown_messages_in_db(&sid).await, 0);
}

#[tokio::test]
async fn a_sitdown_ends_when_its_caller_flips() {
    let g = Game::start(3, &[]).await;
    let (b, c) = (g.p(1), g.p(2));
    let (_, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id] }))
        .await;
    let sid = body["sitdown"]["id"].as_str().unwrap().to_string();
    g.post(1, &format!("/sitdowns/{sid}/accept"), json!({}))
        .await;
    g.post(
        1,
        &format!("/sitdowns/{sid}/messages"),
        json!({ "body": "hm" }),
    )
    .await;
    let (s, _) = g.post(0, "/flip", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(g.sitdown_messages_in_db(&sid).await, 0);
    let (_, body) = g
        .post(
            1,
            &format!("/sitdowns/{sid}/messages"),
            json!({ "body": "hello?" }),
        )
        .await;
    assert_eq!(err(&body), "That sitdown is over.");
    let ended: Vec<Value> = g
        .events_for(2)
        .await
        .into_iter()
        .filter(|e| e.0 == "sitdown_ended")
        .map(|e| e.1)
        .collect();
    assert_eq!(
        ended,
        [json!({ "sitdown_id": sid, "by_player_id": null, "reason": "caller_out" })]
    );
}

#[tokio::test]
async fn jail_and_crews_limit_who_sits_down() {
    let g = Game::start(4, &[]).await;
    let (b, c, d) = (g.p(1), g.p(2), g.p(3));
    let jail = |id: Uuid| {
        sqlx::query("UPDATE game_player SET status = 'jailed' WHERE id = $1")
            .bind(id)
            .execute(&g.pool)
    };
    jail(c.id).await.unwrap();
    let (_, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id] }))
        .await;
    assert_eq!(
        err(&body),
        format!("{} is in jail and can't join a sitdown.", c.name)
    );
    jail(d.id).await.unwrap();
    let (_, body) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b.id, c.id, d.id] }))
        .await;
    assert_eq!(
        err(&body),
        format!(
            "{}, {} are in jail and can't join a sitdown.",
            c.name, d.name
        )
    );
    let (_, body) = g
        .post(2, "/sitdowns", json!({ "player_ids": [b.id, g.p(0).id] }))
        .await;
    assert_eq!(
        err(&body),
        "You're in jail: you can only buy, invest and sell."
    );

    // crew sitdowns: everyone invited must be in your crew
    sqlx::query("UPDATE game_player SET status = 'active' WHERE game_id = $1")
        .bind(g.id)
        .execute(&g.pool)
        .await
        .unwrap();
    let (_, body) = g
        .post(
            0,
            "/sitdowns",
            json!({ "player_ids": [b.id, c.id], "crew_only": true }),
        )
        .await;
    assert_eq!(err(&body), "You're not in a crew.");
    g.post(0, "/crews", json!({ "name": "Lupertazzi" })).await;
    let (_, inv) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    g.post(
        1,
        &format!(
            "/crews/invites/{}/accept",
            inv["invite"]["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    let (_, body) = g
        .post(
            0,
            "/sitdowns",
            json!({ "player_ids": [b.id, c.id], "crew_only": true }),
        )
        .await;
    assert_eq!(err(&body), format!("{} isn't in your crew.", c.name));
    let (_, inv) = g
        .post(0, "/crews/invites", json!({ "player_id": c.id }))
        .await;
    g.post(
        2,
        &format!(
            "/crews/invites/{}/accept",
            inv["invite"]["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    let (s, body) = g
        .post(
            0,
            "/sitdowns",
            json!({ "player_ids": [b.id, c.id], "crew_only": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert!(
        g.news_texts()
            .await
            .iter()
            .any(|t| t.contains("called a crew sitdown with"))
    );
}

// ---- crews ----

#[tokio::test]
async fn crews_are_founded_joined_left_and_kicked() {
    let g = Game::start(4, &[]).await;
    let (a, b, c) = (g.p(0), g.p(1), g.p(2));
    for (name, status, message) in [
        ("   ", StatusCode::BAD_REQUEST, "Give your crew a name."),
        (
            "x".repeat(25).as_str(),
            StatusCode::BAD_REQUEST,
            "Crew names are at most 24 characters.",
        ),
    ] {
        let (s, body) = g.post(0, "/crews", json!({ "name": name })).await;
        assert_eq!((s, err(&body)), (status, message));
    }
    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    assert_eq!(err(&body), "Create a crew first.");
    let (s, body) = g
        .post(0, "/crews", json!({ "name": "  Lupertazzi   Family " }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert_eq!(
        body["message"],
        "You founded Lupertazzi Family. You're its Capo."
    );
    assert_eq!(body["crew"]["capo_player_id"], a.id.to_string());
    let crew_id = body["crew"]["id"].as_str().unwrap().to_string();
    let (_, body) = g.post(0, "/crews", json!({ "name": "Other" })).await;
    assert_eq!(err(&body), "You're already in the Lupertazzi Family crew.");
    let (_, body) = g
        .post(1, "/crews", json!({ "name": "lupertazzi family" }))
        .await;
    assert_eq!(
        err(&body),
        "There's already a crew called lupertazzi family."
    );

    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": a.id }))
        .await;
    assert_eq!(err(&body), "Pick another player to invite.");
    let (s, body) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(body["message"], format!("Invite sent to {}.", b.name));
    let invite = body["invite"]["id"].as_str().unwrap().to_string();
    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    assert_eq!(err(&body), format!("{} already has an invite.", b.name));
    let (_, snap) = g.get(1, "").await;
    assert_eq!(
        snap["my_invites"]["crews"][0]["crew_name"],
        "Lupertazzi Family"
    );
    // only the invitee answers
    let (_, body) = g
        .post(2, &format!("/crews/invites/{invite}/accept"), json!({}))
        .await;
    assert_eq!(err(&body), "That invite is gone.");
    let (s, body) = g
        .post(1, &format!("/crews/invites/{invite}/accept"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["message"], "You joined Lupertazzi Family.");
    let (_, body) = g
        .post(1, &format!("/crews/invites/{invite}/accept"), json!({}))
        .await;
    assert_eq!(err(&body), "That invite is gone.");
    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    assert_eq!(
        err(&body),
        format!("{} is already in Lupertazzi Family.", b.name)
    );
    let (_, body) = g
        .post(1, "/crews/invites", json!({ "player_id": c.id }))
        .await;
    assert_eq!(err(&body), "Only your crew's Capo can invite players.");
    let (_, body) = g.post(1, "/crews/kick", json!({ "player_id": a.id })).await;
    assert_eq!(err(&body), "Only your crew's Capo can kick players.");

    // decline
    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": c.id }))
        .await;
    let invite = body["invite"]["id"].as_str().unwrap().to_string();
    let (_, body) = g
        .post(2, &format!("/crews/invites/{invite}/decline"), json!({}))
        .await;
    assert_eq!(body["message"], "You turned down Lupertazzi Family.");

    // kick, leave, dissolve
    let (_, body) = g.post(0, "/crews/kick", json!({ "player_id": c.id })).await;
    assert_eq!(err(&body), "They're not in your crew.");
    let (_, body) = g.post(0, "/crews/kick", json!({ "player_id": b.id })).await;
    assert_eq!(
        body["message"],
        format!("Kicked {} out of Lupertazzi Family.", b.name)
    );
    let (_, body) = g.post(1, "/crews/leave", json!({})).await;
    assert_eq!(err(&body), "You're not in a crew.");
    let (_, inv) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    g.post(
        1,
        &format!(
            "/crews/invites/{}/accept",
            inv["invite"]["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    let (_, body) = g.post(1, "/crews/leave", json!({})).await;
    assert_eq!(body["message"], "You left Lupertazzi Family.");
    let (_, body) = g.post(0, "/crews/leave", json!({})).await;
    assert_eq!(body["message"], "You dissolved Lupertazzi Family.");
    let (_, snap) = g.get(0, "").await;
    assert_eq!(snap["crews"], json!([]));

    let news = g.news_texts().await;
    for line in [
        format!("{} founded the Lupertazzi Family crew.", a.name),
        format!("{} joined the Lupertazzi Family crew.", b.name),
        format!(
            "{} kicked {} out of the Lupertazzi Family crew.",
            a.name, b.name
        ),
        format!("{} left the Lupertazzi Family crew.", b.name),
        format!("{} dissolved the Lupertazzi Family crew.", a.name),
    ] {
        assert!(news.contains(&line), "missing {line:?} in {news:?}");
    }
    // crew events are public; invites only between the Capo and the invitee
    let d_sees: Vec<String> = g.events_for(3).await.into_iter().map(|e| e.0).collect();
    assert!(d_sees.contains(&"crew".to_string()));
    assert!(!d_sees.contains(&"crew_invite".to_string()));
    let removed: Vec<Value> = g
        .events_for(3)
        .await
        .into_iter()
        .filter(|e| e.1["action"] == "dissolved")
        .map(|e| e.1)
        .collect();
    assert_eq!(removed[0]["removed_crew_ids"], json!([crew_id]));
}

#[tokio::test]
async fn a_crew_merge_makes_the_inviter_capo() {
    let g = Game::start(5, &[]).await;
    let (a, b, c, d) = (g.p(0), g.p(1), g.p(2), g.p(3));
    // A runs "The Bada Bing" with D; B runs "Lupertazzi" with C
    g.post(0, "/crews", json!({ "name": "The Bada Bing" }))
        .await;
    let (_, inv) = g
        .post(0, "/crews/invites", json!({ "player_id": d.id }))
        .await;
    g.post(
        3,
        &format!(
            "/crews/invites/{}/accept",
            inv["invite"]["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    let (_, body) = g.post(1, "/crews", json!({ "name": "Lupertazzi" })).await;
    let theirs = body["crew"]["id"].as_str().unwrap().to_string();
    let (_, inv) = g
        .post(1, "/crews/invites", json!({ "player_id": c.id }))
        .await;
    g.post(
        2,
        &format!(
            "/crews/invites/{}/accept",
            inv["invite"]["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    // Lupertazzi had invited E: that invite goes away with the merge
    let (_, pending) = g
        .post(1, "/crews/invites", json!({ "player_id": g.p(4).id }))
        .await;

    let (_, body) = g
        .post(0, "/crews/invites", json!({ "player_id": b.id }))
        .await;
    assert_eq!(
        body["message"],
        format!(
            "Invite sent to {}. If they accept, Lupertazzi merges into The Bada Bing.",
            b.name
        )
    );
    assert_eq!(body["invite"]["merge"], true);
    let (s, body) = g
        .post(
            1,
            &format!(
                "/crews/invites/{}/accept",
                body["invite"]["id"].as_str().unwrap()
            ),
            json!({}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["message"], "You merged Lupertazzi into The Bada Bing.");
    assert_eq!(body["crew"]["capo_player_id"], a.id.to_string());
    let mut members: Vec<String> = body["crew"]["member_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    members.sort();
    let mut expected: Vec<String> = [a.id, b.id, c.id, d.id]
        .iter()
        .map(Uuid::to_string)
        .collect();
    expected.sort();
    assert_eq!(members, expected);

    let (_, snap) = g.get(2, "").await;
    assert_eq!(snap["crews"].as_array().unwrap().len(), 1);
    assert_eq!(snap["crews"][0]["capo_player_id"], a.id.to_string());
    let (_, snap) = g.get(4, "").await;
    assert_eq!(snap["my_invites"]["crews"], json!([]));
    let (_, body) = g
        .post(
            4,
            &format!(
                "/crews/invites/{}/accept",
                pending["invite"]["id"].as_str().unwrap()
            ),
            json!({}),
        )
        .await;
    assert_eq!(err(&body), "That invite is gone.");
    assert!(g.news_texts().await.contains(&format!(
        "{} merged the Lupertazzi crew into The Bada Bing.",
        b.name
    )));
    let merged: Vec<Value> = g
        .events_for(4)
        .await
        .into_iter()
        .filter(|e| e.1["action"] == "merged")
        .map(|e| e.1)
        .collect();
    assert_eq!(merged[0]["removed_crew_ids"], json!([theirs]));
    // B is a plain member now: A still kicks, B can't
    let (_, body) = g.post(1, "/crews/kick", json!({ "player_id": c.id })).await;
    assert_eq!(err(&body), "Only your crew's Capo can kick players.");
}

// ---- news, status, game over ----

#[tokio::test]
async fn news_pages_back_and_clear_is_per_player() {
    let g = Game::start(2, &[]).await;
    for i in 0..18 {
        g.post(0, "/crews", json!({ "name": format!("Crew {i}") }))
            .await;
        g.post(0, "/crews/leave", json!({})).await;
    }
    let (_, snap) = g.get(1, "").await;
    let news = snap["news"].as_array().unwrap();
    assert_eq!(news.len(), 15);
    assert_eq!(
        news[14]["text"],
        format!("{} dissolved the Crew 17 crew.", g.p(0).name)
    );
    assert!(news[0]["id"].as_i64() < news[14]["id"].as_i64());
    assert!(snap["news_cleared_through"].is_null());

    let (_, page) = g.get(1, "/news?limit=100").await;
    let all = page["news"].as_array().unwrap().clone();
    assert!(all.len() >= 36, "{}", all.len());
    let (_, page) = g.get(1, "/news?limit=10").await;
    assert_eq!(page["news"].as_array().unwrap().len(), 10);
    let before = page["next_before"].as_i64().unwrap();
    assert_eq!(before, page["news"][0]["id"].as_i64().unwrap());
    let (_, older) = g.get(1, &format!("/news?limit=10&before={before}")).await;
    assert_eq!(older["news"][9]["id"].as_i64().unwrap() + 1, before);

    let last = news[14]["id"].as_i64().unwrap();
    let (s, body) = g
        .post(1, "/news/clear", json!({ "through_id": last }))
        .await;
    assert_eq!(
        (s, body["news_cleared_through"].as_i64()),
        (StatusCode::OK, Some(last))
    );
    let (_, body) = g.post(1, "/news/clear", json!({ "through_id": 1 })).await;
    assert_eq!(body["news_cleared_through"].as_i64(), Some(last)); // never goes backwards
    let (_, snap) = g.get(1, "").await;
    assert_eq!(snap["news_cleared_through"].as_i64(), Some(last));
    let (_, snap) = g.get(0, "").await;
    assert!(snap["news_cleared_through"].is_null());
}

#[tokio::test]
async fn status_cards_are_private_unless_shared() {
    let g = Game::start(2, &[]).await;
    let (a, b) = (g.p(0), g.p(1));
    let (s, body) = g.post(0, "/status", json!({ "player_id": b.id })).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["card"]["title"], b.name.as_str());
    let labels: Vec<&str> = body["card"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "Role",
            "Status",
            "Balance",
            "Properties",
            "Portfolio worth",
            "Foreclosures"
        ]
    );
    assert_eq!(body["card"]["rows"][0]["value"], "Made Man");
    assert_eq!(body["card"]["rows"][1]["value"], "Active");
    assert_eq!(body["card"]["rows"][2]["value"], "$100,000");
    assert_eq!(body["card"]["rows"][3]["value"], "1");
    assert!(body["message"].is_null());
    let chats: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_message WHERE game_id = $1")
        .bind(g.id)
        .fetch_one(&g.pool)
        .await
        .unwrap();
    assert_eq!(chats, 0);

    let bbl: i64 = sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(g.id)
    .bind(a.id)
    .fetch_one(&g.pool)
    .await
    .unwrap();
    let (_, body) = g.post(1, "/status", json!({ "bbl": bbl })).await;
    let rows = &body["card"]["rows"];
    assert_eq!(rows[0], json!({ "label": "Owner", "value": a.name }));
    assert_eq!(rows[2]["value"], "Intact");
    assert_eq!(rows[3]["value"], "0");
    assert_eq!(rows[4]["value"], "None");

    for (req, status, message) in [
        (
            json!({}),
            StatusCode::BAD_REQUEST,
            "Pick a player or a property.",
        ),
        (
            json!({ "player_id": b.id, "bbl": bbl }),
            StatusCode::BAD_REQUEST,
            "Pick a player or a property.",
        ),
        (
            json!({ "player_id": Uuid::nil() }),
            StatusCode::NOT_FOUND,
            &crate::game::no_such_player(Uuid::nil()),
        ),
        (
            json!({ "bbl": 42 }),
            StatusCode::NOT_FOUND,
            "BBL 42 isn't in this game.",
        ),
        (
            json!({ "bbl": bbl, "share": {} }),
            StatusCode::BAD_REQUEST,
            "Share with one chat: a player_id or a sitdown_id.",
        ),
    ] {
        let (s, body) = g.post(0, "/status", req).await;
        assert_eq!((s, err(&body)), (status, message));
    }
    let (_, body) = g
        .post(
            0,
            "/status",
            json!({ "bbl": bbl, "share": { "player_id": b.id } }),
        )
        .await;
    assert_eq!(
        err(&body),
        format!(
            "{} hasn't accepted a DM with you yet: request_dm first, then send_dm once they accept.",
            b.name
        )
    );

    g.open_dm(0, 1).await;
    let (s, body) = g
        .post(
            0,
            "/status",
            json!({ "bbl": bbl, "share": { "player_id": b.id } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["message"]["kind"], "card");
    assert_eq!(body["message"]["card"], body["card"]);
    let (_, page) = g.get(1, &format!("/dms/{}/messages", a.id)).await;
    assert_eq!(page["messages"][0]["card"]["rows"][0]["label"], "Owner");
}

#[tokio::test]
async fn every_action_is_refused_before_the_start_after_the_end_and_when_out() {
    let g = Game::start(3, &[]).await;
    let b = g.p(1).id;
    let actions = [
        (format!("/dms/{b}/request"), json!({ "pitch": "hi" })),
        (format!("/dms/{b}/accept"), json!({})),
        (format!("/dms/{b}/messages"), json!({ "body": "hi" })),
        (
            "/sitdowns".to_string(),
            json!({ "player_ids": [b, g.p(2).id] }),
        ),
        (format!("/sitdowns/{}/salute", Uuid::new_v4()), json!({})),
        (format!("/sitdowns/{}/leave", Uuid::new_v4()), json!({})),
        ("/crews".to_string(), json!({ "name": "X" })),
        ("/crews/invites".to_string(), json!({ "player_id": b })),
        ("/crews/leave".to_string(), json!({})),
        ("/crews/kick".to_string(), json!({ "player_id": b })),
        ("/news/clear".to_string(), json!({ "through_id": 1 })),
        ("/status".to_string(), json!({ "player_id": b })),
    ];

    // out: flipped players can't act; others can't reach them
    g.post(2, "/flip", json!({})).await;
    for (path, body) in &actions {
        let (s, res) = g.post(2, path, body.clone()).await;
        assert_eq!(
            (s, err(&res)),
            (StatusCode::CONFLICT, "You're out of this game."),
            "{path}"
        );
    }
    let (_, res) = g
        .post(
            0,
            &format!("/dms/{}/request", g.p(2).id),
            json!({ "pitch": "hi" }),
        )
        .await;
    assert_eq!(err(&res), format!("{} is out of the game.", g.p(2).name));
    let (_, res) = g
        .post(0, "/sitdowns", json!({ "player_ids": [b, g.p(2).id] }))
        .await;
    assert_eq!(err(&res), format!("{} is out of the game.", g.p(2).name));
    g.post(0, "/crews", json!({ "name": "Ours" })).await;
    let (_, res) = g
        .post(0, "/crews/invites", json!({ "player_id": g.p(2).id }))
        .await;
    assert_eq!(err(&res), format!("{} is out of the game.", g.p(2).name));

    // over
    sqlx::query(
        "UPDATE game SET status = 'ended', ended_at = now(), ended_by = 'time_limit' WHERE id = $1",
    )
    .bind(g.id)
    .execute(&g.pool)
    .await
    .unwrap();
    for (path, body) in &actions {
        let (s, res) = g.post(0, path, body.clone()).await;
        assert_eq!(
            (s, err(&res)),
            (StatusCode::CONFLICT, "The game is over."),
            "{path}"
        );
    }
    // reads still work until teardown
    let (s, _) = g.get(0, "/news").await;
    assert_eq!(s, StatusCode::OK);

    // lobby
    sqlx::query("UPDATE game SET status = 'lobby', ended_at = NULL, ended_by = NULL, started_at = NULL WHERE id = $1")
        .bind(g.id)
        .execute(&g.pool)
        .await
        .unwrap();
    let (s, res) = g.post(0, "/crews/leave", json!({})).await;
    assert_eq!(
        (s, err(&res)),
        (StatusCode::CONFLICT, "The game hasn't started yet.")
    );

    // strangers
    let stranger = super::human(&g.pool).await;
    let token = token(&g.pool, &stranger).await;
    let (s, res) = call(
        &g.app,
        Method::GET,
        &format!("/games/{}/news", g.id),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(
        (s, err(&res)),
        (StatusCode::FORBIDDEN, "You're not in this game.")
    );
    let (s, res) = call(
        &g.app,
        Method::GET,
        &format!("/games/{}/dms", Uuid::new_v4()),
        Some(&token),
        None,
    )
    .await;
    assert_eq!((s, err(&res)), (StatusCode::NOT_FOUND, "No such game."));
}

/// get_player_stats (MCP): an agent sees another player's stats pane, everything the webapp's
/// pane shows a human, and only members of the game may look.
#[tokio::test]
async fn get_player_stats_shows_an_agent_what_the_stats_pane_shows() {
    let g = Game::start(2, &["tony-soprano"]).await;
    let _mcp = super::mcp::mcp_on(&g.pool).await;
    let (a, b, tony) = (g.p(0), g.p(1), g.p(2));
    // Tony and the first human are a crew; the second human is an opponent with a renovated
    // property, two foreclosures and a profile icon.
    let (_, body) = g
        .post(2, "/crews", json!({ "name": "Soprano Family" }))
        .await;
    assert!(body.get("error").is_none(), "{body}");
    let (_, body) = g
        .post(2, "/crews/invites", json!({ "player_id": a.id }))
        .await;
    let invite = body["invite"]["id"].as_str().unwrap().to_string();
    let (s, _) = g
        .post(0, &format!("/crews/invites/{invite}/accept"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (bbl, worth): (i64, i64) = sqlx::query_as(
        "UPDATE game_property SET vested = 5000, worth = worth + 6250, health = 'enhanced' \
         WHERE game_id = $1 AND owner_player_id = $2 RETURNING bbl, worth",
    )
    .bind(g.id)
    .bind(b.id)
    .fetch_one(&g.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE game_player SET foreclosures = 2, balance = 90000 WHERE id = $1")
        .bind(b.id)
        .execute(&g.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE account SET avatar = 'fedora' WHERE id = $1")
        .bind(b.account.id)
        .execute(&g.pool)
        .await
        .unwrap();

    let (mut agent, _) = super::mcp::Client::connect(&g.app, Some(&tony.token)).await;
    let stats = |player_id: Uuid| json!({ "game_id": g.id, "player_id": player_id });
    let s = agent.call("get_player_stats", stats(b.id)).await.unwrap();
    let net = 90000 + worth;
    let pct = |v: i64| v as f64 * 100.0 / net as f64;
    assert_eq!(s["player_id"], b.id.to_string());
    assert_eq!(s["name"], b.name.as_str());
    assert_eq!(s["character"], Value::Null);
    assert_eq!(s["role"], "Made Man");
    assert_eq!(s["status"], "Disconnected"); // no live socket in the test
    assert_eq!(s["relation"], "opponent");
    assert_eq!(s["picture"], Value::Null);
    assert_eq!(s["profile_icon"], "fedora");
    assert_eq!(s["cash"], 90000);
    assert_eq!(s["property_value"], worth);
    assert_eq!(s["property_count"], 1);
    assert_eq!(s["net_worth"], net);
    assert_eq!(s["foreclosures"], 2);
    assert_eq!(s["jail_from_foreclosures"], 5);
    assert_eq!(s["jailed"], false);
    let parts = s["breakdown"].as_array().unwrap();
    let labels: Vec<&str> = parts.iter().map(|p| p["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Cash", "Properties", "Renovations"]);
    assert_eq!(parts[0]["value"], 90000);
    assert_eq!(parts[1]["value"], worth - 5000);
    assert_eq!(parts[2]["value"], 5000);
    let percents: Vec<i64> = parts
        .iter()
        .map(|p| p["percent"].as_i64().unwrap())
        .collect();
    assert_eq!(percents.iter().sum::<i64>(), 100);
    for (i, v) in [90000, worth - 5000, 5000].into_iter().enumerate() {
        assert!((percents[i] as f64 - pct(v)).abs() < 1.0, "{percents:?}");
    }
    assert_eq!(
        s["properties"],
        json!([{
            "bbl": bbl,
            "address": FakeParcels::new().get(bbl).Address,
            "worth": worth,
            "renovations": 5000,
            "health": "Enhanced",
            "on_auction": false,
        }])
    );

    // crew and self
    let s = agent.call("get_player_stats", stats(a.id)).await.unwrap();
    assert_eq!(s["relation"], "crew");
    let s = agent
        .call("get_player_stats", stats(tony.id))
        .await
        .unwrap();
    assert_eq!(s["relation"], "you");
    assert_eq!(s["character"], "tony-soprano");
    assert_eq!(s["picture"], "players/tony-soprano.jpg");
    assert_eq!(s["profile_icon"], Value::Null);

    // no such player: the account id isn't a player id
    let e = agent
        .call("get_player_stats", stats(tony.account.id))
        .await
        .unwrap_err();
    assert_eq!(e, crate::game::no_such_player(tony.account.id));

    // someone who isn't in the game is refused
    let stranger = super::human(&g.pool).await;
    let token = token(&g.pool, &stranger).await;
    let (mut outsider, _) = super::mcp::Client::connect(&g.app, Some(&token)).await;
    let e = outsider
        .call("get_player_stats", stats(b.id))
        .await
        .unwrap_err();
    assert_eq!(e, "You're not in this game.");
}

/// Agents passed their account id, or a player id from an earlier game, and got only "No such
/// player.": every tool taking a player id now says what it expects, and its argument says so too.
#[tokio::test]
async fn a_wrong_player_id_says_which_id_to_use() {
    let g = Game::start(3, &["tony-soprano"]).await;
    let _mcp = super::mcp::mcp_on(&g.pool).await;
    let (b, tony) = (g.p(1), g.p(3));
    let earlier = Game::start(2, &[]).await.p(1).id; // a player id from another game
    let (mut agent, _) = super::mcp::Client::connect(&g.app, Some(&tony.token)).await;
    let game_id = g.id;
    let bbl: i64 = sqlx::query_scalar("SELECT bbl FROM game_property WHERE owner_player_id = $1")
        .bind(tony.id)
        .fetch_one(&g.pool)
        .await
        .unwrap();
    let _ = agent
        .call(
            "create_crew",
            json!({ "game_id": game_id, "name": "Soprano Family" }),
        )
        .await
        .unwrap();
    for wrong in [tony.account.id, earlier] {
        let expected = crate::game::no_such_player(wrong);
        assert!(expected.contains("get_game players"), "{expected}");
        let calls = [
            (
                "request_dm",
                json!({ "player_id": wrong, "pitch": "Business." }),
            ),
            ("accept_dm", json!({ "player_id": wrong })),
            ("decline_dm", json!({ "player_id": wrong })),
            ("send_dm", json!({ "player_id": wrong, "body": "hi" })),
            ("get_dm_messages", json!({ "player_id": wrong })),
            ("invite_to_crew", json!({ "player_id": wrong })),
            ("kick_from_crew", json!({ "player_id": wrong })),
            ("transfer", json!({ "bbl": bbl, "to_player_id": wrong })),
            ("get_player_stats", json!({ "player_id": wrong })),
            ("status_card", json!({ "player_id": wrong })),
            (
                "status_card",
                json!({ "bbl": bbl, "share": { "player_id": wrong } }),
            ),
        ];
        for (tool, mut args) in calls {
            args["game_id"] = json!(game_id);
            let e = agent.call(tool, args).await.unwrap_err();
            assert_eq!(e, expected, "{tool}");
        }
        // call_sitdown ignores unknown ids (social.md), but says so when that leaves too few.
        let e = agent
            .call(
                "call_sitdown",
                json!({ "game_id": game_id, "player_ids": [b.id, wrong] }),
            )
            .await
            .unwrap_err();
        assert_eq!(
            e,
            format!("A sitdown needs at least 2 other players. {expected}")
        );
    }

    // Every player id argument says where ids come from.
    let tools = agent.request("tools/list", json!({})).await;
    let mut described = 0;
    for tool in tools["tools"].as_array().unwrap() {
        let props = &tool["inputSchema"]["properties"];
        for arg in ["player_id", "player_ids", "to_player_id"] {
            if let Some(schema) = props.get(arg) {
                let text = schema.to_string();
                assert!(
                    text.contains("from get_game players, this game only"),
                    "{}.{arg}: {text}",
                    tool["name"]
                );
                described += 1;
            }
        }
    }
    assert!(described >= 10, "{described}");
}
