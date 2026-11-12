//! Income (tasks/contracts/economy.md §2b): every `INCOME_INTERVAL` real seconds after the start, each
//! player still in the game is paid `INCOME_RATE` of the worth of what they own (burnt properties earn
//! nothing). Paid by the game-over loop's tick like the penalties: one transaction per tick, with
//! `game.income_ticks_paid` bumped in the same transaction, so a restart never pays a tick twice (and the
//! ledger's unique index backs that up). Missed ticks are caught up, at most `INCOME_MAX_CATCH_UP`.
//! No news (it would flood the feed every 30 s): a `player` event carries the balance changes.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::entities::game::player::Player;
use crate::entities::game::property::{Property, property_columns};
use crate::entities::game::{Game, IN_PROGRESS};
use crate::error::ApiResult;
use crate::game::penalties::pay;
use crate::game::rules::{self, INCOME_INTERVAL, INCOME_MAX_CATCH_UP};
use crate::game::{emit, lock_game};

/// When tick `n` is paid: started_at + n × INCOME_INTERVAL. None before the start.
fn tick_time(game: &Game, n: i32) -> Option<DateTime<Utc>> {
    Some(game.started_at? + INCOME_INTERVAL * n)
}

/// Paid only while the game runs, and only strictly before its time limit (like the penalties).
fn payable(game: &Game, at: DateTime<Utc>) -> bool {
    game.status == IN_PROGRESS && game.ends_at.is_none_or(|ends_at| at < ends_at)
}

/// The last tick due by `now` (0 if none): its time has come and it falls before the time limit.
fn latest_due(game: &Game, now: DateTime<Utc>) -> i32 {
    let Some(started) = game.started_at else {
        return 0;
    };
    let interval = INCOME_INTERVAL.num_milliseconds();
    let mut due = (now - started).num_milliseconds().max(0) / interval;
    if let Some(ends_at) = game.ends_at {
        // The last tick strictly before the end.
        due = due.min(((ends_at - started).num_milliseconds() - 1).max(0) / interval);
    }
    i32::try_from(due).unwrap_or(i32::MAX)
}

/// What every owner would be paid at a tick, from what they own now (foreclosed ones have no owner).
async fn payouts(conn: &mut PgConnection, game_id: Uuid) -> ApiResult<HashMap<Uuid, i64>> {
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 AND owner_player_id IS NOT NULL"
    );
    let owned: Vec<Property> = sqlx::query_as(sql).bind(game_id).fetch_all(conn).await?;
    let mut worth: HashMap<Uuid, i64> = HashMap::new();
    for p in owned.iter().filter(|p| rules::earns_income(p)) {
        *worth.entry(p.owner_player_id.expect("owned")).or_default() += p.worth;
    }
    Ok(worth
        .into_iter()
        .map(|(player, worth)| (player, rules::income(worth)))
        .collect())
}

/// Pays every tick of this game that's due by `now` (the last `INCOME_MAX_CATCH_UP` of them at most),
/// oldest first, one transaction each. Returns how many it paid. Tests call it with a chosen `now`.
pub async fn pay_game(pool: &PgPool, game_id: Uuid, now: DateTime<Utc>) -> ApiResult<i32> {
    let mut paid = 0;
    while pay_next_tick(pool, game_id, now).await? {
        paid += 1;
    }
    Ok(paid)
}

/// Pays the next tick if one is due. Returns whether it did.
async fn pay_next_tick(pool: &PgPool, game_id: Uuid, now: DateTime<Utc>) -> ApiResult<bool> {
    let mut tx = pool.begin().await?;
    // FOR UPDATE: actions hold the game FOR SHARE, so nobody's holdings move mid-payout.
    let game = lock_game(&mut tx, game_id).await?;
    let done: i32 = sqlx::query_scalar("SELECT income_ticks_paid FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    let due = latest_due(&game, now);
    if game.status != IN_PROGRESS || due <= done {
        return Ok(false);
    }
    // After a long outage, skip all but the last few missed ticks.
    let tick = (done + 1).max(due - INCOME_MAX_CATCH_UP + 1);

    let payouts = payouts(&mut tx, game_id).await?;
    let players: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM game_player WHERE game_id = $1 AND out_reason IS NULL ORDER BY id",
    )
    .bind(game_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut paid = Vec::new();
    for player_id in players {
        let amount = payouts.get(&player_id).copied().unwrap_or(0);
        if amount <= 0 {
            continue;
        }
        let balance = pay(
            &mut tx,
            game_id,
            player_id,
            amount,
            "income",
            None,
            Some(tick),
            now,
        )
        .await?;
        paid.push(json!({ "player_id": player_id, "amount": amount, "balance": balance }));
    }
    sqlx::query("UPDATE game SET income_ticks_paid = $2 WHERE id = $1")
        .bind(game_id)
        .bind(tick)
        .execute(&mut *tx)
        .await?;
    let players_paid = paid.len();
    if !paid.is_empty() {
        let player_ids: Vec<&serde_json::Value> = paid.iter().map(|p| &p["player_id"]).collect();
        emit(
            &mut tx,
            game_id,
            "player",
            json!({ "player_ids": player_ids, "income": { "tick": tick, "payouts": paid } }),
        )
        .await?;
    }
    tx.commit().await?;
    tracing::debug!(%game_id, tick, players_paid, "income paid");
    Ok(true)
}

/// The background step (the game-over loop's tick): pays every running game that has a tick due.
pub async fn tick(pool: &PgPool, now: DateTime<Utc>) -> ApiResult<()> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM game WHERE status = 'in_progress' \
         AND started_at + make_interval(secs => $2 * (income_ticks_paid + 1)) <= $1",
    )
    .bind(now)
    .bind(INCOME_INTERVAL.num_seconds() as f64)
    .fetch_all(pool)
    .await?;
    for game_id in due {
        if let Err(err) = pay_game(pool, game_id, now).await {
            tracing::error!(%game_id, error = %err, "paying income failed");
        }
    }
    Ok(())
}

/// The snapshot's `income` block (contract §5).
#[derive(Debug, Serialize)]
pub struct IncomeInfo {
    pub interval_seconds: i64,
    pub rate: f64,
    pub paid_through_tick: i32,
    pub next_at: Option<DateTime<Utc>>,
    pub my_next_amount: i64,
}

pub async fn info(conn: &mut PgConnection, game: &Game, me: &Player) -> ApiResult<IncomeInfo> {
    let done: i32 = sqlx::query_scalar("SELECT income_ticks_paid FROM game WHERE id = $1")
        .bind(game.id)
        .fetch_one(&mut *conn)
        .await?;
    let my_next_amount = if me.out_reason.is_some() {
        0
    } else {
        payouts(conn, game.id)
            .await?
            .get(&me.id)
            .copied()
            .unwrap_or(0)
    };
    Ok(IncomeInfo {
        interval_seconds: INCOME_INTERVAL.num_seconds(),
        rate: rules::INCOME_RATE,
        paid_through_tick: done,
        next_at: tick_time(game, done + 1).filter(|at| payable(game, *at)),
        my_next_amount,
    })
}
