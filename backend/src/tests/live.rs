//! Realtime (tasks/contracts/realtime.md): the WebSocket against a real server on a local port,
//! the LISTEN/NOTIFY wake-up of `wait_for_events`, presence and retention.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use futures_util::StreamExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::game::{self, Action, events, presence};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{human, listings, lobby, player_id, test_pool, token};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The app on 127.0.0.1:<any port>, with the event listener running.
async fn serve() -> (SocketAddr, PgPool, Arc<FakeParcels>) {
    let pool = test_pool().await;
    events::start_listener(&std::env::var("TEST_DATABASE_URL").unwrap());
    let fake = Arc::new(FakeParcels::new());
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, pool, fake)
}

async fn insert_event(
    pool: &PgPool,
    game_id: Uuid,
    kind: &str,
    payload: Value,
    audience: Option<Vec<Uuid>>,
) -> i64 {
    sqlx::query_scalar("INSERT INTO game_event (game_id, type, payload, audience) VALUES ($1, $2, $3, $4) RETURNING id")
        .bind(game_id)
        .bind(kind)
        .bind(payload)
        .bind(audience)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Waits until the listener is LISTENing (a fresh process starts it on first use), so timings
/// measure delivery, not start-up.
async fn listener_ready(pool: &PgPool, game_id: Uuid) {
    for _ in 0..20 {
        let mut hub = events::hub().subscribe();
        let id = insert_event(pool, game_id, "news", json!({ "warmup": true }), None).await;
        let heard = tokio::time::timeout(Duration::from_millis(500), async {
            while let Ok(event) = hub.recv().await {
                if event.id == id {
                    return;
                }
            }
        })
        .await;
        if heard.is_ok() {
            return;
        }
    }
    panic!("the event listener never started");
}

async fn connect(addr: SocketAddr, game_id: Uuid, token: &str, after: Option<i64>) -> Ws {
    let after = after.map(|a| format!("&after={a}")).unwrap_or_default();
    connect_async(format!(
        "ws://{addr}/games/{game_id}/live?token={token}{after}"
    ))
    .await
    .unwrap()
    .0
}

/// The next JSON frame (pings skipped), or None when the socket closes.
async fn next_frame(ws: &mut Ws) -> Option<Value> {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("a frame within 5 s");
        match message? {
            Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => continue,
        }
    }
}

/// Frames up to and including the first that matches.
async fn read_until(ws: &mut Ws, matches: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut frames = Vec::new();
    loop {
        let frame = next_frame(ws).await.expect("the socket closed early");
        let done = matches(&frame);
        frames.push(frame);
        if done {
            return frames;
        }
    }
}

/// The close code the server ends the socket with.
async fn close_code(ws: &mut Ws) -> u16 {
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("a close within 5 s")
        {
            Some(Ok(Message::Close(Some(frame)))) => return frame.code.into(),
            Some(Ok(Message::Close(None))) | None | Some(Err(_)) => return 0,
            Some(Ok(_)) => continue,
        }
    }
}

fn is_ready(frame: &Value) -> bool {
    frame["type"] == "ready"
}

