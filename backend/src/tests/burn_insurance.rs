//! Investment since the last burn isn't insured or marked up (tasks/contracts/economy.md): invest x N
//! then burn through game::act pays on the worth before the investments, selling marks up only that
//! worth, and the uninsured worth stays with the property when it's given away.

use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::game::{self, Action};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, lobby, player_id, test_pool};

/// (balance, worth, uninsured, health)
async fn state(pool: &PgPool, game_id: Uuid, player: Uuid, bbl: i64) -> (i64, i64, i64, String) {
    sqlx::query_as(
        "SELECT gp.balance, p.worth, p.uninsured, p.health FROM game_player gp, game_property p \
         WHERE gp.id = $1 AND p.game_id = $2 AND p.bbl = $3",
    )
    .bind(player)
    .bind(game_id)
    .bind(bbl)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn invest_then_burn_only_insures_the_worth_from_before_the_investments() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let (a, b) = (&accounts[0], &accounts[1]);
    let (a_id, b_id) = (
        player_id(&pool, game_id, a).await,
        player_id(&pool, game_id, b).await,
    );
    let home: i64 = sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(game_id)
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // A $10,000 lot.
    sqlx::query("UPDATE game_property SET worth = 10000 WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(home)
        .execute(&pool)
        .await
        .unwrap();
    // Past the insurance waiting period of the starting property (held since the start).
    let now = Utc::now() + Duration::seconds(250);
    let act = |action| game::act(&pool, &fake, a, game_id, home, action, now);

    let (start, ..) = state(&pool, game_id, a_id, home).await;
    act(Action::Invest).await.unwrap();
    let invested = act(Action::Invest).await.unwrap();
    assert_eq!(
        (invested.property.worth, invested.property.uninsured),
        (22_500, 12_500)
    );
    assert_eq!(
        state(&pool, game_id, a_id, home).await,
        (start - 10_000, 22_500, 12_500, "intact".into())
    );

    let burnt = act(Action::Burn).await.unwrap();
    assert!(burnt.message.contains("$12,000"), "{}", burnt.message);
    assert_eq!(
        state(&pool, game_id, a_id, home).await,
        (start - 10_000 + 12_000, 5_625, 0, "burnt".into())
    );

    // The repair is an investment: a later owner's burn insures the burnt worth only.
    act(Action::Invest).await.unwrap();
    assert_eq!(
        state(&pool, game_id, a_id, home).await,
        (start - 3_000, 11_875, 6_250, "enhanced".into()) // repaired; vested 15,000 >= half
    );

    // Giving it away doesn't launder it: B's burn pays on the insured part too.
    act(Action::Transfer { to_player_id: b_id }).await.unwrap();
    let (b_start, ..) = state(&pool, game_id, b_id, home).await;
    // (B waits out the insurance waiting period first: tests/burn_wait.rs.)
    let later = now + Duration::seconds(250);
    game::act(&pool, &fake, b, game_id, home, Action::Burn, later)
        .await
        .unwrap();
    assert_eq!(
        state(&pool, game_id, b_id, home).await,
        (b_start + 6_750, 2_969, 0, "burnt".into())
    );
    assert_ledger_matches(&pool, game_id).await;
}

/// The same worth isn't marked up on a sale either: investing $95k into one property and selling
/// it paid +62% at once. Invest has no cooldown, and nothing was bought or sold before the sale.
#[tokio::test]
async fn invest_then_sell_only_marks_up_the_worth_from_before_the_investments() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let a = &accounts[0];
    let a_id = player_id(&pool, game_id, a).await;
    let home: i64 = sqlx::query_scalar(
        "SELECT bbl FROM game_property WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(game_id)
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE game_property SET worth = 10000 WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(home)
        .execute(&pool)
        .await
        .unwrap();
    let now = Utc::now();
    let act = |action| game::act(&pool, &fake, a, game_id, home, action, now);

    let (start, ..) = state(&pool, game_id, a_id, home).await;
    act(Action::Invest).await.unwrap();
    act(Action::Invest).await.unwrap();
    let sold = act(Action::Sell).await.unwrap();
    assert!(sold.message.contains("$25,500"), "{}", sold.message); // 22,500 + 0.3 x 10,000
    assert_eq!(
        state(&pool, game_id, a_id, home).await,
        (start - 10_000 + 25_500, 22_500, 12_500, "intact".into())
    );
    let sell_ledger: i64 = sqlx::query_scalar(
        "SELECT amount FROM ledger_entry WHERE game_id = $1 AND player_id = $2 AND reason = 'sell'",
    )
    .bind(game_id)
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sell_ledger, 25_500);
    assert_ledger_matches(&pool, game_id).await;
}
