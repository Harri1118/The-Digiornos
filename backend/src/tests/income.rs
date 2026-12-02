//! Income (tasks/contracts/economy.md §2b): 1% of what you own every 30 real seconds, burnt properties
//! excluded, out players excluded, each tick paid exactly once (restarts and concurrent ticks included,
//! a long outage caught up by at most a few ticks), stopping at the time limit.

use std::sync::Arc;

use axum::http::Method;
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::game::{self, NewGame, income, rules};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{
    assert_ledger_matches, call, human, listings, lobby, player_id, test_pool, token,
};

async fn started_at(pool: &PgPool, game_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(pool)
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

/// (tick, amount) of every income ledger row of a player, in order.
async fn incomes(pool: &PgPool, player: Uuid) -> Vec<(i32, i64)> {
    sqlx::query_as(
        "SELECT game_hour, amount FROM ledger_entry WHERE player_id = $1 AND reason = 'income' ORDER BY game_hour",
    )
    .bind(player)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn count(pool: &PgPool, sql: &'static str, game_id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(game_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn income_pays_one_percent_of_unburnt_worth_once_per_tick_to_players_still_in() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    game::start_game(&pool, fake.as_ref(), &accounts[0], game_id)
        .await
        .unwrap();
    let [a, b, c] = [
        player_id(&pool, game_id, &accounts[0]).await,
        player_id(&pool, game_id, &accounts[1]).await,
        player_id(&pool, game_id, &accounts[2]).await,
    ];
    // Known holdings. A: the starting house at $12,345. B: the starting house burnt at $40,000 (earns
    // nothing) plus a listing at $7,000. C: is out, but still holds a $50,000 house (earns nothing).
    let set_start = |player: Uuid, worth: i64, health: &'static str| {
        sqlx::query("UPDATE game_property SET worth = $2, health = $3 WHERE owner_player_id = $1")
            .bind(player)
            .bind(worth)
            .bind(health)
            .execute(&pool)
    };
    set_start(a, 12_345, "intact").await.unwrap();
    set_start(b, 40_000, "burnt").await.unwrap();
    set_start(c, 50_000, "intact").await.unwrap();
    let listing = listings(&pool, game_id).await[0];
    sqlx::query(
        "UPDATE game_property SET owner_player_id = $3, listed_at = NULL, worth = 7000, health = 'intact' \
         WHERE game_id = $1 AND bbl = $2",
    )
    .bind(game_id)
    .bind(listing)
    .bind(b)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE game_player SET out_reason = 'flipped' WHERE id = $1")
        .bind(c)
        .execute(&pool)
        .await
        .unwrap();
    let before = [
        balance(&pool, a).await,
        balance(&pool, b).await,
        balance(&pool, c).await,
    ];
    let news_before = count(
        &pool,
        "SELECT count(*) FROM news_item WHERE game_id = $1",
        game_id,
    )
    .await;
    let start = started_at(&pool, game_id).await;
    let tick = rules::INCOME_INTERVAL;
    assert_eq!(tick, Duration::seconds(30));

    // Before the first tick: nothing. The snapshot says when and how much.
    assert_eq!(
        income::pay_game(&pool, game_id, start + tick - Duration::milliseconds(1))
            .await
            .unwrap(),
        0
    );
    let snap = game::snapshot(&pool, &accounts[0], game_id, start)
        .await
        .unwrap();
    let i = &snap.income;
    assert_eq!(
        (i.interval_seconds, i.rate, i.paid_through_tick, i.next_at),
        (30, 0.01, 0, Some(start + tick))
    );
    assert_eq!(i.my_next_amount, 123, "1% of $12,345, rounded");
    let (pool_ref, accounts_ref) = (&pool, &accounts);
    let next = |n: usize| async move {
        game::snapshot(pool_ref, &accounts_ref[n], game_id, start)
            .await
            .unwrap()
            .income
            .my_next_amount
    };
    assert_eq!(next(1).await, 70, "the burnt $40,000 earns nothing");
    assert_eq!(next(2).await, 0, "out players earn nothing");

    // REST shows the same block (and MCP get_game returns the same snapshot).
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    let (_, rest) = call(
        &app,
        Method::GET,
        &format!("/games/{game_id}"),
        Some(&token(&pool, &accounts[1]).await),
        None,
    )
    .await;
    assert_eq!(rest["income"]["my_next_amount"], 70);
    assert_eq!(rest["income"]["interval_seconds"], 30);
    assert_eq!(rest["income"]["rate"], 0.01);
    assert_eq!(rest["income"]["paid_through_tick"], 0);
    assert!(rest["income"]["next_at"].is_string());

    // Tick 1, then the same tick again (no double payout).
    assert_eq!(
        income::pay_game(&pool, game_id, start + tick)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        income::pay_game(&pool, game_id, start + tick)
            .await
            .unwrap(),
        0
    );
    assert_eq!(balance(&pool, a).await, before[0] + 123);
    assert_eq!(balance(&pool, b).await, before[1] + 70);
    assert_eq!(balance(&pool, c).await, before[2]);
    let snap = game::snapshot(&pool, &accounts[0], game_id, start + tick)
        .await
        .unwrap();
    assert_eq!(
        (snap.income.paid_through_tick, snap.income.next_at),
        (1, Some(start + tick * 2))
    );

    // "Restart": the server was down for ticks 2-10; two loops race to catch up. Only the last
    // INCOME_MAX_CATCH_UP ticks are paid, each once.
    let late = start + tick * 10 + Duration::seconds(5);
    let (x, y) = tokio::join!(
        income::pay_game(&pool, game_id, late),
        income::pay_game(&pool, game_id, late)
    );
    assert_eq!(x.unwrap() + y.unwrap(), rules::INCOME_MAX_CATCH_UP);
    assert_eq!(income::pay_game(&pool, game_id, late).await.unwrap(), 0);
    let paid: Vec<(i32, i64)> = [1, 8, 9, 10].iter().map(|&t| (t, 123)).collect();
    assert_eq!(incomes(&pool, a).await, paid);
    assert_eq!(incomes(&pool, b).await.len(), 4);
    assert!(incomes(&pool, c).await.is_empty());
    assert_ledger_matches(&pool, game_id).await;

    // A `player` event per tick carries the balances; no news (it would flood the feed).
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM game_event WHERE game_id = $1 AND type = 'player' AND payload ? 'income'",
            game_id
        )
        .await,
        4
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM news_item WHERE game_id = $1",
            game_id
        )
        .await,
        news_before
    );

    // Even a buggy double insert can't land: the ledger's unique index.
    let dup = sqlx::query(
        "INSERT INTO ledger_entry (game_id, player_id, amount, reason, game_hour) VALUES ($1, $2, 1, 'income', 1)",
    )
    .bind(game_id)
    .bind(a)
    .execute(&pool)
    .await;
    assert!(dup.is_err());
}

