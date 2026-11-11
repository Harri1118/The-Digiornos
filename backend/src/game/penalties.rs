//! Penalties (tasks/contracts/economy.md §2): every in-game hour each player still in the game pays
//! property tax and upkeep on what they own. Charged by the game-over loop's tick, one transaction per
//! game-hour, with `game.penalty_hours_charged` bumped in the same transaction: a restart never charges
//! an hour twice or skips one (and the ledger's unique index backs that up).
//! `pay` is also how auctions move money, so `in_debt_since` is set and cleared in one place.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::property::{Property, property_columns};
use crate::entities::game::{Game, IN_PROGRESS};
use crate::error::ApiResult;
use crate::game::rules::{self, usd};
use crate::game::{emit, lock_game, post_news};

/// Moves money for one player: the balance, its ledger row, and the debt clock (set when the balance
/// goes below $0, cleared when it's back to $0 or more). Posts the debt news when this payment is what
/// put them in debt. Returns the new balance.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn pay(
    tx: &mut PgConnection,
    game_id: Uuid,
    player_id: Uuid,
    amount: i64,
    reason: &str,
    bbl: Option<i64>,
    game_hour: Option<i32>,
    now: DateTime<Utc>,
) -> ApiResult<i64> {
    let (balance, went_into_debt, name, duration): (i64, bool, String, Option<i32>) = sqlx::query_as(
        "WITH old AS (SELECT in_debt_since FROM game_player WHERE id = $1), \
         new AS ( \
            UPDATE game_player gp SET balance = gp.balance + $2, \
                in_debt_since = CASE WHEN gp.balance + $2 < 0 THEN COALESCE(gp.in_debt_since, $3) END \
            WHERE gp.id = $1 RETURNING gp.balance, gp.account_id, gp.character) \
         SELECT new.balance, (SELECT in_debt_since FROM old) IS NULL AND new.balance < 0, \
                COALESCE(pr.display_name, a.username), (SELECT duration_minutes FROM game WHERE id = $4) \
         FROM new JOIN account a ON a.id = new.account_id LEFT JOIN profile pr ON pr.id = new.character",
    )
    .bind(player_id)
    .bind(amount)
    .bind(now)
    .bind(game_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO ledger_entry (game_id, player_id, amount, reason, bbl, game_hour) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(game_id)
    .bind(player_id)
    .bind(amount)
    .bind(reason)
    .bind(bbl)
    .bind(game_hour)
    .execute(&mut *tx)
    .await?;
    if went_into_debt {
        let text = format!(
            "{name} is in debt ({}): out of the game in {} unless they get back above $0.",
            usd(balance),
            rules::duration_text(rules::debt_limit(duration))
        );
        post_news(tx, game_id, "debt", &text, Some(player_id), None).await?;
    }
    Ok(balance)
}

/// When hour `hour` is charged: started_at + hour in-game hours. None before the start.
fn charge_time(game: &Game, hour: i32) -> Option<DateTime<Utc>> {
    let started = game.started_at?;
    Some(started + Duration::seconds(i64::from(game.seconds_per_game_hour) * i64::from(hour)))
}

/// Charged only while the game runs, and only strictly before its time limit.
fn chargeable(game: &Game, at: DateTime<Utc>) -> bool {
    game.status == IN_PROGRESS && game.ends_at.is_none_or(|ends_at| at < ends_at)
}

/// One player's bill for the next hour, at what they own now.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Bill {
    pub tax: i64,
    pub upkeep: i64,
}

/// Every owner's bill in this game, from the properties they own now (foreclosed ones have no owner).
async fn bills(conn: &mut PgConnection, game_id: Uuid) -> ApiResult<HashMap<Uuid, Bill>> {
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 AND owner_player_id IS NOT NULL"
    );
    let owned: Vec<Property> = sqlx::query_as(sql).bind(game_id).fetch_all(conn).await?;
    let mut bills: HashMap<Uuid, Bill> = HashMap::new();
    for p in &owned {
        let bill = bills.entry(p.owner_player_id.expect("owned")).or_default();
        bill.tax += rules::property_tax(p);
        bill.upkeep += rules::upkeep(p);
    }
    Ok(bills)
}

/// Charges every hour of this game that's due by `now`, oldest first, one transaction each.
/// Returns how many hours it charged. Tests call it with a chosen `now`.
pub async fn charge_game(pool: &PgPool, game_id: Uuid, now: DateTime<Utc>) -> ApiResult<i32> {
    let mut charged = 0;
    while charge_next_hour(pool, game_id, now).await? {
        charged += 1;
    }
    Ok(charged)
}

