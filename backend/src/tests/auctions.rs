//! Auctions (tasks/contracts/economy.md §1) against the test database: bidding rules, public
//! events, settlement (overdraw included), closing on time / when everyone passes /
//! at the end of the game, and the REST routes.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::entities::account::Account;
use crate::game::auctions;
use crate::game::{self, Action, events, game_over};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, call, db_now, lobby, player_id, test_pool, token};

/// A started game with `n` players: (game id, accounts, their player ids).
async fn running(pool: &PgPool, fake: &FakeParcels, n: usize) -> (Uuid, Vec<Account>, Vec<Uuid>) {
    let (game_id, accounts) = lobby(pool, fake, n).await;
    game::start_game(pool, fake, &accounts[0], game_id)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for a in &accounts {
        ids.push(player_id(pool, game_id, a).await);
    }
    (game_id, accounts, ids)
}

/// The player's starting property: (bbl, worth).
async fn start_property(pool: &PgPool, game_id: Uuid, player: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT bbl, worth FROM game_property WHERE game_id = $1 AND owner_player_id = $2 AND listed_at IS NULL",
    )
    .bind(game_id)
    .bind(player)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn balance(pool: &PgPool, player: Uuid) -> (i64, Option<DateTime<Utc>>) {
    sqlx::query_as("SELECT balance, in_debt_since FROM game_player WHERE id = $1")
        .bind(player)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Sets a balance through the ledger (so the ledger still adds up).
async fn set_balance(pool: &PgPool, game_id: Uuid, player: Uuid, to: i64) {
    let (now, _) = balance(pool, player).await;
    sqlx::query("UPDATE game_player SET balance = $2 WHERE id = $1")
        .bind(player)
        .bind(to)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ledger_entry (game_id, player_id, amount, reason) VALUES ($1, $2, $3, 'buy')",
    )
    .bind(game_id)
    .bind(player)
    .bind(to - now)
    .execute(pool)
    .await
    .unwrap();
}

/// Every event this account may see in the game, as (type, payload).
async fn seen(pool: &PgPool, account: &Account, game_id: Uuid) -> Vec<(String, Value)> {
    events::wait(
        pool,
        account,
        game_id,
        None,
        std::time::Duration::ZERO,
        events::Wanted::AllBut(&[]),
    )
    .await
    .unwrap()
    .events
    .into_iter()
    .map(|e| (e.kind, e.payload))
    .collect()
}

