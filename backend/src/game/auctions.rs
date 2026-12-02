//! Auctions (tasks/contracts/economy.md §1): public only (everyone in the game sees every bid), 60
//! seconds, bids must beat the high bid, players can pass. An auction closes at `ends_at` (the game-over loop's tick),
//! as soon as everyone but the high bidder has passed, or when the game ends. Settling moves the
//! property and the money; the winner pays even if that takes them below $0.
//!
//! Locks, always in this order: the game (FOR SHARE; ending takes it FOR UPDATE), the auction, the
//! players involved (sorted by id, in one statement), the property.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    address_of, emit, find_game, load_player, load_property, member_id, not_in_game, post_news,
};
use crate::entities::account::Account;
use crate::entities::game::player::{JAILED, Player};
use crate::entities::game::{Game, game_columns};
use crate::error::{ApiError, ApiResult};
use crate::game::game_over::refuse_unless_running;
use crate::game::penalties::pay;
use crate::game::rules::{self, AUCTION_SECONDS, JAIL_MESSAGE, usd};
use crate::parcel_api::ParcelApi;

pub const LIVE: &str = "live";
pub const SOLD: &str = "sold";
pub const NO_BIDS: &str = "no_bids";
pub const CANCELLED: &str = "cancelled";

#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    id: Uuid,
    game_id: Uuid,
    bbl: i64,
    address: String,
    seller_player_id: Uuid,
    status: String,
    opening_price: i64,
    started_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    winner_player_id: Option<Uuid>,
    final_amount: Option<i64>,
}

macro_rules! auction_columns {
    () => {
        "id, game_id, bbl, address, seller_player_id, status, opening_price, started_at, ends_at, \
         winner_player_id, final_amount"
    };
}

impl Row {
    /// Live and still before its end (the tick may not have closed it yet).
    fn open(&self, now: DateTime<Utc>) -> bool {
        self.status == LIVE && now < self.ends_at
    }
    fn closed_error(&self) -> ApiError {
        ApiError::conflict(format!("The auction for {} has closed.", self.address))
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Bid {
    pub player_id: Uuid,
    pub amount: i64,
    pub at: DateTime<Utc>,
}

/// The caller's side of an auction.
#[derive(Debug, Serialize)]
pub struct Me {
    pub passed: bool,
    pub can_bid: bool,
    pub max_bid: i64,
}

/// An auction as one player may see it (contract §1, "The Auction object").
#[derive(Debug, Serialize)]
pub struct Auction {
    pub id: Uuid,
    pub bbl: i64,
    pub address: String,
    pub seller_player_id: Uuid,
    pub status: String,
    pub opening_price: i64,
    pub started_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub high_bid: Option<Bid>,
    pub min_bid: Option<i64>,
    pub bid_count: i64,
    pub bids: Vec<Bid>,
    pub passed_player_ids: Vec<Uuid>,
    pub winner_player_id: Option<Uuid>,
    pub final_amount: Option<i64>,
    pub me: Me,
}

#[derive(Debug, Serialize)]
pub struct AuctionResult {
    pub message: String,
    pub auction: Auction,
}

// ---- reads ----

async fn bids(conn: &mut PgConnection, auction_id: Uuid) -> ApiResult<Vec<Bid>> {
    // Every bid beats the one before, so highest first is also newest first.
    Ok(sqlx::query_as(
        "SELECT bidder_player_id AS player_id, amount, at FROM bid WHERE auction_id = $1 AND voided_at IS NULL \
         ORDER BY amount DESC, at DESC",
    )
    .bind(auction_id)
    .fetch_all(conn)
    .await?)
}

async fn high_bid(conn: &mut PgConnection, auction_id: Uuid) -> ApiResult<Option<Bid>> {
    Ok(bids(conn, auction_id).await?.into_iter().next())
}

async fn passed(conn: &mut PgConnection, auction_id: Uuid) -> ApiResult<Vec<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT player_id FROM auction_pass WHERE auction_id = $1 ORDER BY at, player_id",
    )
    .bind(auction_id)
    .fetch_all(conn)
    .await?)
}