#[tokio::test]
async fn income_stops_at_the_time_limit_and_dev_games_keep_earning() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let start = started_at(&pool, game_id).await;
    // 10-minute game: ticks at 30 s … 9:30 (10:00 is the end itself), so the last is tick 19.
    assert_eq!(
        income::pay_game(&pool, game_id, start + Duration::seconds(9 * 60 + 15))
            .await
            .unwrap(),
        rules::INCOME_MAX_CATCH_UP
    );
    assert_eq!(
        income::pay_game(&pool, game_id, start + Duration::minutes(30))
            .await
            .unwrap(),
        1
    );
    let snap = game::snapshot(&pool, &accounts[0], game_id, start + Duration::minutes(9))
        .await
        .unwrap();
    assert_eq!(
        (snap.income.paid_through_tick, snap.income.next_at),
        (19, None)
    );

    // A dev game (no limit) keeps paying.
    let host = human(&pool).await;
    let other = human(&pool).await;
    let dev = game::create_game(
        &pool,
        &host,
        NewGame {
            dev: true,
            ..NewGame::default()
        },
    )
    .await
    .unwrap();
    for a in [&host, &other] {
        game::join_game(&pool, &fake, a, dev.id).await.unwrap();
    }
    game::start_game(&pool, &fake, &host, dev.id).await.unwrap();
    let start = started_at(&pool, dev.id).await;
    let me = player_id(&pool, dev.id, &host).await;
    sqlx::query(
        "UPDATE game_property SET worth = 5000, health = 'intact' WHERE owner_player_id = $1",
    )
    .bind(me)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        income::pay_game(&pool, dev.id, start + Duration::hours(1))
            .await
            .unwrap(),
        rules::INCOME_MAX_CATCH_UP
    );
    let snap = game::snapshot(&pool, &host, dev.id, start + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(
        (
            snap.income.paid_through_tick,
            snap.income.next_at,
            snap.income.my_next_amount
        ),
        (120, Some(start + Duration::seconds(121 * 30)), 50)
    );
    assert_eq!(
        incomes(&pool, me).await,
        vec![(118, 50), (119, 50), (120, 50)]
    );
    assert_ledger_matches(&pool, dev.id).await;
}
