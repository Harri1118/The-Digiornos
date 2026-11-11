//! Penalties (tasks/contracts/economy.md §2): property tax + upkeep once per in-game hour, exactly
//! once (restarts and concurrent ticks included), stopping at the time limit, and the debt clock.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::game::property::{Property, property_columns};
use crate::game::{self, Action, NewGame, penalties, rules};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{assert_ledger_matches, human, listings, lobby, player_id, test_pool};

async fn started_at(pool: &PgPool, game_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// What a player owes for one hour, from what they own now.
async fn expected_bill(pool: &PgPool, game_id: Uuid, player: Uuid) -> (i64, i64) {
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 AND owner_player_id = $2"
    );
    let owned: Vec<Property> = sqlx::query_as(sql)
        .bind(game_id)
        .bind(player)
        .fetch_all(pool)
        .await
        .unwrap();
    (
        owned.iter().map(rules::property_tax).sum(),
        owned.iter().map(rules::upkeep).sum(),
    )
}

/// (game_hour, reason, amount) of every tax/upkeep ledger row of a player, in order.
async fn charges(pool: &PgPool, player: Uuid) -> Vec<(i32, String, i64)> {
    sqlx::query_as(
        "SELECT game_hour, reason, amount FROM ledger_entry WHERE player_id = $1 AND reason IN ('tax', 'upkeep') \
         ORDER BY game_hour, reason",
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
async fn tax_and_upkeep_are_charged_exactly_once_per_in_game_hour_even_after_a_restart() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let ids = [
        player_id(&pool, game_id, &accounts[0]).await,
        player_id(&pool, game_id, &accounts[1]).await,
    ];
    // A burnt, twice-burnt property for the first player: upkeep grows with burns and Disrepair.
    sqlx::query(
        "UPDATE game_property SET burns = 2, health = 'burnt' WHERE game_id = $1 AND owner_player_id = $2",
    )
    .bind(game_id)
    .bind(ids[0])
    .execute(&pool)
    .await
    .unwrap();
    let bills = [
        expected_bill(&pool, game_id, ids[0]).await,
        expected_bill(&pool, game_id, ids[1]).await,
    ];
    assert_eq!(bills[0].1, (50 + 2 * 150) * 2);
    assert_eq!(bills[1].1, 50);
    let start = started_at(&pool, game_id).await;
    let hour = Duration::seconds(120);

    // Before the first hour: nothing. The snapshot says when and how much.
    assert_eq!(
        penalties::charge_game(&pool, game_id, start + hour - Duration::seconds(1))
            .await
            .unwrap(),
        0
    );
    let snap = game::snapshot(&pool, &accounts[0], game_id, start)
        .await
        .unwrap();
    let p = &snap.penalties;
    assert_eq!(
        (p.charged_through_hour, p.next_charge_hour, p.next_charge_at),
        (0, 1, Some(start + hour))
    );
    assert_eq!((p.my_next_tax, p.my_next_upkeep), bills[0]);
    assert_eq!(p.debt_limit_seconds, 200, "a third of a 10-minute game");

    // Hour 1, then the same tick again (no double charge).
    assert_eq!(
        penalties::charge_game(&pool, game_id, start + hour)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        penalties::charge_game(&pool, game_id, start + hour)
            .await
            .unwrap(),
        0
    );
    // "Restart": the server was down for hours 2 and 3; two loops race to catch up. Each hour once.
    // (Game-scoped: the global tick would also charge the other tests' games.)
    let late = start + hour * 3 + Duration::seconds(30);
    let (x, y) = tokio::join!(
        penalties::charge_game(&pool, game_id, late),
        penalties::charge_game(&pool, game_id, late)
    );
    assert_eq!(x.unwrap() + y.unwrap(), 2);
    assert_eq!(
        penalties::charge_game(&pool, game_id, late).await.unwrap(),
        0
    );

    for (i, player) in ids.iter().enumerate() {
        let (tax, upkeep) = bills[i];
        let expected: Vec<(i32, String, i64)> = (1..=3)
            .flat_map(|h| {
                [
                    (h, "tax".to_owned(), -tax),
                    (h, "upkeep".to_owned(), -upkeep),
                ]
            })
            .collect();
        assert_eq!(charges(&pool, *player).await, expected);
    }
    assert_ledger_matches(&pool, game_id).await;
    assert_eq!(
        count(
            &pool,
            "SELECT penalty_hours_charged::bigint FROM game WHERE id = $1",
            game_id
        )
        .await,
        3
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM game_event WHERE game_id = $1 AND type = 'penalty'",
            game_id
        )
        .await,
        3
    );
    let total = bills.iter().map(|(t, u)| t + u).sum::<i64>();
    let line: String = sqlx::query_scalar(
        "SELECT text FROM news_item WHERE game_id = $1 AND kind = 'tax' ORDER BY id LIMIT 1",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        line,
        format!(
            "Hour 1: the city collected {} in property tax and upkeep.",
            rules::usd(total)
        )
    );

    // Even a buggy double insert can't land: the ledger's unique index.
    let dup = sqlx::query(
        "INSERT INTO ledger_entry (game_id, player_id, amount, reason, game_hour) VALUES ($1, $2, -1, 'tax', 1)",
    )
    .bind(game_id)
    .bind(ids[0])
    .execute(&pool)
    .await;
    assert!(dup.is_err());
}