async fn news(pool: &PgPool, game_id: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 ORDER BY id")
        .bind(game_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn acquired_at(pool: &PgPool, game_id: Uuid, bbl: i64) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT acquired_at FROM game_property WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(bbl)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn owner(pool: &PgPool, game_id: Uuid, bbl: i64) -> (Option<Uuid>, bool) {
    sqlx::query_as(
        "SELECT owner_player_id, on_auction FROM game_property WHERE game_id = $1 AND bbl = $2",
    )
    .bind(game_id)
    .bind(bbl)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn conflict(err: crate::error::ApiError) -> String {
    assert_eq!(err.status, StatusCode::CONFLICT, "{}", err.message);
    err.message
}

#[tokio::test]
async fn a_public_auction_runs_on_the_clock_and_moves_the_property_and_the_money() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids) = running(&pool, &fake, 3).await;
    let (a, b, c) = (&accounts[0], &accounts[1], &accounts[2]);
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;
    let address = fake.get(bbl).Address.clone();
    let now = db_now();

    let started = auctions::start(&pool, &fake, a, game_id, bbl, now)
        .await
        .unwrap();
    assert_eq!(started.message, format!("{address} is up for auction."));
    let auction = started.auction;
    assert_eq!(
        (auction.opening_price, auction.min_bid, auction.ends_at),
        (worth, Some(worth + 1), now + Duration::seconds(60))
    );
    assert_eq!(owner(&pool, game_id, bbl).await, (Some(ids[0]), true));
    // on_auction locks the property, and one auction per property.
    let err = game::act(&pool, &fake, a, game_id, bbl, Action::Sell, now)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!("{address} is up for auction until it closes.")
    );
    let err = auctions::start(&pool, &fake, a, game_id, bbl, now)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!("{address} is up for auction until it closes.")
    );
    let err = auctions::start(&pool, &fake, b, game_id, bbl, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), format!("You don't own {address}."));

    // Bids must beat the opening price, then the high bid.
    let id = auction.id;
    let err = auctions::bid(&pool, b, game_id, id, worth, now)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!("Bid more than {}.", crate::game::rules::usd(worth))
    );
    let err = auctions::bid(&pool, b, game_id, id, 0, now)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (
            StatusCode::BAD_REQUEST,
            "Bid a whole number of dollars above $0."
        )
    );
    let bid = auctions::bid(&pool, b, game_id, id, worth + 100, now)
        .await
        .unwrap();
    assert_eq!(
        bid.message,
        format!(
            "You bid {} on {address}.",
            crate::game::rules::usd(worth + 100)
        )
    );
    let err = auctions::bid(&pool, b, game_id, id, worth + 200, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You're already the high bidder.");
    let err = auctions::bid(&pool, a, game_id, id, worth + 200, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You can't bid on your own auction.");
    let err = auctions::bid(&pool, c, game_id, id, worth + 100, now)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!("Bid more than {}.", crate::game::rules::usd(worth + 100))
    );
    let top = auctions::bid(&pool, c, game_id, id, worth + 250, now)
        .await
        .unwrap()
        .auction;
    assert_eq!(top.bid_count, 2);
    assert_eq!(
        top.high_bid.as_ref().map(|h| (h.player_id, h.amount)),
        Some((ids[2], worth + 250))
    );
    assert!(!top.me.can_bid, "the high bidder can't bid again");

    // A public bid is seen by everyone and goes to the news.
    for account in [a, b, c] {
        let bids = seen(&pool, account, game_id).await;
        assert_eq!(bids.iter().filter(|(t, _)| t == "bid").count(), 2);
    }
    let lines = news(&pool, game_id).await;
    assert!(
        lines
            .iter()
            .any(|l| l.ends_with(&format!("put {address} up for auction.")))
    );
    assert!(lines.iter().any(|l| l.contains(&format!(
        "bid {} on {address}.",
        crate::game::rules::usd(worth + 250)
    ))));

    // The clock: not before ends_at; at ends_at it's sold to the high bidder.
    let (a_before, c_before) = (
        balance(&pool, ids[0]).await.0,
        balance(&pool, ids[2]).await.0,
    );
    assert!(
        !auctions::close_if_due(&pool, id, now + Duration::seconds(59))
            .await
            .unwrap()
    );
    assert!(
        auctions::close_if_due(&pool, id, now + Duration::seconds(60))
            .await
            .unwrap()
    );
    let closed = auctions::get(&pool, b, game_id, id, now + Duration::seconds(60))
        .await
        .unwrap();
    assert_eq!(
        (
            closed.status.as_str(),
            closed.winner_player_id,
            closed.final_amount,
            closed.min_bid
        ),
        ("sold", Some(ids[2]), Some(worth + 250), None)
    );
    assert_eq!(owner(&pool, game_id, bbl).await, (Some(ids[2]), false));
    assert_eq!(balance(&pool, ids[0]).await.0, a_before + worth + 250);
    assert_eq!(balance(&pool, ids[2]).await.0, c_before - worth - 250);
    assert_ledger_matches(&pool, game_id).await;
    assert!(
        news(&pool, game_id)
            .await
            .iter()
            .any(|l| l.ends_with(&format!(
                "won {address} at auction for {}.",
                crate::game::rules::usd(worth + 250)
            )))
    );
    let closed_events: Vec<Value> = seen(&pool, b, game_id)
        .await
        .into_iter()
        .filter(|(t, p)| t == "auction" && p["action"] == "closed")
        .map(|(_, p)| p)
        .collect();
    assert_eq!(closed_events.len(), 1);
    assert_eq!(closed_events[0]["status"], "sold");

    let late = now + Duration::seconds(61);
    let err = auctions::bid(&pool, b, game_id, id, worth + 500, late)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!("The auction for {address} has closed.")
    );
    assert!(
        !auctions::close_if_due(&pool, id, late).await.unwrap(),
        "settled once"
    );
}