/// The most this player may bid (the anti-dumping cap): cash + the worth of what they own − their
/// high bids in the game's other live auctions. Can be negative.
pub async fn bidding_power(
    conn: &mut PgConnection,
    player_id: Uuid,
    except_auction: Option<Uuid>,
) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT (gp.balance \
            + COALESCE((SELECT sum(worth) FROM game_property WHERE game_id = gp.game_id AND owner_player_id = gp.id), 0) \
            - COALESCE((SELECT sum(top.amount) FROM ( \
                  SELECT DISTINCT ON (b.auction_id) b.bidder_player_id, b.amount \
                  FROM bid b JOIN auction a ON a.id = b.auction_id \
                  WHERE a.game_id = gp.game_id AND a.status = 'live' AND a.id IS DISTINCT FROM $2 AND b.voided_at IS NULL \
                  ORDER BY b.auction_id, b.amount DESC) top \
               WHERE top.bidder_player_id = gp.id), 0))::bigint \
         FROM game_player gp WHERE gp.id = $1",
    )
    .bind(player_id)
    .bind(except_auction)
    .fetch_one(conn)
    .await?)
}

/// Builds `me`'s view of an auction (everyone sees the bids and passes; `me` is the caller's side).
async fn view(
    conn: &mut PgConnection,
    row: &Row,
    me: &Player,
    now: DateTime<Utc>,
) -> ApiResult<Auction> {
    let bids = bids(&mut *conn, row.id).await?;
    let passed_ids = passed(&mut *conn, row.id).await?;
    let high = bids.first().cloned();
    let open = row.open(now);
    let has_passed = passed_ids.contains(&me.id);
    let max_bid = bidding_power(&mut *conn, me.id, Some(row.id)).await?.max(0);
    let can_bid = open
        && me.id != row.seller_player_id
        && me.status != JAILED
        && me.out_reason.is_none()
        && !has_passed
        && high.as_ref().is_none_or(|h| h.player_id != me.id);
    let min_bid = open.then(|| high.as_ref().map_or(row.opening_price, |h| h.amount) + 1);
    Ok(Auction {
        id: row.id,
        bbl: row.bbl,
        address: row.address.clone(),
        seller_player_id: row.seller_player_id,
        status: row.status.clone(),
        opening_price: row.opening_price,
        started_at: row.started_at,
        ends_at: row.ends_at,
        bid_count: bids.len() as i64,
        high_bid: high,
        min_bid,
        passed_player_ids: passed_ids,
        bids,
        winner_player_id: row.winner_player_id,
        final_amount: row.final_amount,
        me: Me {
            passed: has_passed,
            can_bid,
            max_bid,
        },
    })
}

async fn load(
    conn: &mut PgConnection,
    game_id: Uuid,
    auction_id: Uuid,
    lock: bool,
) -> ApiResult<Row> {
    let sql = if lock {
        concat!(
            "SELECT ",
            auction_columns!(),
            " FROM auction WHERE id = $1 AND game_id = $2 FOR UPDATE"
        )
    } else {
        concat!(
            "SELECT ",
            auction_columns!(),
            " FROM auction WHERE id = $1 AND game_id = $2"
        )
    };
    sqlx::query_as(sql)
        .bind(auction_id)
        .bind(game_id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| ApiError::not_found("No such auction."))
}

