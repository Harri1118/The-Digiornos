//! Built-in bots (bots/): the host adds and removes them in the lobby (REST + MCP); the loop plays
//! them through the normal rules with a controlled clock and scripted rolls; they leave with the
//! game; a tick's database load.

use std::collections::{HashMap, HashSet};

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::bots::lines::{BOTS, DM_REPLIES, PITCHES, SITDOWN_REPLIES};
use crate::bots::play::{self, Clocks, Report};
use crate::bots::{self, Difficulty};
use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::game::{self, NewGame, game_over};
use crate::parcel_api::fake::FakeParcels;
use crate::social::{MessageKind, dms, sitdowns};
use crate::tests::logging::Captured;
use crate::tests::mcp::{Client, mcp_on};
use crate::tests::{
    assert_ledger_matches, call, human, lobby, player_id, test_app, test_pool, token,
    unique_username,
};

/// A deterministic [0, 1) sequence (an LCG): the same rolls every run.
fn seeded(seed: u64) -> impl FnMut() -> f64 + Send {
    let mut x = seed;
    move || {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A lobby of `humans` humans (the first hosts) plus `count` bots, started.
async fn bot_game(
    pool: &PgPool,
    fake: &FakeParcels,
    humans: usize,
    count: i64,
    difficulty: Difficulty,
) -> (Uuid, Vec<Account>, Vec<Player>, DateTime<Utc>) {
    let (game_id, accounts) = lobby(pool, fake, humans).await;
    let added = bots::add(pool, fake, &accounts[0], game_id, count, difficulty)
        .await
        .unwrap();
    game::start_game(pool, fake, &accounts[0], game_id)
        .await
        .unwrap();
    (
        game_id,
        accounts,
        added.players,
        started_at(pool, game_id).await,
    )
}

async fn started_at(pool: &PgPool, game_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// One tick of this game only (the test database holds other tests' games).
async fn tick(
    pool: &PgPool,
    fake: &FakeParcels,
    game_id: Uuid,
    now: DateTime<Utc>,
    clocks: &mut Clocks,
    rng: &mut (dyn FnMut() -> f64 + Send),
) -> Report {
    play::tick(pool, fake, now, Some(&[game_id]), clocks, rng)
        .await
        .unwrap()
}

async fn balance(pool: &PgPool, player: Uuid) -> i64 {
    sqlx::query_scalar("SELECT balance FROM game_player WHERE id = $1")
        .bind(player)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_host_adds_and_removes_bots_in_the_lobby_only() {
    let pool = test_pool().await;
    let app = test_app().await;
    let (host, guest) = (human(&pool).await, human(&pool).await);
    let (ht, gt) = (token(&pool, &host).await, token(&pool, &guest).await);
    let (status, game) = call(&app, Method::POST, "/games", Some(&ht), Some(json!({}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = game["id"].as_str().unwrap().to_owned();
    for t in [&ht, &gt] {
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/games/{id}/join"),
            Some(t),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let bots_uri = format!("/games/{id}/bots");
    let add = |t: &str, body: Value| {
        let (app, uri, t) = (app.clone(), bots_uri.clone(), t.to_owned());
        async move { call(&app, Method::POST, &uri, Some(&t), Some(body)).await }
    };

    let (status, body) = add(&gt, json!({ "count": 2 })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "Only the host can add bots.");
    for count in [0, 9] {
        let (status, body) = add(&ht, json!({ "count": count })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "Add between 1 and 8 bots.");
    }
    let (status, _) = add(&ht, json!({ "count": 1, "difficulty": "insane" })).await;
    assert!(status.is_client_error());

    let (status, body) = add(&ht, json!({ "count": 3, "difficulty": "hard" })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["message"].as_str().unwrap().ends_with("(hard)."),
        "{body}"
    );
    assert_eq!(body["players"].as_array().unwrap().len(), 3);
    // No body field: one normal bot.
    let (status, body) = add(&ht, json!({})).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(body["message"].as_str().unwrap().ends_with("(normal)."));

    // In the snapshot: kind "bot", always online, distinct names and pictures from the bot list,
    // the starting cash and one starting property each.
    let (_, snap) = call(&app, Method::GET, &format!("/games/{id}"), Some(&ht), None).await;
    let bots: Vec<&Value> = snap["players"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "bot")
        .collect();
    assert_eq!(bots.len(), 4);
    let names: HashSet<&str> = bots.iter().map(|p| p["name"].as_str().unwrap()).collect();
    let icons: HashSet<&str> = bots.iter().map(|p| p["avatar"].as_str().unwrap()).collect();
    assert_eq!((names.len(), icons.len()), (4, 4));
    for bot in &bots {
        let name = bot["name"].as_str().unwrap();
        let icon = bot["avatar"].as_str().unwrap();
        assert!(BOTS.contains(&(name, icon)), "{name} / {icon}");
        assert_eq!(bot["online"], true);
        assert_eq!(bot["character"], Value::Null);
        assert_eq!(bot["balance"], 100_000);
        let owned = snap["properties"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["owner_player_id"] == bot["id"])
            .count();
        assert_eq!(owned, 1);
    }
    let difficulties: Vec<String> =
        sqlx::query_scalar("SELECT difficulty FROM game_bot WHERE game_id = $1::uuid ORDER BY 1")
            .bind(&id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(difficulties, ["hard", "hard", "hard", "normal"]);

    // At most 8 per game.
    let (status, body) = add(&ht, json!({ "count": 5 })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "A game can have at most 8 bots (4 already in)."
    );

    // Bots never log in, even with their (random, never shown) password.
    let bot_id: Uuid = bots[0]["id"].as_str().unwrap().parse().unwrap();
    let (account_id, username, password): (Uuid, String, String) = sqlx::query_as(
        "SELECT a.id, a.username, a.password FROM game_player gp JOIN account a ON a.id = gp.account_id WHERE gp.id = $1",
    )
    .bind(bot_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let err = crate::auth::login(&pool, &username, &password)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::UNAUTHORIZED);

    // Removing: the host only, a bot only; its property and account go with it.
    let remove = |t: &str, player: String| {
        let (app, uri, t) = (app.clone(), format!("{bots_uri}/{player}"), t.to_owned());
        async move { call(&app, Method::DELETE, &uri, Some(&t), None).await }
    };
    let (status, _) = remove(&gt, bot_id.to_string()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let host_player = snap["me"].as_str().unwrap().to_owned();
    let (status, _) = remove(&ht, host_player).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = remove(&ht, bot_id.to_string()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"], format!("Removed {username}."));
    let (left, accounts): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM game_property WHERE owner_player_id = $1), \
                (SELECT count(*) FROM account WHERE id = $2)",
    )
    .bind(bot_id)
    .bind(account_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((left, accounts), (0, 0));
    let (_, snap) = call(&app, Method::GET, &format!("/games/{id}"), Some(&ht), None).await;
    assert_eq!(snap["players"].as_array().unwrap().len(), 5);

    // Once started: no more adding or removing.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/games/{id}/start"),
        Some(&ht),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = add(&ht, json!({ "count": 1 })).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (
            StatusCode::CONFLICT,
            Some("Bots can only be added in the lobby.")
        )
    );
    let other_bot = bots[1]["id"].as_str().unwrap().to_owned();
    let (status, _) = remove(&ht, other_bot).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn an_agent_host_adds_and_removes_bots_over_mcp() {
    let pool = test_pool().await;
    let _mcp = mcp_on(&pool).await;
    let app = test_app().await;
    let agent = crate::auth::register(
        &pool,
        &unique_username(),
        "pw",
        crate::auth::NewAccount::Agent {
            profile_id: "silvio-dante",
        },
    )
    .await
    .unwrap();
    let game = game::create_game(&pool, &agent, NewGame::default())
        .await
        .unwrap();
    let (mut client, _) = Client::connect(&app, Some(&token(&pool, &agent).await)).await;
    let added = client
        .call(
            "add_bots",
            json!({ "game_id": game.id, "count": 2, "difficulty": "easy" }),
        )
        .await
        .unwrap();
    let players = added["players"].as_array().unwrap();
    assert_eq!(players.len(), 2);
    let removed = client
        .call(
            "remove_bot",
            json!({ "game_id": game.id, "player_id": players[0]["id"] }),
        )
        .await
        .unwrap();
    assert!(removed["message"].as_str().unwrap().starts_with("Removed "));

    // Someone else's lobby: refused like over REST.
    let (theirs, _) = lobby(&pool, &FakeParcels::new(), 1).await;
    let err = client
        .call("add_bots", json!({ "game_id": theirs, "count": 1 }))
        .await
        .unwrap_err();
    assert!(err.contains("Only the host can add bots."), "{err}");
}

/// Eight minutes of a game with three hard bots, in 2-second ticks: they buy, burn, sell and
/// bid, and every move goes through the rules: no bot burns before its insurance wait or twice in
/// one ownership, and none trades twice within the 3-minute cooldown.
#[tokio::test]
async fn bots_play_by_the_rules() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, bots, start) = bot_game(&pool, &fake, 1, 3, Difficulty::Hard).await;
    // A 60 s insurance wait (2 game hours at 30 s), so burns happen inside the game.
    sqlx::query("UPDATE game SET seconds_per_game_hour = 30 WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();
    let wait = Duration::seconds(60);
    let bot_ids: HashSet<Uuid> = bots.iter().map(|p| p.id).collect();
    let human_bbl: i64 = sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(game_id)
    .bind(player_id(&pool, game_id, &accounts[0]).await)
    .fetch_one(&pool)
    .await
    .unwrap();

    let mut clocks = Clocks::default();
    let mut rng = seeded(7);
    let (mut moves, mut refused) = (0, 0);
    let mut trades: HashMap<Uuid, (i64, DateTime<Utc>)> = HashMap::new();
    let mut burns_seen: HashSet<(Uuid, i64, DateTime<Utc>)> = HashSet::new();
    let mut last_burn_id = 0i64;
    let mut auction_id = None;
    for k in 1..=240 {
        let now = start + Duration::seconds(2 * k);
        if k == 15 {
            // The human auctions their start: the bots bid or pass.
            let started =
                game::auctions::start(&pool, &fake, &accounts[0], game_id, human_bbl, now)
                    .await
                    .unwrap();
            auction_id = Some(started.auction.id);
        }
        if let Some(aid) = auction_id {
            game::auctions::close_if_due(&pool, aid, now).await.unwrap();
        }
        let report = tick(&pool, &fake, game_id, now, &mut clocks, &mut rng).await;
        moves += report.moves;
        refused += report.refused;

        // Trades: one at most per tick, 3 minutes apart (the cooldown), per bot.
        let counts: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT player_id, count(*) FROM ledger_entry WHERE game_id = $1 AND reason IN ('buy', 'sell') GROUP BY 1",
        )
        .bind(game_id)
        .fetch_all(&pool)
        .await
        .unwrap();
        for (player, count) in counts.into_iter().filter(|(p, _)| bot_ids.contains(p)) {
            match trades.get(&player) {
                Some((before, at)) if count > *before => {
                    assert_eq!(count, before + 1, "two trades in one tick");
                    assert!(
                        now - *at >= Duration::minutes(3),
                        "a trade inside the cooldown"
                    );
                    trades.insert(player, (count, now));
                }
                None if count > 0 => {
                    assert_eq!(count, 1);
                    trades.insert(player, (count, now));
                }
                _ => {}
            }
        }
        // Burns: after the wait, once per ownership.
        let new_burns: Vec<(i64, Uuid, i64, DateTime<Utc>)> = sqlx::query_as(
            "SELECT l.id, l.player_id, l.bbl, p.acquired_at FROM ledger_entry l \
             JOIN game_property p ON p.game_id = l.game_id AND p.bbl = l.bbl \
             WHERE l.game_id = $1 AND l.reason = 'burn_payout' AND l.id > $2 ORDER BY l.id",
        )
        .bind(game_id)
        .bind(last_burn_id)
        .fetch_all(&pool)
        .await
        .unwrap();
        for (id, player, bbl, acquired_at) in new_burns {
            last_burn_id = id;
            assert!(bot_ids.contains(&player), "only bots act here");
            assert!(
                acquired_at + wait <= now,
                "a burn before the insurance wait"
            );
            assert!(
                burns_seen.insert((player, bbl, acquired_at)),
                "two claims in one ownership"
            );
        }
    }

    let buys: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_entry WHERE game_id = $1 AND reason = 'buy'",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(buys >= 3, "the bots bought ({buys})");
    assert!(!burns_seen.is_empty(), "the bots burned");
    let bids: i64 = sqlx::query_scalar("SELECT count(*) FROM bid WHERE auction_id = $1")
        .bind(auction_id.unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(bids >= 1, "the bots bid on the auction");
    assert!(moves >= 30, "{moves} moves");
    assert_eq!(refused, 0, "every move the bots chose was allowed");
    // Their moves are news like anyone's.
    let names: Vec<String> = bots.iter().map(|b| b.name.clone()).collect();
    let news: Vec<String> =
        sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 AND kind = 'sale'")
            .bind(game_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        news.iter()
            .any(|t| names.iter().any(|n| t.starts_with(n.as_str())))
    );
    assert_ledger_matches(&pool, game_id).await;
}

/// In debt, a bot sells to get out; one that can't (trade cooldown) waits, and the debt rule puts
/// it out like anyone; the loop then leaves it alone.
#[tokio::test]
async fn a_bot_in_debt_sells_or_goes_out_by_the_debt_rule() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, _, bots, start) = bot_game(&pool, &fake, 1, 2, Difficulty::Hard).await;
    let (seller, stuck) = (bots[0].id, bots[1].id);
    sqlx::query(
        "UPDATE game_player SET balance = balance - 103000, in_debt_since = $2 WHERE id = ANY($1)",
    )
    .bind([seller, stuck].as_slice())
    .bind(start)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE game_player SET trade_cooldown_until = $2 WHERE id = $1")
        .bind(stuck)
        .bind(start + Duration::minutes(9))
        .execute(&pool)
        .await
        .unwrap();
    let mut clocks = Clocks::default();
    let mut never = || 0.999;
    tick(&pool, &fake, game_id, start, &mut clocks, &mut never).await; // schedules
    clocks.all_due(start + Duration::seconds(10));
    let report = tick(
        &pool,
        &fake,
        game_id,
        start + Duration::seconds(10),
        &mut clocks,
        &mut never,
    )
    .await;
    assert_eq!((report.moves, report.refused), (1, 0));
    assert!(
        balance(&pool, seller).await >= 0,
        "sold its way out of debt"
    );
    let debt_clock: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT in_debt_since FROM game_player WHERE id = $1")
            .bind(seller)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(debt_clock, None);
    assert_eq!(
        balance(&pool, stuck).await,
        -3000,
        "the cooldown held it back"
    );

    // Past the debt limit (a third of 10 minutes): out, and no longer played.
    let late = start + Duration::seconds(201);
    game_over::check_game(&pool, game_id, late).await.unwrap();
    let out: Option<String> =
        sqlx::query_scalar("SELECT out_reason FROM game_player WHERE id = $1")
            .bind(stuck)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(out.as_deref(), Some("debt"));
    let report = tick(&pool, &fake, game_id, late, &mut clocks, &mut never).await;
    assert_eq!(report.bots, 1);
}

async fn bot_messages(pool: &PgPool, sender: Uuid, sitdown: bool) -> Vec<String> {
    let sql = if sitdown {
        "SELECT body FROM chat_message WHERE sender_player_id = $1 AND sitdown_id IS NOT NULL AND kind = 'text' ORDER BY sent_at"
    } else {
        "SELECT body FROM chat_message WHERE sender_player_id = $1 AND dm_thread_id IS NOT NULL ORDER BY sent_at"
    };
    sqlx::query_scalar(sql)
        .bind(sender)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// DM requests are answered, DMs and sitdowns get one canned reply per message after a delay
/// (never a reply to a bot, never two bots on one line), a bot greets once.
#[tokio::test]
async fn bots_answer_dms_and_sitdowns_with_canned_lines() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, bots, start) = bot_game(&pool, &fake, 1, 2, Difficulty::Normal).await;
    let me = &accounts[0];
    let me_id = player_id(&pool, game_id, me).await;
    let (a, b) = (bots[0].id, bots[1].id);
    let at = |s: i64| start + Duration::seconds(s);
    let mut clocks = Clocks::default();
    let mut yes = || 0.0; // every chance passes: accept, reply, greet
    tick(&pool, &fake, game_id, at(0), &mut clocks, &mut yes).await;

    dms::request(&pool, me, game_id, a, "Got a minute?", at(1))
        .await
        .unwrap();
    clocks.all_due(at(5));
    tick(&pool, &fake, game_id, at(5), &mut clocks, &mut yes).await;
    let status: String = sqlx::query_scalar(
        "SELECT status FROM dm_thread WHERE game_id = $1 AND requester_player_id = $2 AND recipient_player_id = $3",
    )
    .bind(game_id)
    .bind(me_id)
    .bind(a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "accepted");
    // B had nothing waiting: it said hello (once).
    let pitch: String = sqlx::query_scalar(
        "SELECT pitch FROM dm_thread WHERE game_id = $1 AND requester_player_id = $2 AND recipient_player_id = $3",
    )
    .bind(game_id)
    .bind(b)
    .bind(me_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(PITCHES.contains(&pitch.as_str()));

    // A answers the pitch it accepted…
    clocks.all_due(at(12));
    tick(&pool, &fake, game_id, at(12), &mut clocks, &mut yes).await;
    let said = bot_messages(&pool, a, false).await;
    assert_eq!(said.len(), 1);
    assert!(DM_REPLIES.contains(&said[0].as_str()));
    // …then waits for the human (its own word is the last).
    clocks.all_due(at(20));
    tick(&pool, &fake, game_id, at(20), &mut clocks, &mut yes).await;
    assert_eq!(bot_messages(&pool, a, false).await.len(), 1);
    dms::send(&pool, me, game_id, a, MessageKind::Text, "So?", at(21))
        .await
        .unwrap();
    clocks.all_due(at(22)); // too soon: the reply delay
    tick(&pool, &fake, game_id, at(22), &mut clocks, &mut yes).await;
    assert_eq!(bot_messages(&pool, a, false).await.len(), 1);
    clocks.all_due(at(30));
    tick(&pool, &fake, game_id, at(30), &mut clocks, &mut yes).await;
    assert_eq!(bot_messages(&pool, a, false).await.len(), 2);

    // A sitdown with both: they join; a line from the human gets one bot's answer, not two.
    let sitdown = sitdowns::call(&pool, me, game_id, &[a, b], false, at(31))
        .await
        .unwrap()
        .sitdown
        .id;
    clocks.all_due(at(40));
    tick(&pool, &fake, game_id, at(40), &mut clocks, &mut yes).await;
    let joined: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sitdown_member WHERE sitdown_id = $1 AND status = 'joined'",
    )
    .bind(sitdown)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(joined, 3);
    sitdowns::send(
        &pool,
        me,
        game_id,
        sitdown,
        MessageKind::Text,
        "Let's talk.",
        at(41),
    )
    .await
    .unwrap();
    clocks.all_due(at(50));
    tick(&pool, &fake, game_id, at(50), &mut clocks, &mut yes).await;
    let replies: Vec<String> = [a, b]
        .iter()
        .map(|bot| bot_messages(&pool, *bot, true))
        .collect::<futures_util::future::JoinAll<_>>()
        .await
        .concat();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(SITDOWN_REPLIES.contains(&replies[0].as_str()));
    clocks.all_due(at(60));
    tick(&pool, &fake, game_id, at(60), &mut clocks, &mut yes).await;
    let replies: usize = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM chat_message WHERE sitdown_id = $1 AND kind = 'text' AND sender_player_id <> $2",
    )
    .bind(sitdown)
    .bind(me_id)
    .fetch_one(&pool)
    .await
    .unwrap() as usize;
    assert_eq!(replies, 1, "bots don't answer bots");
}

/// The game ends when its humans are out (bots don't keep it going), a game of bots alone ends at
/// once, and the bots' accounts go with the game (teardown, cancelled lobby).
#[tokio::test]
async fn bots_leave_with_the_game() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, bots, start) = bot_game(&pool, &fake, 1, 2, Difficulty::Easy).await;
    let bot_accounts: Vec<Uuid> = bots.iter().map(|b| b.account_id).collect();
    let now = start + Duration::seconds(30);
    game_over::flip(&pool, &accounts[0], game_id, now)
        .await
        .unwrap();
    let (status, ended_by): (String, Option<String>) =
        sqlx::query_as("SELECT status, ended_by FROM game WHERE id = $1")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (status.as_str(), ended_by.as_deref()),
        ("ended", Some("humans_out"))
    );
    let count_accounts = |ids: Vec<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account WHERE id = ANY($1)")
                .bind(ids)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(count_accounts(bot_accounts.clone()).await, 2);
    let grace = Duration::seconds(120);
    assert!(
        game_over::teardown_if_due(&pool, game_id, now + grace, grace)
            .await
            .unwrap()
    );
    assert_eq!(count_accounts(bot_accounts).await, 0);

    // Bots alone (the host never joined): the game ends on the loop's next check.
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    bots::add(&pool, &fake, &host, game.id, 2, Difficulty::Normal)
        .await
        .unwrap();
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();
    assert!(
        game_over::check_game(&pool, game.id, Utc::now())
            .await
            .unwrap()
    );

    // A cancelled lobby takes its bots' accounts too.
    let (lobby_id, accounts) = lobby(&pool, &fake, 1).await;
    let added = bots::add(&pool, &fake, &accounts[0], lobby_id, 3, Difficulty::Normal)
        .await
        .unwrap();
    game_over::close_lobby(
        &pool,
        &fake,
        lobby_id,
        Some(&accounts[0]),
        game_over::LobbyClosed::Cancelled,
        Utc::now(),
    )
    .await
    .unwrap();
    let ids = added.players.iter().map(|p| p.account_id).collect();
    assert_eq!(count_accounts(ids).await, 0);
}

/// The SQL statements a tick runs (sqlx logs each one under `sqlx::query`).
fn statements(logs: &Captured, from: usize) -> usize {
    logs.text()
        .lines()
        .skip(from)
        .filter(|l| l.contains("\"target\":\"sqlx::query\""))
        .count()
}

/// Ticks are cheap: one query when no bot is due (or no game has bots), and the state of each game
/// with a due bot loaded once (a fixed handful of queries per game, not per bot or property).
#[tokio::test]
async fn a_tick_loads_each_bot_game_once() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let mut games = Vec::new();
    for _ in 0..5 {
        games.push(bot_game(&pool, &fake, 1, 3, Difficulty::Normal).await.0);
    }
    let now = Utc::now();
    let mut clocks = Clocks::default();
    let mut never = || 0.999; // no chance passes: nobody moves, so only loading is counted
    let logs = Captured::default();
    let _capture = logs.start();
    let lines = |logs: &Captured| logs.text().lines().count();

    // No bot games at all.
    let from = lines(&logs);
    let report = play::tick(&pool, &fake, now, Some(&[]), &mut clocks, &mut never)
        .await
        .unwrap();
    assert_eq!((report.bots, statements(&logs, from)), (0, 1));

    // 15 bots, none due yet (first seen: they start after one pace).
    let from = lines(&logs);
    let report = play::tick(&pool, &fake, now, Some(&games), &mut clocks, &mut never)
        .await
        .unwrap();
    assert_eq!((report.bots, report.games_loaded), (15, 0));
    assert_eq!(statements(&logs, from), 1);

    // All due: each game's state once (game, players, properties, auctions, inbox).
    clocks.all_due(now + Duration::seconds(20));
    let from = lines(&logs);
    let started = std::time::Instant::now();
    let report = play::tick(
        &pool,
        &fake,
        now + Duration::seconds(20),
        Some(&games),
        &mut clocks,
        &mut never,
    )
    .await
    .unwrap();
    let took = started.elapsed();
    assert_eq!((report.games_loaded, report.moves, report.chats), (5, 0, 0));
    let n = statements(&logs, from);
    assert_eq!(n, 1 + 5 * 5, "statements for 5 games of 3 bots");
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    println!("bot tick: 5 games, 15 bots: {n} statements in {took:?}");
}
