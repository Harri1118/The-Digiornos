//! One insurance claim per ownership (tasks/contracts/economy.md §2f): once its owner has burnt a
//! property, they can't burn it again while they own it, even repaired; every change of owner
//! (transfer, sale then buy, auction win, an out player's release) gives the next owner one claim.
//! Driven through game::act with a controlled `now`; game hours are 30 s here (a 60 s wait).

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::game::{self, Action, auctions, game_over};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, lobby, player_id, test_pool};

/// (owner, insurance_claimed, foreclosed)
async fn claim(pool: &PgPool, game_id: Uuid, bbl: i64) -> (Option<Uuid>, bool, bool) {
    sqlx::query_as(
        "SELECT owner_player_id, insurance_claimed, foreclosed FROM game_property WHERE game_id = $1 AND bbl = $2",
    )
    .bind(game_id)
    .bind(bbl)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A started game with `n` players and 30 s game hours; A's starting property, worth $10,000.
async fn setup(
    pool: &PgPool,
    fake: &FakeParcels,
    n: usize,
) -> (Uuid, Vec<Account>, Vec<Uuid>, i64, DateTime<Utc>) {
    let (game_id, accounts) = lobby(pool, fake, n).await;
    game::start_game(pool, fake, &accounts[0], game_id)
        .await
        .unwrap();
    sqlx::query("UPDATE game SET seconds_per_game_hour = 30 WHERE id = $1")
        .bind(game_id)
        .execute(pool)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for account in &accounts {
        ids.push(player_id(pool, game_id, account).await);
    }
    let home: i64 = sqlx::query_scalar(
        "UPDATE game_property SET worth = 10000 WHERE game_id = $1 AND owner_player_id = $2 RETURNING bbl",
    )
    .bind(game_id)
    .bind(ids[0])
    .fetch_one(pool)
    .await
    .unwrap();
    (game_id, accounts, ids, home, Utc::now())
}

fn refused(address: &str) -> String {
    format!(
        "You already claimed the insurance on {address}: it can't be burnt again while you own it."
    )
}

#[tokio::test]
async fn one_claim_per_owner_and_a_fresh_one_for_each_new_owner() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids, home, t0) = setup(&pool, &fake, 3).await;
    let (a, b, c) = (&accounts[0], &accounts[1], &accounts[2]);
    let address = fake.get(home).Address.clone();
    let at = |secs| t0 + Duration::seconds(secs);
    let act = |who, action, secs| game::act(&pool, &fake, who, game_id, home, action, at(secs));

    // A burns their $10,000 home (held since the start): 1.2 x 10,000.
    let burnt = act(a, Action::Burn, 70).await.unwrap();
    assert!(burnt.message.contains("$12,000"), "{}", burnt.message);
    assert!(burnt.property.insurance_claimed);
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[0]), true, false)
    );
    let snap = game::snapshot(&pool, a, game_id, at(71)).await.unwrap();
    assert!(
        snap.properties
            .iter()
            .find(|p| p.bbl == home)
            .unwrap()
            .insurance_claimed
    );

    // Burnt or repaired, A can't burn it again (and repairing doesn't reset the claim).
    let again = act(a, Action::Burn, 72).await.unwrap_err();
    assert_eq!(
        (again.status, again.message),
        (axum::http::StatusCode::CONFLICT, refused(&address))
    );
    act(a, Action::Invest, 73).await.unwrap(); // worth 2,500 + 6,250 = 8,750; uninsured 6,250
    assert_eq!(
        act(a, Action::Burn, 74).await.unwrap_err().message,
        refused(&address)
    );

    // Given to an ally: B gets one claim, after their own wait, on the insured (burnt) worth only.
    act(
        a,
        Action::Transfer {
            to_player_id: ids[1],
        },
        80,
    )
    .await
    .unwrap();
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[1]), false, false)
    );
    let early = act(b, Action::Burn, 100).await.unwrap_err();
    assert!(
        early.message.starts_with("Insurance waiting period"),
        "{}",
        early.message
    );
    let b_burn = act(b, Action::Burn, 140).await.unwrap();
    assert!(b_burn.message.contains("$3,000"), "{}", b_burn.message); // 1.2 x 2,500
    act(b, Action::Invest, 141).await.unwrap(); // 2,188 + 6,250 = 8,438
    assert_eq!(
        act(b, Action::Burn, 142).await.unwrap_err().message,
        refused(&address)
    );

    // Sold, then bought by C: no owner clears it, and C has a claim of their own.
    act(b, Action::Sell, 150).await.unwrap();
    assert_eq!(claim(&pool, game_id, home).await, (None, false, false));
    act(c, Action::Buy, 151).await.unwrap();
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[2]), false, false)
    );
    let c_burn = act(c, Action::Burn, 211).await.unwrap();
    assert!(c_burn.message.contains("$2,626"), "{}", c_burn.message); // 1.2 x 2,188
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[2]), true, false)
    );
    assert_ledger_matches(&pool, game_id).await;
}