#[tokio::test]
async fn two_sockets_see_a_buy_live_and_private_events_stay_private() {
    let (addr, pool, fake) = serve().await;
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    let [a, b, c] = [&accounts[0], &accounts[1], &accounts[2]];
    game::start_game(&pool, fake.as_ref(), a, game_id)
        .await
        .unwrap();
    listener_ready(&pool, game_id).await;

    let after = game::snapshot(&pool, b, game_id, Utc::now())
        .await
        .unwrap()
        .last_event_id;
    let mut ws_b = connect(addr, game_id, &token(&pool, b).await, Some(after)).await;
    let mut ws_c = connect(addr, game_id, &token(&pool, c).await, Some(after)).await;
    read_until(&mut ws_b, is_ready).await;
    read_until(&mut ws_c, is_ready).await;

    // A buys: B sees it live.
    let bbl = listings(&pool, game_id).await[0];
    let started = Instant::now();
    game::act(
        &pool,
        fake.as_ref(),
        a,
        game_id,
        bbl,
        Action::Buy,
        Utc::now(),
    )
    .await
    .unwrap();
    let frames = read_until(&mut ws_b, |f| {
        f["type"] == "property" && f["payload"]["bbl"] == bbl
    })
    .await;
    let latency = started.elapsed();
    println!("action → WebSocket frame: {latency:?}");
    assert!(latency < Duration::from_millis(500), "{latency:?}");
    let frame = frames.last().unwrap();
    assert!(
        frame["id"].as_i64().unwrap() > after && frame["created_at"].is_string(),
        "{frame}"
    );

    // A private event for A and B never reaches C.
    let (pa, pb) = (
        player_id(&pool, game_id, a).await,
        player_id(&pool, game_id, b).await,
    );
    insert_event(
        &pool,
        game_id,
        "chat",
        json!({ "secret": true }),
        Some(vec![pa, pb]),
    )
    .await;
    let marker = insert_event(&pool, game_id, "news", json!({ "marker": true }), None).await;
    let to_b = read_until(&mut ws_b, |f| f["id"] == marker).await;
    assert!(
        to_b.iter().any(|f| f["payload"]["secret"] == true),
        "B is in the audience"
    );
    let to_c = read_until(&mut ws_c, |f| f["id"] == marker).await;
    assert!(
        to_c.iter().all(|f| f["payload"]["secret"] != true),
        "C isn't: {to_c:?}"
    );
}

#[tokio::test]
async fn a_reconnect_replays_what_was_missed_then_streams() {
    let (addr, pool, fake) = serve().await;
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    let [a, b] = [&accounts[0], &accounts[1]];
    game::start_game(&pool, fake.as_ref(), a, game_id)
        .await
        .unwrap();
    listener_ready(&pool, game_id).await;
    let token_b = token(&pool, b).await;

    // B was away while A bought (and got a private event of A's own).
    let after = game::snapshot(&pool, b, game_id, Utc::now())
        .await
        .unwrap()
        .last_event_id;
    let bbl = listings(&pool, game_id).await[0];
    game::act(
        &pool,
        fake.as_ref(),
        a,
        game_id,
        bbl,
        Action::Buy,
        Utc::now(),
    )
    .await
    .unwrap();
    let pa = player_id(&pool, game_id, a).await;
    insert_event(
        &pool,
        game_id,
        "chat",
        json!({ "only_a": true }),
        Some(vec![pa]),
    )
    .await;

    let mut ws = connect(addr, game_id, &token_b, Some(after)).await;
    let frames = read_until(&mut ws, is_ready).await;
    let (replayed, ready) = frames.split_at(frames.len() - 1);
    assert!(
        replayed
            .iter()
            .any(|f| f["type"] == "property" && f["payload"]["bbl"] == bbl),
        "{replayed:?}"
    );
    assert!(replayed.iter().all(|f| f["payload"]["only_a"] != true));
    let ids: Vec<i64> = replayed.iter().map(|f| f["id"].as_i64().unwrap()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "oldest first");
    assert_eq!(ready[0]["id"], Value::Null);
    assert_eq!(ready[0]["payload"]["last_event_id"], *ids.last().unwrap());
    // …then live.
    let live = insert_event(&pool, game_id, "news", json!({ "live": true }), None).await;
    read_until(&mut ws, |f| f["id"] == live).await;

    // No `after`: no replay, straight to ready.
    let mut fresh = connect(addr, game_id, &token_b, None).await;
    let first = next_frame(&mut fresh).await.unwrap();
    assert_eq!(
        (
            first["type"].as_str(),
            first["payload"]["last_event_id"].as_i64()
        ),
        (Some("ready"), Some(0))
    );

    // Refusals are close frames.
    let mut bad = connect(addr, game_id, "not-a-token", None).await;
    assert_eq!(close_code(&mut bad).await, 4401);
    let outsider = token(&pool, &human(&pool).await).await;
    let mut stranger = connect(addr, game_id, &outsider, None).await;
    assert_eq!(close_code(&mut stranger).await, 4403);
    let mut nowhere = connect(addr, Uuid::new_v4(), &token_b, None).await;
    assert_eq!(close_code(&mut nowhere).await, 4404);
}

