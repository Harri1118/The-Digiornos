//! A player who goes out (Flip, or in debt past the limit) loses their properties to the market,
//! upgrades intact; their auctions are cancelled and their bids elsewhere are void (economy.md §1b).

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::game::auctions;
use crate::game::{self, Action, events, game_over};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, listings, lobby, player_id, test_pool};

type Upgrades = (Option<Uuid>, bool, bool, i64, i64, String, i32, f64);

/// (owner, listed, on_auction, worth, vested, health, burns, apy)
async fn property(pool: &PgPool, game_id: Uuid, bbl: i64) -> Upgrades {
    sqlx::query_as(
        "SELECT owner_player_id, listed_at IS NOT NULL, on_auction, worth, vested, health, burns, apy::float8 \
         FROM game_property WHERE game_id = $1 AND bbl = $2",
    )
    .bind(game_id)
    .bind(bbl)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn start_bbl(pool: &PgPool, game_id: Uuid, player: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = $2 AND listed_at IS NULL",
    )
    .bind(game_id)
    .bind(player)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_flip_puts_their_properties_back_on_the_market_and_voids_their_auctions_and_bids() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let (a, b, c) = (&accounts[0], &accounts[1], &accounts[2]);
    let ids = [
        player_id(&pool, game_id, a).await,
        player_id(&pool, game_id, b).await,
        player_id(&pool, game_id, c).await,
    ];
    let now = Utc::now();

    // A: an upgraded starting house, plus a listing they put up for auction (B bids on it).
    let home = start_bbl(&pool, game_id, ids[0]).await;
    game::act(&pool, &fake, a, game_id, home, Action::Invest, now)
        .await
        .unwrap();
    sqlx::query("UPDATE game_property SET burns = 2, apy = 0.07 WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(home)
        .execute(&pool)
        .await
        .unwrap();
    let listing = listings(&pool, game_id).await[0];
    game::act(&pool, &fake, a, game_id, listing, Action::Buy, now)
        .await
        .unwrap();
    let a_auction = auctions::start(&pool, &fake, a, game_id, listing, now)
        .await
        .unwrap()
        .auction;
    auctions::bid(
        &pool,
        b,
        game_id,
        a_auction.id,
        a_auction.opening_price + 1,
        now,
    )
    .await
    .unwrap();

    // B's auction: C bids, then A outbids C.
    let b_home = start_bbl(&pool, game_id, ids[1]).await;
    let b_auction = auctions::start(&pool, &fake, b, game_id, b_home, now)
        .await
        .unwrap()
        .auction;
    let c_amount = b_auction.opening_price + 10;
    auctions::bid(&pool, c, game_id, b_auction.id, c_amount, now)
        .await
        .unwrap();
    auctions::bid(&pool, a, game_id, b_auction.id, c_amount + 10, now)
        .await
        .unwrap();

    let home_before = property(&pool, game_id, home).await;
    let balances_before: Vec<i64> =
        sqlx::query_scalar("SELECT balance FROM game_player WHERE game_id = $1 ORDER BY id")
            .bind(game_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    game_over::flip(&pool, a, game_id, now).await.unwrap();

    // Both of A's properties: unowned listings, upgrades intact.
    let home_after = property(&pool, game_id, home).await;
    assert_eq!(
        (home_after.0, home_after.1, home_after.2),
        (None, true, false)
    );
    assert_eq!(
        (
            &home_after.3,
            &home_after.4,
            &home_after.5,
            &home_after.6,
            &home_after.7
        ),
        (
            &home_before.3,
            &home_before.4,
            &home_before.5,
            &home_before.6,
            &home_before.7
        ),
        "worth, vested, health, burns, apy stay"
    );
    assert!(home_after.4 > 0 && home_after.6 == 2);
    let uninsured: i64 =
        sqlx::query_scalar("SELECT uninsured FROM game_property WHERE game_id = $1 AND bbl = $2")
            .bind(game_id)
            .bind(home)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(uninsured, 6_250, "uninsured worth stays with the property");
    let listing_after = property(&pool, game_id, listing).await;
    assert_eq!(
        (listing_after.0, listing_after.1, listing_after.2),
        (None, true, false)
    );
    assert!(
        listings(&pool, game_id).await.contains(&home),
        "a listing like any other"
    );

    // A's auction: cancelled, no money moved. A's bid on B's: void, C leads again.
    let cancelled = auctions::get(&pool, b, game_id, a_auction.id, now)
        .await
        .unwrap();
    assert_eq!(
        (cancelled.status.as_str(), cancelled.winner_player_id),
        ("cancelled", None)
    );
    let balances_after: Vec<i64> =
        sqlx::query_scalar("SELECT balance FROM game_player WHERE game_id = $1 ORDER BY id")
            .bind(game_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(balances_before, balances_after);
    let b_view = auctions::get(&pool, c, game_id, b_auction.id, now)
        .await
        .unwrap();
    assert_eq!(b_view.status, "live");
    assert_eq!(
        b_view.high_bid.as_ref().map(|h| (h.player_id, h.amount)),
        Some((ids[2], c_amount))
    );
    assert_eq!(b_view.bid_count, 1);
    assert_eq!(b_view.min_bid, Some(c_amount + 1));
    // …and it settles to C at the end.
    auctions::close_if_due(&pool, b_auction.id, b_auction.ends_at)
        .await
        .unwrap();
    let (owner, _, _, _, _, _, _, _) = property(&pool, game_id, b_home).await;
    assert_eq!(owner, Some(ids[2]));

    // News + events, everyone sees them.
    let seen = events::wait(
        &pool,
        b,
        game_id,
        None,
        std::time::Duration::ZERO,
        events::Wanted::AllBut(&[]),
    )
    .await
    .unwrap()
    .events;
    assert!(
        seen.iter()
            .any(|e| e.kind == "auction" && e.payload["action"] == "cancelled")
    );
    assert!(seen.iter().any(|e| e.kind == "auction"
        && e.payload["action"] == "bids_voided"
        && e.payload["high_bid"]["amount"] == c_amount));
    assert!(
        seen.iter()
            .any(|e| e.kind == "property" && e.payload["released_by"] == ids[0].to_string())
    );
    let line: String = sqlx::query_scalar(
        "SELECT text FROM news_item WHERE game_id = $1 AND kind = 'market' AND actor_player_id = $2",
    )
    .bind(game_id)
    .bind(ids[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        line.ends_with("'s 2 properties went back on the market."),
        "{line}"
    );

    // Anyone can buy them now.
    game::act(
        &pool,
        &fake,
        c,
        game_id,
        home,
        Action::Buy,
        now + Duration::minutes(4),
    )
    .await
    .unwrap();
    assert_ledger_matches(&pool, game_id).await;
}

#[tokio::test]
async fn going_out_on_debt_releases_the_properties_too() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let broke = player_id(&pool, game_id, &accounts[1]).await;
    let home = start_bbl(&pool, game_id, broke).await;
    let started: DateTime<Utc> = sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    // In debt since well before (so the debt limit has passed while the game still has time left).
    sqlx::query("UPDATE game_player SET in_debt_since = $2 WHERE id = $1")
        .bind(broke)
        .bind(started - Duration::minutes(6))
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        !game_over::check_game(&pool, game_id, started + Duration::minutes(5))
            .await
            .unwrap()
    );
    let out: Option<String> =
        sqlx::query_scalar("SELECT out_reason FROM game_player WHERE id = $1")
            .bind(broke)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(out.as_deref(), Some("debt"));
    let (owner, listed, ..) = property(&pool, game_id, home).await;
    assert_eq!((owner, listed), (None, true));
    let line: String = sqlx::query_scalar(
        "SELECT text FROM news_item WHERE game_id = $1 AND kind = 'market' AND actor_player_id = $2",
    )
    .bind(game_id)
    .bind(broke)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        line.ends_with("'s property went back on the market."),
        "{line}"
    );
}