#[tokio::test]
async fn every_bid_and_pass_goes_to_the_whole_game() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids) = running(&pool, &fake, 3).await;
    let (seller, bidder, other) = (&accounts[0], &accounts[1], &accounts[2]);
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;
    let now = Utc::now();

    let id = auctions::start(&pool, &fake, seller, game_id, bbl, now)
        .await
        .unwrap()
        .auction
        .id;
    auctions::bid(&pool, bidder, game_id, id, worth + 777, now)
        .await
        .unwrap();
    auctions::pass(&pool, other, game_id, id, now)
        .await
        .unwrap();

    // No audience on any auction event: everyone in the game gets them.
    let private: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game_event WHERE game_id = $1 AND type IN ('auction', 'bid') AND audience IS NOT NULL",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(private, 0);
    for account in [seller, bidder, other] {
        let theirs = seen(&pool, account, game_id).await;
        assert!(
            theirs
                .iter()
                .any(|(t, p)| t == "bid" && p["amount"] == worth + 777)
        );
        assert!(theirs.iter().any(|(t, p)| t == "auction"
            && p["action"] == "passed"
            && p["player_id"] == ids[2].to_string()));
        let view = auctions::get(&pool, account, game_id, id, now)
            .await
            .unwrap();
        assert_eq!(
            (view.high_bid.map(|h| h.amount), view.bid_count),
            (Some(worth + 777), 1)
        );
        assert_eq!(view.passed_player_ids, [ids[2]]);
    }
    let lines = news(&pool, game_id).await;
    assert!(lines.iter().any(|l| l.ends_with(" up for auction.")));
    assert!(lines.iter().any(|l| l.contains(&format!(
        " bid {} on ",
        crate::game::rules::usd(worth + 777)
    ))));
}

#[tokio::test]
async fn winning_an_auction_can_overdraw_and_starts_the_debt_clock() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids) = running(&pool, &fake, 2).await;
    let (seller, buyer) = (&accounts[0], &accounts[1]);
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;
    let (_, buyer_worth) = start_property(&pool, game_id, ids[1]).await;
    set_balance(&pool, game_id, ids[1], 5_000).await;
    let now = db_now();
    let id = auctions::start(&pool, &fake, seller, game_id, bbl, now)
        .await
        .unwrap()
        .auction
        .id;

    // The cap: cash + property worth (minus leading bids elsewhere).
    let power = 5_000 + buyer_worth;
    let view = auctions::get(&pool, buyer, game_id, id, now).await.unwrap();
    assert_eq!(view.me.max_bid, power);
    let err = auctions::bid(&pool, buyer, game_id, id, power + 1, now)
        .await
        .unwrap_err();
    assert_eq!(
        conflict(err),
        format!(
            "You can bid at most {}: your cash plus your properties' worth, minus your leading bids elsewhere.",
            crate::game::rules::usd(power)
        )
    );
    let amount = worth + 2_000;
    assert!(amount > 5_000 && amount <= power);
    auctions::bid(&pool, buyer, game_id, id, amount, now)
        .await
        .unwrap();

    let at = now + Duration::seconds(60);
    assert!(auctions::close_if_due(&pool, id, at).await.unwrap());
    let (buyer_balance, in_debt_since) = balance(&pool, ids[1]).await;
    assert_eq!(
        buyer_balance,
        5_000 - amount,
        "the winner pays, even below $0"
    );
    assert_eq!(in_debt_since, Some(at));
    assert_eq!(
        balance(&pool, ids[0]).await.1,
        None,
        "the seller isn't in debt"
    );
    assert_ledger_matches(&pool, game_id).await;
    let lines = news(&pool, game_id).await;
    let won = lines
        .iter()
        .position(|l| l.contains("at auction for"))
        .unwrap();
    assert!(lines[won + 1].ends_with(&format!(
        "is in debt ({}): out of the game in 3 minutes 20 seconds unless they get back above $0.",
        crate::game::rules::usd(5_000 - amount)
    )));
    let snap = game::snapshot(&pool, buyer, game_id, at).await.unwrap();
    let limit = Duration::seconds(200); // a third of a 10-minute game
    assert_eq!(snap.penalties.my_out_at, Some(at + limit));

    // The debt rule fires: past the limit in debt and they're out (the seller is left standing).
    assert!(
        game_over::check_game(&pool, game_id, at + limit)
            .await
            .unwrap()
    );
    let out: Option<String> =
        sqlx::query_scalar("SELECT out_reason FROM game_player WHERE id = $1")
            .bind(ids[1])
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(out.as_deref(), Some("debt"));
}