#[tokio::test]
async fn an_auction_win_gives_a_fresh_claim_and_an_out_players_release_clears_it() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids, home, t0) = setup(&pool, &fake, 3).await;
    let (a, b, c) = (&accounts[0], &accounts[1], &accounts[2]);
    let at = |secs| t0 + Duration::seconds(secs);

    game::act(&pool, &fake, a, game_id, home, Action::Burn, at(70))
        .await
        .unwrap();
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[0]), true, false)
    );

    // B wins A's auction: a new owner, a fresh claim.
    let auction = auctions::start(&pool, &fake, a, game_id, home, at(80))
        .await
        .unwrap()
        .auction;
    auctions::bid(
        &pool,
        b,
        game_id,
        auction.id,
        auction.opening_price + 1,
        at(81),
    )
    .await
    .unwrap();
    let closed = auctions::pass(&pool, c, game_id, auction.id, at(82))
        .await
        .unwrap();
    assert_eq!(closed.auction.status, "sold");
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[1]), false, false)
    );
    game::act(&pool, &fake, b, game_id, home, Action::Invest, at(83))
        .await
        .unwrap(); // repair
    game::act(&pool, &fake, b, game_id, home, Action::Burn, at(143))
        .await
        .unwrap();
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[1]), true, false)
    );

    // No bids: the seller keeps it, and their claim with it.
    let kept = auctions::start(&pool, &fake, b, game_id, home, at(150))
        .await
        .unwrap()
        .auction;
    auctions::pass(&pool, a, game_id, kept.id, at(151))
        .await
        .unwrap();
    let closed = auctions::pass(&pool, c, game_id, kept.id, at(152))
        .await
        .unwrap();
    assert_eq!(closed.auction.status, "no_bids");
    assert_eq!(
        claim(&pool, game_id, home).await,
        (Some(ids[1]), true, false)
    );

    // B goes out: the property goes back on the market with no owner and no claim.
    game_over::flip(&pool, b, game_id, at(160)).await.unwrap();
    assert_eq!(claim(&pool, game_id, home).await, (None, false, false));
    assert_ledger_matches(&pool, game_id).await;
}

/// A burn that ends in foreclosure: no owner, so no claim (the rule sets it; the change of owner clears it).
#[tokio::test]
async fn a_foreclosure_leaves_no_claim() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts, ids, home, t0) = setup(&pool, &fake, 2).await;
    let a = &accounts[0];
    // From the 4th burn on it's a coin flip (game::act rolls for real): retry until the bank takes it.
    for i in 0..60 {
        sqlx::query(
            "UPDATE game_property SET burns = 3, health = 'intact', insurance_claimed = false \
             WHERE game_id = $1 AND bbl = $2",
        )
        .bind(game_id)
        .bind(home)
        .execute(&pool)
        .await
        .unwrap();
        let r = game::act(
            &pool,
            &fake,
            a,
            game_id,
            home,
            Action::Burn,
            t0 + Duration::seconds(70 + i),
        )
        .await
        .unwrap();
        if r.property.foreclosed {
            assert!(!r.property.insurance_claimed);
            assert_eq!(claim(&pool, game_id, home).await, (None, false, true));
            assert_ledger_matches(&pool, game_id).await;
            return;
        }
        assert_eq!(
            claim(&pool, game_id, home).await,
            (Some(ids[0]), true, false)
        );
    }
    panic!("60 burns at 50% and never foreclosed");
}