/// Charges the next hour if it's due. Returns whether it did.
async fn charge_next_hour(pool: &PgPool, game_id: Uuid, now: DateTime<Utc>) -> ApiResult<bool> {
    let mut tx = pool.begin().await?;
    // FOR UPDATE: actions hold the game FOR SHARE, so nobody's balance moves mid-charge.
    let game = lock_game(&mut tx, game_id).await?;
    let done: i32 = sqlx::query_scalar("SELECT penalty_hours_charged FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    let hour = done + 1;
    match charge_time(&game, hour) {
        Some(at) if at <= now && chargeable(&game, at) => {}
        _ => return Ok(false),
    }

    let bills = bills(&mut tx, game_id).await?;
    let sql = concat!(
        "SELECT ",
        player_columns!(),
        player_from!(),
        "WHERE gp.game_id = $1 AND gp.out_reason IS NULL ORDER BY gp.id"
    );
    let players: Vec<Player> = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_all(&mut *tx)
        .await?;
    let mut charges = Vec::new();
    let mut total = 0;
    for player in &players {
        let bill = bills.get(&player.id).copied().unwrap_or_default();
        if bill == Bill::default() {
            continue;
        }
        let mut balance = player.balance;
        for (amount, reason) in [(bill.tax, "tax"), (bill.upkeep, "upkeep")] {
            if amount > 0 {
                balance = pay(
                    &mut tx,
                    game_id,
                    player.id,
                    -amount,
                    reason,
                    None,
                    Some(hour),
                    now,
                )
                .await?;
            }
        }
        total += bill.tax + bill.upkeep;
        let in_debt_since: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT in_debt_since FROM game_player WHERE id = $1")
                .bind(player.id)
                .fetch_one(&mut *tx)
                .await?;
        charges.push(json!({
            "player_id": player.id, "tax": bill.tax, "upkeep": bill.upkeep,
            "balance": balance, "in_debt_since": in_debt_since,
        }));
    }
    sqlx::query("UPDATE game SET penalty_hours_charged = $2 WHERE id = $1")
        .bind(game_id)
        .bind(hour)
        .execute(&mut *tx)
        .await?;
    if total > 0 {
        let text = format!(
            "Hour {hour}: the city collected {} in property tax and upkeep.",
            usd(total)
        );
        post_news(&mut tx, game_id, "tax", &text, None, None).await?;
    }
    let players_charged = charges.len();
    emit(
        &mut tx,
        game_id,
        "penalty",
        json!({ "hour": hour, "total": total, "charges": charges }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%game_id, hour, total, players_charged, "penalties charged");
    Ok(true)
}

/// The background step (the game-over loop's tick): charges every running game that has an hour due.
pub async fn tick(pool: &PgPool, now: DateTime<Utc>) -> ApiResult<()> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM game WHERE status = 'in_progress' \
         AND started_at + make_interval(secs => seconds_per_game_hour * (penalty_hours_charged + 1)) <= $1",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    for game_id in due {
        match charge_game(pool, game_id, now).await {
            Ok(_) => {} // "penalties charged" is logged per hour by charge_next_hour
            Err(err) => tracing::error!(%game_id, error = %err, "charging penalties failed"),
        }
    }
    Ok(())
}

/// The snapshot's `penalties` block (contract §5).
#[derive(Debug, Serialize)]
pub struct PenaltyInfo {
    pub tax_rate_per_hour: f64,
    pub upkeep_base_per_hour: i64,
    pub upkeep_per_burn_per_hour: i64,
    pub disrepair_upkeep_multiplier: i64,
    pub charged_through_hour: i32,
    pub next_charge_hour: i32,
    pub next_charge_at: Option<DateTime<Utc>>,
    pub my_next_tax: i64,
    pub my_next_upkeep: i64,
    pub debt_limit_seconds: i64,
    pub my_out_at: Option<DateTime<Utc>>,
}

pub async fn info(conn: &mut PgConnection, game: &Game, me: &Player) -> ApiResult<PenaltyInfo> {
    let done: i32 = sqlx::query_scalar("SELECT penalty_hours_charged FROM game WHERE id = $1")
        .bind(game.id)
        .fetch_one(&mut *conn)
        .await?;
    let next = done + 1;
    let debt_limit = rules::debt_limit(game.duration_minutes);
    let bill = bills(conn, game.id)
        .await?
        .get(&me.id)
        .copied()
        .unwrap_or_default();
    Ok(PenaltyInfo {
        tax_rate_per_hour: rules::TAX_RATE_PER_HOUR,
        upkeep_base_per_hour: rules::UPKEEP_BASE,
        upkeep_per_burn_per_hour: rules::UPKEEP_PER_BURN,
        disrepair_upkeep_multiplier: rules::DISREPAIR_UPKEEP_MULTIPLIER,
        charged_through_hour: done,
        next_charge_hour: next,
        next_charge_at: charge_time(game, next).filter(|at| chargeable(game, *at)),
        my_next_tax: bill.tax,
        my_next_upkeep: bill.upkeep,
        debt_limit_seconds: debt_limit.num_seconds(),
        my_out_at: me.in_debt_since.map(|since| since + debt_limit),
    })
}