#[tokio::test]
async fn an_auction_closes_when_everyone_has_passed() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids) = running(&pool, &fake, 4).await;
    let (a, b, c, d) = (&accounts[0], &accounts[1], &accounts[2], &accounts[3]);
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;
    let address = fake.get(bbl).Address.clone();
    let now = Utc::now();
    let id = auctions::start(&pool, &fake, a, game_id, bbl, now)
        .await
        .unwrap()
        .auction
        .id;
    auctions::bid(&pool, b, game_id, id, worth + 1, now)
        .await
        .unwrap();

    let err = auctions::pass(&pool, a, game_id, id, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You can't pass on your own auction.");
    let err = auctions::pass(&pool, b, game_id, id, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You're the high bidder: you can't pass.");
    let passed = auctions::pass(&pool, c, game_id, id, now).await.unwrap();
    assert_eq!(passed.message, format!("You passed on {address}."));
    assert_eq!(passed.auction.status, "live", "d hasn't passed yet");
    let err = auctions::pass(&pool, c, game_id, id, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You already passed on this auction.");
    let err = auctions::bid(&pool, c, game_id, id, worth + 50, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), "You passed on this auction.");

    let last = auctions::pass(&pool, d, game_id, id, now).await.unwrap();
    assert_eq!(
        last.message,
        format!("You passed on {address}. Everyone's passed: the auction is closed.")
    );
    assert_eq!(
        (last.auction.status.as_str(), last.auction.winner_player_id),
        ("sold", Some(ids[1]))
    );
    assert_eq!(owner(&pool, game_id, bbl).await, (Some(ids[1]), false));
    // The winner starts the insurance waiting period (acquired_at: the settlement's time).
    let won_at = acquired_at(&pool, game_id, bbl).await;
    assert!(
        (won_at - now).num_microseconds().unwrap().abs() < 1,
        "{won_at}"
    );

    // Nobody bids: everyone passes, the seller keeps it and can run another one.
    let again = auctions::start(&pool, &fake, b, game_id, bbl, now)
        .await
        .unwrap()
        .auction
        .id;
    for account in [a, c] {
        let r = auctions::pass(&pool, account, game_id, again, now)
            .await
            .unwrap();
        assert_eq!(r.auction.status, "live");
    }
    let r = auctions::pass(&pool, d, game_id, again, now).await.unwrap();
    assert_eq!(r.auction.status, "no_bids");
    assert_eq!(owner(&pool, game_id, bbl).await, (Some(ids[1]), false));
    assert_eq!(
        acquired_at(&pool, game_id, bbl).await,
        won_at,
        "a seller who keeps it keeps their clock"
    );
    assert!(
        news(&pool, game_id)
            .await
            .iter()
            .any(|l| l == &format!("The auction for {address} closed with no bids."))
    );
    auctions::start(&pool, &fake, b, game_id, bbl, now)
        .await
        .unwrap();
    assert_ledger_matches(&pool, game_id).await;
}

#[tokio::test]
async fn jail_blocks_bidding_and_the_end_of_the_game_settles_live_auctions() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids) = running(&pool, &fake, 3).await;
    let (a, b, c) = (&accounts[0], &accounts[1], &accounts[2]);
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;
    sqlx::query("UPDATE game_player SET status = 'jailed' WHERE id = $1")
        .bind(ids[2])
        .execute(&pool)
        .await
        .unwrap();
    let now = Utc::now();
    let id = auctions::start(&pool, &fake, a, game_id, bbl, now)
        .await
        .unwrap()
        .auction
        .id;
    let err = auctions::bid(&pool, c, game_id, id, worth + 1, now)
        .await
        .unwrap_err();
    assert_eq!(conflict(err), crate::game::rules::JAIL_MESSAGE);
    auctions::bid(&pool, b, game_id, id, worth + 5, now)
        .await
        .unwrap();

    // Time's up for the game while the auction runs: it's settled before the standings.
    let started_at: DateTime<Utc> = sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let end = started_at + Duration::minutes(10);
    assert!(game_over::check_game(&pool, game_id, end).await.unwrap());
    assert_eq!(owner(&pool, game_id, bbl).await, (Some(ids[1]), false));
    let status: String = sqlx::query_scalar("SELECT status FROM auction WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "sold");
    assert_ledger_matches(&pool, game_id).await;
    // Every action after that: 409 "The game is over."
    for err in [
        auctions::bid(&pool, b, game_id, id, worth + 10, end)
            .await
            .unwrap_err(),
        auctions::pass(&pool, c, game_id, id, end)
            .await
            .unwrap_err(),
        auctions::start(&pool, &fake, b, game_id, bbl, end)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(conflict(err), "The game is over.");
    }
}