/// `wait_for_events` wakes on the listener's push, not its 5 s safety re-check. Typically ~10 ms; the bound is
/// 1 s because a busy CI runner (every test in parallel on 4 vCPUs) has taken 350 ms.
#[tokio::test]
async fn wait_for_events_wakes_on_the_push() {
    let pool = test_pool().await;
    events::start_listener(&std::env::var("TEST_DATABASE_URL").unwrap());
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    listener_ready(&pool, game_id).await;
    let after = events::last_event_id(&pool, game_id).await.unwrap();

    let waiter = {
        let pool = pool.clone();
        let account = accounts.into_iter().next().unwrap();
        tokio::spawn(async move {
            let found = events::wait(
                &pool,
                &account,
                game_id,
                Some(after),
                Duration::from_secs(10),
                events::Wanted::AllBut(&[]),
            )
            .await
            .unwrap();
            (found, Instant::now())
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await; // it's waiting now
    let committed = Instant::now();
    let id = insert_event(&pool, game_id, "news", json!({ "wake": true }), None).await;
    let (found, returned) = waiter.await.unwrap();
    let latency = returned - committed;
    println!("commit → wait_for_events return: {latency:?}");
    assert!(latency < Duration::from_secs(1), "{latency:?}");
    assert_eq!((found.events.last().unwrap().id, found.last_id), (id, id));
}

/// Online while a socket is open (and for the grace period after); then a public `presence` event.
#[tokio::test]
async fn presence_follows_the_socket() {
    let (addr, pool, fake) = serve().await;
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    let [a, b] = [&accounts[0], &accounts[1]];
    listener_ready(&pool, game_id).await;
    let pb = player_id(&pool, game_id, b).await;
    let online = |pool: PgPool| async move {
        let snapshot = game::snapshot(&pool, a, game_id, Utc::now()).await.unwrap();
        let view = snapshot.players.into_iter().find(|p| p.id == pb).unwrap();
        (view.online, view.kind)
    };
    assert_eq!(online(pool.clone()).await, (false, "human".to_owned()));

    let mut ws = connect(addr, game_id, &token(&pool, b).await, None).await;
    read_until(&mut ws, |f| {
        f["type"] == "presence" && f["payload"]["player_id"] == pb.to_string()
    })
    .await;
    assert!(online(pool.clone()).await.0);

    ws.close(None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    presence::sweep(
        &pool,
        Instant::now() + Duration::from_secs(5),
        Some(game_id),
    )
    .await;
    assert!(
        online(pool.clone()).await.0,
        "still online during the grace period"
    );
    presence::sweep(
        &pool,
        Instant::now() + presence::SOCKET_GRACE + Duration::from_secs(1),
        Some(game_id),
    )
    .await;
    assert!(!online(pool.clone()).await.0);
    let announced: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM game_event WHERE game_id = $1 AND type = 'presence' ORDER BY id",
    )
    .bind(game_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected = [
        json!({ "player_id": pb, "online": true }),
        json!({ "player_id": pb, "online": false }),
    ];
    assert_eq!(announced, expected);
}

#[tokio::test]
async fn events_older_than_an_hour_are_pruned() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, _) = lobby(&pool, &fake, 1).await;
    let old: i64 = sqlx::query_scalar(
        "INSERT INTO game_event (game_id, type, at) VALUES ($1, 'news', now() - interval '61 minutes') RETURNING id",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let recent = insert_event(&pool, game_id, "news", json!({}), None).await;
    events::prune(&pool, Utc::now()).await.unwrap();
    let left: Vec<i64> = sqlx::query_scalar("SELECT id FROM game_event WHERE id = ANY($1)")
        .bind(vec![old, recent])
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, [recent]);
}

/// This game's events after `after`, as (type, payload).
async fn events_after(pool: &PgPool, game_id: Uuid, after: i64) -> Vec<(String, Value)> {
    sqlx::query_as(
        "SELECT type, payload FROM game_event WHERE game_id = $1 AND id > $2 ORDER BY id",
    )
    .bind(game_id)
    .bind(after)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// An agent saw the same `property` + `player` pair for one BBL ~20 times in a row. The background
/// loops only emit when something changed (re-running a tick with nothing due adds nothing, and a
/// market refresh that changes nothing is silent), and one action is one pair: identical-looking
/// pairs are distinct changes (here: three invests, each with its own ledger row and new worth).
#[tokio::test]
async fn events_come_only_from_changes() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let me = player_id(&pool, game_id, &accounts[0]).await;
    let started: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    // Income, penalties, the debt/game-over check: each due tick once, then nothing on re-runs.
    let mut after = events::last_event_id(&pool, game_id).await.unwrap();
    for k in 1..=3 {
        let now = started + game::rules::INCOME_INTERVAL * k + chrono::Duration::seconds(1);
        for _ in 0..3 {
            game::income::pay_game(&pool, game_id, now).await.unwrap();
            game::penalties::charge_game(&pool, game_id, now)
                .await
                .unwrap();
            game::game_over::check_game(&pool, game_id, now)
                .await
                .unwrap();
            presence::sweep(&pool, Instant::now(), Some(game_id)).await;
        }
        let new = events_after(&pool, game_id, after).await;
        let player: Vec<&Value> = new
            .iter()
            .filter(|(kind, _)| kind == "player")
            .map(|(_, p)| p)
            .collect();
        assert_eq!(player.len(), 1, "one income event per tick: {new:?}");
        assert_eq!(player[0]["income"]["tick"], k, "{new:?}");
        assert!(new.iter().all(|(kind, _)| kind != "property"), "{new:?}");
        after = events::last_event_id(&pool, game_id).await.unwrap();
    }

    // A full market whose listings can't be taken off (all on auction): nothing changes, no event.
    let listed = listings(&pool, game_id).await.len() as i64;
    sqlx::query(
        "INSERT INTO game_property (game_id, bbl, worth, listed_at) \
         SELECT $1, $2 - n, 1000, now() FROM generate_series(1, $3) n",
    )
    .bind(game_id)
    .bind(crate::parcel_api::fake::FIRST_BBL) // below the fake grid: never one of the game's own
    .bind(30 - listed)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE game_property SET on_auction = true WHERE game_id = $1 AND owner_player_id IS NULL",
    )
    .bind(game_id)
    .execute(&pool)
    .await
    .unwrap();
    let refresh = game::market::refresh_game(&pool, &fake, game_id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        refresh.added.is_empty() && refresh.removed.is_empty(),
        "{refresh:?}"
    );
    let new = events_after(&pool, game_id, after).await;
    assert!(new.is_empty(), "a refresh that changed nothing: {new:?}");

    // Three invests in one property: three identical-looking pairs, three real changes.
    let home: i64 = sqlx::query_scalar("SELECT bbl FROM game_property WHERE owner_player_id = $1")
        .bind(me)
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut worths = Vec::new();
    for _ in 0..3 {
        let done = game::act(
            &pool,
            &fake,
            &accounts[0],
            game_id,
            home,
            Action::Invest,
            Utc::now(),
        )
        .await
        .unwrap();
        worths.push(done.property.worth);
    }
    let new = events_after(&pool, game_id, after).await;
    let pairs: Vec<&(String, Value)> = new
        .iter()
        .filter(|(kind, _)| kind == "property" || kind == "player")
        .collect();
    assert_eq!(pairs.len(), 6, "{new:?}");
    assert!(pairs.chunks(2).all(|pair| *pair == pairs[..2]), "{pairs:?}");
    assert!(worths.windows(2).all(|w| w[0] < w[1]), "{worths:?}");
    let invests: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_entry WHERE player_id = $1 AND reason = 'invest'",
    )
    .bind(me)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(invests, 3);
}

