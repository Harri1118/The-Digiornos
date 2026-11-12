//! The insurance waiting period (tasks/contracts/economy.md §2e): an owner can't burn a property
//! until they've held it BURN_WAIT_GAME_HOURS in-game hours (2 x 120 s here). Driven through
//! game::act with a controlled `now`.

use chrono::{DateTime, Duration, SubsecRound, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::game::{self, Action};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, listings, lobby, player_id, test_pool};

async fn acquired_at(pool: &PgPool, game_id: Uuid, bbl: i64) -> Option<DateTime<Utc>> {
    sqlx::query_scalar("SELECT acquired_at FROM game_property WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(bbl)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn burning_waits_two_game_hours_after_each_change_of_owner() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    let started = game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap()
        .started_at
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
    // Starting properties are held from the start; listings have no owner and no clock.
    assert_eq!(acquired_at(&pool, game_id, home).await, Some(started));
    let listing = listings(&pool, game_id).await[0];
    assert_eq!(acquired_at(&pool, game_id, listing).await, None);

    // Microseconds, like timestamptz, so the stored times compare exactly.
    let t0 = Utc::now().trunc_subsecs(6);
    let at = |secs| t0 + Duration::seconds(secs);
    let bought = game::act(&pool, &fake, a, game_id, listing, Action::Buy, t0)
        .await
        .unwrap();
    assert_eq!(bought.property.acquired_at, Some(t0));
    assert_eq!(bought.property.burnable_at, Some(at(240)));
    assert_eq!(acquired_at(&pool, game_id, listing).await, Some(t0));

    // Buy and burn at once: refused, with the real time left.
    let refused = game::act(&pool, &fake, a, game_id, listing, Action::Burn, at(60))
        .await
        .unwrap_err();
    assert_eq!(refused.status, axum::http::StatusCode::CONFLICT);
    assert!(
        refused
            .message
            .starts_with("Insurance waiting period: you can burn ")
            && refused
                .message
                .ends_with(" in 3:00 (owners must hold a property 2 in-game hours first)."),
        "{}",
        refused.message
    );
    // Two in-game hours later it's allowed.
    let burnt = game::act(&pool, &fake, a, game_id, listing, Action::Burn, at(240))
        .await
        .unwrap();
    assert!(burnt.message.starts_with("Burned "), "{}", burnt.message);
    assert_eq!(
        acquired_at(&pool, game_id, listing).await,
        Some(t0),
        "a burn keeps the owner"
    );

    // A transfer starts the clock again for the new owner (A could burn home: held since the start).
    let t1 = at(250);
    game::act(
        &pool,
        &fake,
        a,
        game_id,
        home,
        Action::Transfer { to_player_id: b_id },
        t1,
    )
    .await
    .unwrap();
    assert_eq!(acquired_at(&pool, game_id, home).await, Some(t1));
    let early = game::act(&pool, &fake, b, game_id, home, Action::Burn, at(260))
        .await
        .unwrap_err();
    assert!(early.message.contains(" in 3:50 "), "{}", early.message);
    // The snapshot tells the new owner (and agents, via get_game) when.
    let snap = game::snapshot(&pool, b, game_id, at(260)).await.unwrap();
    let p = snap.properties.iter().find(|p| p.bbl == home).unwrap();
    assert_eq!(
        (p.acquired_at, p.burnable_at),
        (Some(t1), Some(t1 + Duration::seconds(240)))
    );
    game::act(&pool, &fake, b, game_id, home, Action::Burn, at(490))
        .await
        .unwrap();

    // Selling clears it: a listing has no owner to wait.
    game::act(&pool, &fake, a, game_id, listing, Action::Sell, at(500))
        .await
        .unwrap();
    assert_eq!(acquired_at(&pool, game_id, listing).await, None);
    assert_ledger_matches(&pool, game_id).await;
}