/// Locks these players (sorted by id, one statement: no deadlocks between auctions).
async fn lock_players(conn: &mut PgConnection, ids: &[Uuid]) -> ApiResult<()> {
    sqlx::query("SELECT id FROM game_player WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(ids)
        .fetch_all(conn)
        .await?;
    Ok(())
}

// ---- the checks every action shares ----

/// 404 game → 403 member → 409 lobby / over, before any lock.
async fn precheck(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Uuid> {
    let game = find_game(pool, game_id).await?;
    let me_id = member_id(pool, game_id, account).await?;
    refuse_unless_running(&game, now)?;
    Ok(me_id)
}

/// Opens the action's transaction: the game FOR SHARE (it can't end mid-action), checked again,
/// and the caller, who must still be in the game (409 when out).
async fn begin(
    pool: &PgPool,
    game_id: Uuid,
    me_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<(Transaction<'static, Postgres>, Player)> {
    let mut tx = pool.begin().await?;
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR SHARE"
    );
    let game: Game = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    refuse_unless_running(&game, now)?;
    let me = load_player(&mut tx, me_id, false).await?;
    if me.out_reason.is_some() {
        return Err(ApiError::conflict("You're out of this game."));
    }
    Ok((tx, me))
}

// ---- actions ----

/// POST /games/:id/auctions: the caller puts a property they own up for (public) auction.
pub async fn start(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    bbl: i64,
    now: DateTime<Utc>,
) -> ApiResult<AuctionResult> {
    let me_id = precheck(pool, account, game_id, now).await?;
    // Static, so looked up before any lock; stored on the auction for every later message.
    let address = address_of(parcels, game_id, bbl).await;
    let (mut tx, _) = begin(pool, game_id, me_id, now).await?;
    let me = load_player(&mut tx, me_id, true).await?;
    let Some(property) = load_property(&mut tx, game_id, bbl, true).await? else {
        return Err(not_in_game(&mut tx, game_id, bbl, &address).await?);
    };
    rules::start_auction(&me, &property, &address).map_err(ApiError::conflict)?;

    let sql = concat!(
        "INSERT INTO auction (game_id, bbl, address, seller_player_id, visibility, opening_price, started_at, ends_at) \
         VALUES ($1, $2, $3, $4, 'public', $5, $6, $7) RETURNING ",
        auction_columns!()
    );
    let row: Row = sqlx::query_as(sql)
        .bind(game_id)
        .bind(bbl)
        .bind(&address)
        .bind(me.id)
        .bind(property.worth)
        .bind(now)
        .bind(now + Duration::seconds(AUCTION_SECONDS))
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("UPDATE game_property SET on_auction = true WHERE game_id = $1 AND bbl = $2")
        .bind(game_id)
        .bind(bbl)
        .execute(&mut *tx)
        .await?;
    let text = format!("{} put {address} up for auction.", me.name);
    post_news(&mut tx, game_id, "auction", &text, Some(me.id), Some(bbl)).await?;
    emit(
        &mut tx,
        game_id,
        "auction",
        json!({
            "action": "started", "auction_id": row.id, "bbl": bbl, "seller_player_id": me.id,
            "opening_price": row.opening_price, "ends_at": row.ends_at,
        }),
    )
    .await?;
    emit(
        &mut tx,
        game_id,
        "property",
        json!({ "bbl": bbl, "owner_player_id": me.id, "on_auction": true }),
    )
    .await?;
    let auction = view(&mut tx, &row, &me, now).await?;
    tx.commit().await?;
    tracing::info!(
        %game_id,
        auction_id = %row.id,
        bbl,
        seller_player_id = %me.id,
        opening_price = row.opening_price,
        "auction started"
    );
    Ok(AuctionResult {
        message: format!("{address} is up for auction."),
        auction,
    })
}

/// The checks a bidder and a passer share: open, not the seller, not jailed, not passed already.
fn may_take_part(
    row: &Row,
    me: &Player,
    has_passed: bool,
    now: DateTime<Utc>,
    own: &str,
    already_passed: &str,
) -> ApiResult<()> {
    if !row.open(now) {
        return Err(row.closed_error());
    }
    if me.id == row.seller_player_id {
        return Err(ApiError::conflict(own));
    }
    if me.status == JAILED {
        return Err(ApiError::conflict(JAIL_MESSAGE));
    }
    if has_passed {
        return Err(ApiError::conflict(already_passed));
    }
    Ok(())
}

/// POST /games/:id/auctions/:aid/bids
pub async fn bid(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    auction_id: Uuid,
    amount: i64,
    now: DateTime<Utc>,
) -> ApiResult<AuctionResult> {
    if amount <= 0 {
        return Err(ApiError::bad_request(
            "Bid a whole number of dollars above $0.",
        ));
    }
    let me_id = precheck(pool, account, game_id, now).await?;
    let (mut tx, _) = begin(pool, game_id, me_id, now).await?;
    let row = load(&mut tx, game_id, auction_id, true).await?;
    lock_players(&mut tx, &[me_id]).await?;
    let me = load_player(&mut tx, me_id, false).await?;
    let has_passed = passed(&mut tx, row.id).await?.contains(&me.id);
    may_take_part(
        &row,
        &me,
        has_passed,
        now,
        "You can't bid on your own auction.",
        "You passed on this auction.",
    )?;
    let high = high_bid(&mut tx, row.id).await?;
    if high.as_ref().is_some_and(|h| h.player_id == me.id) {
        return Err(ApiError::conflict("You're already the high bidder."));
    }
    let floor = high.as_ref().map_or(row.opening_price, |h| h.amount);
    if amount <= floor {
        return Err(ApiError::conflict(format!("Bid more than {}.", usd(floor))));
    }
    let power = bidding_power(&mut tx, me.id, Some(row.id)).await?;
    if amount > power {
        return Err(ApiError::conflict(format!(
            "You can bid at most {}: your cash plus your properties' worth, minus your leading bids elsewhere.",
            usd(power.max(0))
        )));
    }

    let at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO bid (auction_id, bidder_player_id, amount, at) VALUES ($1, $2, $3, $4) RETURNING at",
    )
    .bind(row.id)
    .bind(me.id)
    .bind(amount)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    emit(
        &mut tx,
        game_id,
        "bid",
        json!({ "auction_id": row.id, "bbl": row.bbl, "player_id": me.id, "amount": amount, "at": at }),
    )
    .await?;
    let text = format!("{} bid {} on {}.", me.name, usd(amount), row.address);
    post_news(
        &mut tx,
        game_id,
        "auction",
        &text,
        Some(me.id),
        Some(row.bbl),
    )
    .await?;
    let auction = view(&mut tx, &row, &me, now).await?;
    tx.commit().await?;
    Ok(AuctionResult {
        message: format!("You bid {} on {}.", usd(amount), row.address),
        auction,
    })
}

/// POST /games/:id/auctions/:aid/pass. Closes the auction if everyone but the high bidder has passed.
pub async fn pass(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    auction_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<AuctionResult> {
    let me_id = precheck(pool, account, game_id, now).await?;
    let (mut tx, _) = begin(pool, game_id, me_id, now).await?;
    let row = load(&mut tx, game_id, auction_id, true).await?;
    let high = high_bid(&mut tx, row.id).await?;
    // Everyone this pass may pay or pay out, locked up front (sorted) in case it closes the auction.
    let mut involved = vec![me_id, row.seller_player_id];
    involved.extend(high.as_ref().map(|h| h.player_id));
    lock_players(&mut tx, &involved).await?;
    let me = load_player(&mut tx, me_id, false).await?;
    let has_passed = passed(&mut tx, row.id).await?.contains(&me.id);
    may_take_part(
        &row,
        &me,
        has_passed,
        now,
        "You can't pass on your own auction.",
        "You already passed on this auction.",
    )?;
    if high.as_ref().is_some_and(|h| h.player_id == me.id) {
        return Err(ApiError::conflict(
            "You're the high bidder: you can't pass.",
        ));
    }

    sqlx::query("INSERT INTO auction_pass (auction_id, player_id, at) VALUES ($1, $2, $3)")
        .bind(row.id)
        .bind(me.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    emit(
        &mut tx,
        game_id,
        "auction",
        json!({ "action": "passed", "auction_id": row.id, "bbl": row.bbl, "player_id": me.id }),
    )
    .await?;

    // Eligible bidders who haven't passed, other than the high bidder: none left → it's over.
    let waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game_player gp \
         WHERE gp.game_id = $1 AND gp.id <> $2 AND gp.status <> 'jailed' AND gp.out_reason IS NULL \
           AND gp.id IS DISTINCT FROM $3 \
           AND NOT EXISTS (SELECT 1 FROM auction_pass WHERE auction_id = $4 AND player_id = gp.id)",
    )
    .bind(game_id)
    .bind(row.seller_player_id)
    .bind(high.as_ref().map(|h| h.player_id))
    .bind(row.id)
    .fetch_one(&mut *tx)
    .await?;
    let mut message = format!("You passed on {}.", row.address);
    let row = if waiting == 0 {
        message += " Everyone's passed: the auction is closed.";
        settle(&mut tx, &row, now).await?
    } else {
        row
    };
    let auction = view(&mut tx, &row, &me, now).await?;
    tx.commit().await?;
    Ok(AuctionResult { message, auction })
}

/// GET /games/:id/auctions/:aid (works after the end, until teardown).
pub async fn get(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    auction_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Auction> {
    find_game(pool, game_id).await?;
    let me_id = member_id(pool, game_id, account).await?;
    let mut conn = pool.acquire().await?;
    let me = load_player(&mut conn, me_id, false).await?;
    let row = load(&mut conn, game_id, auction_id, false).await?;
    view(&mut conn, &row, &me, now).await
}

/// The snapshot's `auctions`: every live one, as `me` sees it.
pub async fn for_snapshot(
    conn: &mut PgConnection,
    game_id: Uuid,
    me: &Player,
    now: DateTime<Utc>,
) -> ApiResult<Vec<Auction>> {
    let sql = concat!(
        "SELECT ",
        auction_columns!(),
        " FROM auction WHERE game_id = $1 AND status = 'live' ORDER BY started_at, id"
    );
    let rows: Vec<Row> = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_all(&mut *conn)
        .await?;
    let mut auctions = Vec::new();
    for row in &rows {
        auctions.push(view(&mut *conn, row, me, now).await?);
    }
    Ok(auctions)
}

// ---- closing ----

/// Settles an auction in the caller's transaction (the auction row is locked): sold to the high
/// bidder, who pays even into debt, or no bids. Returns the closed row.
async fn settle(tx: &mut PgConnection, row: &Row, now: DateTime<Utc>) -> ApiResult<Row> {
    let high = high_bid(&mut *tx, row.id).await?;
    let mut involved = vec![row.seller_player_id];
    involved.extend(high.as_ref().map(|h| h.player_id));
    lock_players(&mut *tx, &involved).await?;
    let (status, winner, amount) = match &high {
        Some(h) => (SOLD, Some(h.player_id), Some(h.amount)),
        None => (NO_BIDS, None, None),
    };
    let owner = winner.unwrap_or(row.seller_player_id);
    sqlx::query(
        // The winner starts the insurance waiting period with a claim of their own; a seller who
        // keeps it (no bids) keeps their clock and their claim.
        "UPDATE game_property SET owner_player_id = $3, on_auction = false, \
         acquired_at = CASE WHEN owner_player_id IS DISTINCT FROM $3 THEN $4 ELSE acquired_at END, \
         insurance_claimed = insurance_claimed AND owner_player_id IS NOT DISTINCT FROM $3 \
         WHERE game_id = $1 AND bbl = $2",
    )
    .bind(row.game_id)
    .bind(row.bbl)
    .bind(owner)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let sql = concat!(
        "UPDATE auction SET status = $2, winner_player_id = $3, final_amount = $4 WHERE id = $1 RETURNING ",
        auction_columns!()
    );
    let closed: Row = sqlx::query_as(sql)
        .bind(row.id)
        .bind(status)
        .bind(winner)
        .bind(amount)
        .fetch_one(&mut *tx)
        .await?;

    match (&high, winner) {
        (Some(h), Some(winner_id)) => {
            let name = load_player(&mut *tx, winner_id, false).await?.name;
            let text = format!(
                "{name} won {} at auction for {}.",
                row.address,
                usd(h.amount)
            );
            post_news(
                tx,
                row.game_id,
                "sale",
                &text,
                Some(winner_id),
                Some(row.bbl),
            )
            .await?;
            // The sale news first, then (if this put the winner in debt) the debt news.
            pay(
                tx,
                row.game_id,
                winner_id,
                -h.amount,
                "auction_purchase",
                Some(row.bbl),
                None,
                now,
            )
            .await?;
            pay(
                tx,
                row.game_id,
                row.seller_player_id,
                h.amount,
                "auction_sale",
                Some(row.bbl),
                None,
                now,
            )
            .await?;
        }
        _ => {
            let text = format!("The auction for {} closed with no bids.", row.address);
            post_news(
                tx,
                row.game_id,
                "auction",
                &text,
                Some(row.seller_player_id),
                Some(row.bbl),
            )
            .await?;
        }
    }
    emit(
        tx,
        row.game_id,
        "auction",
        json!({
            "action": "closed", "auction_id": row.id, "bbl": row.bbl,
            "seller_player_id": row.seller_player_id, "status": status,
            "winner_player_id": winner, "final_amount": amount,
        }),
    )
    .await?;
    emit(
        tx,
        row.game_id,
        "property",
        json!({ "bbl": row.bbl, "owner_player_id": owner, "on_auction": false }),
    )
    .await?;
    emit(tx, row.game_id, "player", json!({ "player_ids": involved })).await?;
    // In the caller's transaction (on time, all passed, or the game ending).
    tracing::info!(
        game_id = %row.game_id,
        auction_id = %row.id,
        bbl = row.bbl,
        outcome = status,
        winner_player_id = winner.map(tracing::field::display),
        final_amount = amount,
        "auction closed"
    );
    Ok(closed)
}

/// Settles every live auction of a game, as they stand (the game is ending: game_over.rs calls
/// this in its transaction, before the standings).
pub(crate) async fn settle_all(
    tx: &mut PgConnection,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let sql = concat!(
        "SELECT ",
        auction_columns!(),
        " FROM auction WHERE game_id = $1 AND status = 'live' ORDER BY id FOR UPDATE"
    );
    let rows: Vec<Row> = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_all(&mut *tx)
        .await?;
    for row in &rows {
        settle(&mut *tx, row, now).await?;
    }
    Ok(())
}

/// Closes one auction whose time is up, if it's still live. Returns whether it did.
pub async fn close_if_due(pool: &PgPool, auction_id: Uuid, now: DateTime<Utc>) -> ApiResult<bool> {
    let mut tx = pool.begin().await?;
    let game_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT g.id FROM auction a JOIN game g ON g.id = a.game_id WHERE a.id = $1 FOR SHARE OF g",
    )
    .bind(auction_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(game_id) = game_id else {
        return Ok(false);
    };
    let row = load(&mut tx, game_id, auction_id, true).await?;
    if row.status != LIVE || row.ends_at > now {
        return Ok(false);
    }
    settle(&mut tx, &row, now).await?;
    tx.commit().await?;
    Ok(true)
}

/// The background step (the game-over loop's tick): closes every auction whose time is up.
pub async fn tick(pool: &PgPool, now: DateTime<Utc>) -> ApiResult<()> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM auction a JOIN game g ON g.id = a.game_id \
         WHERE a.status = 'live' AND a.ends_at <= $1 AND g.status = 'in_progress' ORDER BY a.ends_at",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    for auction_id in due {
        match close_if_due(pool, auction_id, now).await {
            Ok(_) => {} // "auction closed" is logged by settle
            Err(err) => tracing::error!(%auction_id, error = %err, "closing an auction failed"),
        }
    }
    Ok(())
}

// ---- a player goes out ----

/// A player just went out (Flip, or in debt past the limit): in the caller's transaction (which
/// holds the game FOR UPDATE and set `out_reason`), their live auctions are cancelled, their bids in
/// other live auctions are void (the high bid falls back to the next valid one), and every property
/// they own goes back on the market as a listing, upgrades and all (worth, vested, uninsured, apy, health, burns).
pub(crate) async fn release_out_player(
    tx: &mut PgConnection,
    game_id: Uuid,
    player_id: Uuid,
    name: &str,
    now: DateTime<Utc>,
) -> ApiResult<Vec<i64>> {
    // Their own auctions: cancelled; the property is released with the rest below.
    let sql = concat!(
        "SELECT ",
        auction_columns!(),
        " FROM auction WHERE game_id = $1 AND status = 'live' ORDER BY id FOR UPDATE"
    );
    let live: Vec<Row> = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_all(&mut *tx)
        .await?;
    for row in live.iter().filter(|r| r.seller_player_id == player_id) {
        sqlx::query("UPDATE auction SET status = $2 WHERE id = $1")
            .bind(row.id)
            .bind(CANCELLED)
            .execute(&mut *tx)
            .await?;
        emit(
            tx,
            game_id,
            "auction",
            json!({
                "action": "cancelled", "auction_id": row.id, "bbl": row.bbl,
                "seller_player_id": player_id, "reason": "seller_out",
            }),
        )
        .await?;
    }
    // Their bids elsewhere: void.
    for row in live.iter().filter(|r| r.seller_player_id != player_id) {
        let voided = sqlx::query(
            "UPDATE bid SET voided_at = $3 WHERE auction_id = $1 AND bidder_player_id = $2 AND voided_at IS NULL",
        )
        .bind(row.id)
        .bind(player_id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if voided == 0 {
            continue;
        }
        let high = high_bid(&mut *tx, row.id).await?;
        emit(
            tx,
            game_id,
            "auction",
            json!({
                "action": "bids_voided", "auction_id": row.id, "bbl": row.bbl,
                "player_id": player_id, "high_bid": high,
            }),
        )
        .await?;
    }
    // Their properties: back on the market as listings, as they are.
    let released: Vec<i64> = sqlx::query_scalar(
        "UPDATE game_property SET owner_player_id = NULL, on_auction = false, listed_at = $3, acquired_at = NULL, \
         insurance_claimed = false \
         WHERE game_id = $1 AND owner_player_id = $2 AND NOT foreclosed RETURNING bbl",
    )
    .bind(game_id)
    .bind(player_id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    if !released.is_empty() {
        let text = match released.len() {
            1 => format!("{name}'s property went back on the market."),
            n => format!("{name}'s {n} properties went back on the market."),
        };
        post_news(tx, game_id, "market", &text, Some(player_id), None).await?;
        emit(
            tx,
            game_id,
            "property",
            json!({ "market": { "added": released, "removed": [] }, "released_by": player_id }),
        )
        .await?;
    }
    Ok(released)
}