#[tokio::test]
async fn auction_routes_over_rest() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    let (game_id, accounts, ids) = running(&pool, &fake, 2).await;
    let (a, b) = (
        token(&pool, &accounts[0]).await,
        token(&pool, &accounts[1]).await,
    );
    let (bbl, worth) = start_property(&pool, game_id, ids[0]).await;

    let base = format!("/games/{game_id}/auctions");
    let (status, body) = call(
        &app,
        Method::POST,
        &base,
        Some(&a),
        Some(json!({ "bbl": bbl, "visibility": "sealed" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // Public only: an old client asking for a private auction gets a clear 400, and nothing starts.
    let (status, body) = call(
        &app,
        Method::POST,
        &base,
        Some(&a),
        Some(json!({ "bbl": bbl, "visibility": "private", "invite_player_ids": [ids[1]] })),
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (
            StatusCode::BAD_REQUEST,
            Some("Auctions are public only: there are no private auctions.")
        )
    );
    // "public" is still accepted; no visibility at all is the normal call.
    let (status, body) = call(
        &app,
        Method::POST,
        &base,
        Some(&a),
        Some(json!({ "bbl": bbl })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["auction"]["id"].as_str().unwrap().to_owned();
    assert!(body["auction"].get("visibility").is_none());

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("{base}/{id}/bids"),
        Some(&b),
        Some(json!({ "amount": worth + 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("{base}/{id}/bids"),
        Some(&b),
        Some(json!({ "amount": worth + 2 })),
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (
            StatusCode::CONFLICT,
            Some("You're already the high bidder.")
        )
    );
    // The invite route is gone.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("{base}/{id}/invites"),
        Some(&a),
        Some(json!({ "player_ids": [ids[1]] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = call(&app, Method::GET, &format!("{base}/{id}"), Some(&a), None).await;
    assert_eq!(
        (status, body["high_bid"]["amount"].as_i64()),
        (StatusCode::OK, Some(worth + 1))
    );
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("{base}/{id}/pass"),
        Some(&a),
        None,
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (
            StatusCode::CONFLICT,
            Some("You can't pass on your own auction.")
        )
    );
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("{base}/{}", Uuid::new_v4()),
        Some(&a),
        None,
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("No such auction."))
    );

    let (_, snap) = call(
        &app,
        Method::GET,
        &format!("/games/{game_id}"),
        Some(&b),
        None,
    )
    .await;
    assert_eq!(snap["auctions"][0]["id"], id.as_str());
    assert_eq!(snap["penalties"]["tax_rate_per_hour"], 0.02);
}