#[tokio::test]
async fn charges_stop_at_the_time_limit_and_skip_players_who_are_out() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let start = started_at(&pool, game_id).await;
    game::game_over::flip(&pool, &accounts[2], game_id, start + Duration::seconds(10))
        .await
        .unwrap();
    // 10-minute game, an hour every 2 minutes: hours at 2, 4, 6, 8 (10 is the end itself).
    assert_eq!(
        penalties::charge_game(&pool, game_id, start + Duration::minutes(30))
            .await
            .unwrap(),
        4
    );
    let flipped = player_id(&pool, game_id, &accounts[2]).await;
    assert!(
        charges(&pool, flipped).await.is_empty(),
        "out players don't pay"
    );
    let first = player_id(&pool, game_id, &accounts[0]).await;
    assert_eq!(charges(&pool, first).await.len(), 8);
    let snap = game::snapshot(&pool, &accounts[0], game_id, start + Duration::minutes(9))
        .await
        .unwrap();
    assert_eq!(
        (
            snap.penalties.next_charge_hour,
            snap.penalties.next_charge_at
        ),
        (5, None)
    );

    // A dev game (no limit) keeps charging.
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
    assert_eq!(
        penalties::charge_game(&pool, dev.id, start + Duration::hours(1))
            .await
            .unwrap(),
        30
    );
}

#[tokio::test]
async fn tax_can_put_you_in_debt_and_selling_gets_you_out() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let me = player_id(&pool, game_id, &accounts[1]).await;
    // Over-extended: all-in on a listing, a few dollars left.
    let bbl = listings(&pool, game_id).await[0];
    let now = Utc::now();
    game::act(&pool, &fake, &accounts[1], game_id, bbl, Action::Buy, now)
        .await
        .unwrap();
    sqlx::query("UPDATE game_player SET balance = 10, trade_cooldown_until = NULL WHERE id = $1")
        .bind(me)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO ledger_entry (game_id, player_id, amount, reason) SELECT game_id, id, 10 - (SELECT sum(amount) FROM ledger_entry WHERE player_id = $1), 'buy' FROM game_player WHERE id = $1")
        .bind(me)
        .execute(&pool)
        .await
        .unwrap();
    let start = started_at(&pool, game_id).await;
    let at = start + Duration::seconds(120);
    penalties::charge_game(&pool, game_id, at).await.unwrap();
    let (balance, since): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT balance, in_debt_since FROM game_player WHERE id = $1")
            .bind(me)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(balance < 0);
    assert_eq!(since, Some(at));
    let debt_news: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM news_item WHERE game_id = $1 AND kind = 'debt' AND actor_player_id = $2",
    )
    .bind(game_id)
    .bind(me)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(debt_news, 1);
    // Still in debt next hour: the clock keeps its start, no second debt news.
    penalties::charge_game(&pool, game_id, at + Duration::seconds(120))
        .await
        .unwrap();
    let since2: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT in_debt_since FROM game_player WHERE id = $1")
            .bind(me)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(since2, Some(at));

    // Selling gets you back above $0 and stops the clock.
    game::act(
        &pool,
        &fake,
        &accounts[1],
        game_id,
        bbl,
        Action::Sell,
        at + Duration::seconds(130),
    )
    .await
    .unwrap();
    let (balance, since): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT balance, in_debt_since FROM game_player WHERE id = $1")
            .bind(me)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(balance >= 0);
    assert_eq!(since, None);
    assert_ledger_matches(&pool, game_id).await;
}