/// wait_for_events (MCP) skips presence by default and filters by `types`; `last_id` covers what it
/// skipped (nothing is returned twice, nothing returned is lost), and game_over always comes through.
#[tokio::test]
async fn wait_for_events_skips_presence_and_filters_by_type() {
    let pool = test_pool().await;
    let _mcp = super::mcp::mcp_on(&pool).await;
    let fake = Arc::new(FakeParcels::new());
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake,
        guard: crate::limits::Guard::off(),
    });
    let (mut agent, _) =
        super::mcp::Client::connect(&app, Some(&token(&pool, &accounts[0]).await)).await;
    // The first call announces this agent online (a presence event): get that out of the way.
    agent
        .call("get_game", json!({ "game_id": game_id }))
        .await
        .unwrap();
    let after = events::last_event_id(&pool, game_id).await.unwrap();
    let wait = |after: i64, types: Option<Value>| {
        let mut args = json!({ "game_id": game_id, "after_id": after, "timeout_seconds": 0 });
        if let Some(types) = types {
            args["types"] = types;
        }
        args
    };
    let ids = |found: &Value| -> Vec<i64> {
        found["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_i64().unwrap())
            .collect()
    };

    // Only presence since `after`: nothing returned, but last_id moves past it.
    let online = insert_event(&pool, game_id, "presence", json!({ "online": true }), None).await;
    let found = agent
        .call("wait_for_events", wait(after, None))
        .await
        .unwrap();
    assert_eq!(
        (ids(&found), found["last_id"].as_i64()),
        (vec![], Some(online))
    );

    // Default: everything but presence, oldest first.
    let news = insert_event(&pool, game_id, "news", json!({ "n": 1 }), None).await;
    let offline = insert_event(&pool, game_id, "presence", json!({ "online": false }), None).await;
    let bid = insert_event(&pool, game_id, "bid", json!({ "amount": 5 }), None).await;
    let found = agent
        .call("wait_for_events", wait(after, None))
        .await
        .unwrap();
    assert_eq!(
        (ids(&found), found["last_id"].as_i64()),
        (vec![news, bid], Some(bid))
    );
    assert!(offline < bid);

    // Asking for presence by name returns it; `types` narrows the rest.
    let found = agent
        .call("wait_for_events", wait(after, Some(json!(["presence"]))))
        .await
        .unwrap();
    assert_eq!(ids(&found), vec![online, offline]);
    assert_eq!(
        found["last_id"], bid,
        "the skipped news and bid are covered too"
    );
    let found = agent
        .call("wait_for_events", wait(after, Some(json!(["bid"]))))
        .await
        .unwrap();
    assert_eq!(
        (ids(&found), found["last_id"].as_i64()),
        (vec![bid], Some(bid))
    );
    // [] is the default.
    let found = agent
        .call("wait_for_events", wait(after, Some(json!([]))))
        .await
        .unwrap();
    assert_eq!(ids(&found), vec![news, bid]);

    // game_over always comes through a filter.
    let over = insert_event(&pool, game_id, "game_over", json!({}), None).await;
    let found = agent
        .call("wait_for_events", wait(bid, Some(json!(["bid"]))))
        .await
        .unwrap();
    assert_eq!(
        (ids(&found), found["last_id"].as_i64()),
        (vec![over], Some(over))
    );
}

/// A waiting agent isn't woken by presence: it sleeps through it and returns on the next real event.
#[tokio::test]
async fn presence_does_not_wake_a_default_wait() {
    let pool = test_pool().await;
    events::start_listener(&std::env::var("TEST_DATABASE_URL").unwrap());
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    listener_ready(&pool, game_id).await;
    let after = events::last_event_id(&pool, game_id).await.unwrap();
    let waiter = {
        let pool = pool.clone();
        let account = accounts.into_iter().next().unwrap();
        tokio::spawn(async move {
            events::wait(
                &pool,
                &account,
                game_id,
                Some(after),
                Duration::from_secs(10),
                events::Wanted::AllBut(&["presence"]),
            )
            .await
            .unwrap()
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let presence = insert_event(&pool, game_id, "presence", json!({ "online": true }), None).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!waiter.is_finished(), "woken by presence");
    let news = insert_event(&pool, game_id, "news", json!({ "real": true }), None).await;
    let found = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("woken by the news")
        .unwrap();
    let ids: Vec<i64> = found.events.iter().map(|e| e.id).collect();
    assert_eq!((ids, found.last_id), (vec![news], news));
    assert!(presence < news);
}

/// Parcels in events: the WebSocket sends them whole (the map draws the outlines); MCP's
/// wait_for_events leaves the outline out and keeps the rest (address, position, values).
#[tokio::test]
async fn mcp_events_carry_parcels_without_outlines_the_websocket_keeps_them() {
    let (addr, pool, fake) = serve().await;
    let _mcp = super::mcp::mcp_on(&pool).await;
    let app = super::mcp::app(&pool);
    let (mut agent, _) = super::mcp::Client::connect(&app, None).await;
    agent
        .call("register_agent", json!({ "profile_id": "tony-soprano" }))
        .await
        .unwrap();
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, game::NewGame::default())
        .await
        .unwrap();
    game::join_game(&pool, fake.as_ref(), &host, game.id)
        .await
        .unwrap();
    agent
        .call("join_game", json!({ "game_id": game.id }))
        .await
        .unwrap();
    game::start_game(&pool, fake.as_ref(), &host, game.id)
        .await
        .unwrap(); // the first market refresh: a `property` event with the listings' parcels

    let has_parcels =
        |payload: &Value| payload["parcels"].as_array().is_some_and(|p| !p.is_empty());
    let mut ws = connect(addr, game.id, &token(&pool, &host).await, Some(0)).await;
    let frames = read_until(&mut ws, |f| {
        f["type"] == "property" && f["payload"].get("market").is_some()
    })
    .await;
    let with_parcels: Vec<&Value> = frames
        .iter()
        .map(|f| &f["payload"])
        .filter(|p| has_parcels(p))
        .collect();
    assert!(with_parcels.len() >= 2, "a join and the market: {frames:?}");
    for payload in &with_parcels {
        for parcel in payload["parcels"].as_array().unwrap() {
            assert!(
                parcel["points"].is_array() && parcel["parts"].is_array(),
                "{parcel}"
            );
        }
    }

    let feed = agent
        .call(
            "wait_for_events",
            json!({ "game_id": game.id, "after_id": 0, "timeout_seconds": 1 }),
        )
        .await
        .unwrap();
    let payloads: Vec<&Value> = feed["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["payload"])
        .filter(|p| has_parcels(p))
        .collect();
    assert!(payloads.len() >= 2, "a join and the market: {feed}");
    for payload in payloads {
        for parcel in payload["parcels"].as_array().unwrap() {
            assert!(
                parcel.get("points").is_none() && parcel.get("parts").is_none(),
                "{parcel}"
            );
            for kept in [
                "BBL",
                "Address",
                "Borough",
                "ZipCode",
                "Latitude",
                "Longitude",
                "curmkttot",
                "AssessTot",
            ] {
                assert!(parcel.get(kept).is_some(), "{kept} kept: {parcel}");
            }
        }
    }
}

/// A cancelled lobby: members connected to it get `lobby_closed` (with the note for the menu),
/// then the socket closes with 4404 (the game is gone).
#[tokio::test]
async fn cancelling_a_lobby_tells_connected_members_then_closes_their_sockets() {
    let (addr, pool, fake) = serve().await;
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    listener_ready(&pool, game_id).await;
    let member = token(&pool, &accounts[1]).await;
    let mut ws = connect(addr, game_id, &member, None).await;
    read_until(&mut ws, |f| f["type"] == "ready").await;

    let message = crate::game::game_over::close_lobby(
        &pool,
        fake.as_ref(),
        game_id,
        Some(&accounts[0]),
        crate::game::game_over::LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(message, "The host cancelled the lobby.");
    let closed = read_until(&mut ws, |f| f["type"] == "lobby_closed").await;
    let frame = closed.last().unwrap();
    assert_eq!(frame["payload"]["reason"], "cancelled");
    assert_eq!(frame["payload"]["message"], "The host cancelled the lobby.");
    assert!(frame["id"].as_i64().unwrap() > 0);
    let close = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(frame))) => return frame.map(|f| u16::from(f.code)),
                Some(Ok(_)) => continue,
                _ => return None,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(close, Some(4404));
}
