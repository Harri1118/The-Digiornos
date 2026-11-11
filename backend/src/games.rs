//! Games: create, join, start, list, snapshot, and the property actions. The service layer shared
//! by REST (now) and MCP (phase 4). Every action runs in one transaction with row locks.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::property::{Property, property_columns};
use crate::entities::game::{ENDED, Game, LOBBY, game_columns};
use crate::entities::parcel::property::Parcel;
use crate::error::{ApiError, ApiResult};
use crate::game_over::{self, Standing};
use crate::market;
use crate::parcelAPI::ParcelApi;
use crate::rules::{self, Outcome};

/// After a buy or sell, that player (only) waits this long before the next one.
pub const TRADE_COOLDOWN: Duration = Duration::minutes(3);

// ---- create / list / join / start ----

/// Default game length when `POST /games` doesn't say: 10 minutes for now.
pub const DEFAULT_DURATION_MINUTES: i32 = 10;

#[derive(Debug, Default, Deserialize)]
pub struct NewGame {
    pub property_count: Option<i32>,
    pub starting_balance: Option<i64>,
    pub price_scale: Option<i32>,
    pub duration_minutes: Option<i32>,
    pub seconds_per_game_hour: Option<i32>,
    /// Dev game: no time limit (`duration_minutes` stored as NULL), for testing.
    #[serde(default)]
    pub dev: bool,
}

pub async fn create_game(pool: &PgPool, host: &Account, new: NewGame) -> ApiResult<Game> {
    let property_count = new.property_count.unwrap_or(10);
    let starting_balance = new.starting_balance.unwrap_or(100_000);
    let price_scale = new.price_scale.unwrap_or(100);
    // 10-minute games for now (the user's call); longer ones later, by passing duration_minutes.
    // A dev game has no time limit (NULL), whatever duration_minutes says.
    let duration_minutes =
        (!new.dev).then(|| new.duration_minutes.unwrap_or(DEFAULT_DURATION_MINUTES));
    let seconds_per_game_hour = new.seconds_per_game_hour.unwrap_or(120);
    if property_count < 0 {
        return Err(ApiError::bad_request("property_count can't be negative"));
    }
    if starting_balance <= 0
        || price_scale <= 0
        || duration_minutes.is_some_and(|m| m <= 0)
        || seconds_per_game_hour <= 0
    {
        return Err(ApiError::bad_request(
            "starting_balance, price_scale, duration_minutes and seconds_per_game_hour must be positive",
        ));
    }
    let sql = concat!(
        "INSERT INTO game (host_account_id, property_count, starting_balance, price_scale, duration_minutes, \
         seconds_per_game_hour) VALUES ($1, $2, $3, $4, $5, $6) RETURNING ",
        game_columns!()
    );
    Ok(sqlx::query_as(sql)
        .bind(host.id)
        .bind(property_count)
        .bind(starting_balance)
        .bind(price_scale)
        .bind(duration_minutes)
        .bind(seconds_per_game_hour)
        .fetch_one(pool)
        .await?)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct GameSummary {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub game: Game,
    pub players: i64,
    pub joined: bool, // the caller plays in it
}

/// Open lobbies (to join) and the caller's own games, newest first.
pub async fn list_games(pool: &PgPool, account: &Account) -> ApiResult<Vec<GameSummary>> {
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        ", (SELECT count(*) FROM game_player WHERE game_id = game.id) AS players, \
         EXISTS (SELECT 1 FROM game_player WHERE game_id = game.id AND account_id = $1) AS joined \
         FROM game WHERE status = 'lobby' \
            OR EXISTS (SELECT 1 FROM game_player WHERE game_id = game.id AND account_id = $1) \
         ORDER BY created_at DESC"
    );
    Ok(sqlx::query_as(sql).bind(account.id).fetch_all(pool).await?)
}

#[derive(Debug, Serialize)]
pub struct Joined {
    pub player: Player,
    pub property: Property,
    pub parcel: Parcel, // the starting property's address and position
}

/// Joins a lobby: the starting balance (a `start` ledger entry) and one starting property, the
/// cheapest real house far from the other players' starts. Humans and agents (phase 4) alike;
/// an agent plays as its profile's character.
pub async fn join_game(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
) -> ApiResult<Joined> {
    let mut tx = pool.begin().await?;
    // Locking the game serializes joins, so each one sees the others' starts.
    let game = lock_game(&mut tx, game_id).await?;
    if game.status != LOBBY {
        return Err(ApiError::conflict("This game has already started."));
    }
    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM game_player WHERE game_id = $1 AND account_id = $2)",
    )
    .bind(game_id)
    .bind(account.id)
    .fetch_one(&mut *tx)
    .await?;
    if already {
        return Err(ApiError::conflict("You're already in this game."));
    }

    let in_game: Vec<(i64, bool)> =
        sqlx::query_as("SELECT bbl, listed_at IS NULL FROM game_property WHERE game_id = $1")
            .bind(game_id)
            .fetch_all(&mut *tx)
            .await?;
    let exclude: Vec<i64> = in_game.iter().map(|(bbl, _)| *bbl).collect();
    let starts: Vec<i64> = in_game
        .iter()
        .filter(|(_, start)| *start)
        .map(|(bbl, _)| *bbl)
        .collect();
    let parcel = parcels
        .starting_property(&exclude, &starts)
        .await
        .map_err(parcel_api_down)?
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "No starting property left.",
            )
        })?;

    let player_id: Uuid = sqlx::query_scalar(
        "INSERT INTO game_player (game_id, account_id, character, balance) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(game_id)
    .bind(account.id)
    .bind(&account.profile_id) // agents play their profile; humans have none
    .bind(game.starting_balance)
    .fetch_one(&mut *tx)
    .await?;
    ledger(
        &mut tx,
        game_id,
        player_id,
        game.starting_balance,
        "start",
        None,
    )
    .await?;
    sqlx::query(
        "INSERT INTO game_property (game_id, bbl, owner_player_id, worth) VALUES ($1, $2, $3, $4)",
    )
    .bind(game_id)
    .bind(parcel.BBL)
    .bind(player_id)
    .bind(parcel.worth(game.price_scale))
    .execute(&mut *tx)
    .await?;
    emit(
        &mut tx,
        game_id,
        "player",
        json!({ "player_id": player_id, "joined": true, "bbl": parcel.BBL }),
    )
    .await?;

    let player = load_player(&mut tx, player_id, false).await?;
    let property = load_property(&mut tx, game_id, parcel.BBL, false)
        .await?
        .expect("just inserted");
    tx.commit().await?;
    Ok(Joined {
        player,
        property,
        parcel,
    })
}

/// Host only: lobby → in_progress, the clock starts, and the first market refresh runs right away
/// so there's something to buy (if it fails, the market loop retries on its next tick).
pub async fn start_game(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
) -> ApiResult<Game> {
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if game.host_account_id != account.id {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "Only the host can start the game.",
        ));
    }
    if game.status != LOBBY {
        return Err(ApiError::conflict("This game has already started."));
    }
    // A game with nobody in it would just run out its clock (the host joins like everyone else).
    let players: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM game_player WHERE game_id = $1")
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    if players == 0 {
        return Err(ApiError::conflict("Nobody has joined this game yet."));
    }
    sqlx::query(
        "UPDATE game SET status = 'in_progress', started_at = now(), next_market_refresh_at = now() WHERE id = $1",
    )
    .bind(game_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if let Err(err) = market::refresh_game(pool, parcels, game_id).await {
        eprintln!(
            "first market refresh for game {game_id} failed (the loop will retry): {}",
            err.message
        );
    }
    find_game(pool, game_id).await
}

// ---- snapshot ----

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub game: Game,
    pub game_hours: Option<f64>, // in-game hours elapsed (None before the start)
    pub me: Uuid,                // the caller's player id
    pub players: Vec<Player>,
    pub properties: Vec<Property>, // owned, on the market, and foreclosed; parcel details by bbl from the parcel API
    pub standings: Option<Vec<Standing>>, // once the game has ended
}

/// Everything a member needs to draw the game.
pub async fn snapshot(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Snapshot> {
    let game = find_game(pool, game_id).await?;
    let me = member_id(pool, game_id, account).await?;
    let sql = concat!(
        "SELECT ",
        player_columns!(),
        player_from!(),
        "WHERE gp.game_id = $1 ORDER BY gp.joined_at"
    );
    let players = sqlx::query_as(sql).bind(game_id).fetch_all(pool).await?;
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 ORDER BY bbl"
    );
    let properties = sqlx::query_as(sql).bind(game_id).fetch_all(pool).await?;
    let standings = if game.status == ENDED {
        Some(game_over::standings(&mut *pool.acquire().await?, &game).await?)
    } else {
        None
    };
    Ok(Snapshot {
        standings,
        game_hours: game.game_hours(now),
        game,
        me,
        players,
        properties,
    })
}

// ---- actions ----

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Buy,
    Sell,
    Burn,
    Invest,
    Transfer { to_player_id: Uuid },
}

#[derive(Debug, Serialize)]
pub struct ActionResult {
    pub message: String,
    pub player: Player,
    pub property: Property,
}

/// Runs one property action for the caller: locks the player and the property (so two players
/// can't buy the same one), applies the rule, and writes the result, the ledger, the news and the
/// realtime events in the same transaction.
pub async fn act(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    bbl: i64,
    action: Action,
    now: DateTime<Utc>,
) -> ApiResult<ActionResult> {
    let game = find_game(pool, game_id).await?;
    let me_id = member_id(pool, game_id, account).await?;
    game_over::refuse_unless_running(&game, now)?;
    // The address is only for the messages; it's static, so look it up before taking any locks.
    let address = address_of(parcels, bbl).await;

    let mut tx = pool.begin().await?;
    // A share lock on the game: actions run side by side, but the game can't end mid-action
    // (ending takes it FOR UPDATE), and an action after the end sees it.
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR SHARE"
    );
    let game: Game = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    game_over::refuse_unless_running(&game, now)?;
    let me = load_player(&mut tx, me_id, true).await?;
    if me.out_reason.is_some() {
        return Err(ApiError::conflict("You're out of this game."));
    }
    let property = load_property(&mut tx, game_id, bbl, true)
        .await?
        .ok_or_else(|| ApiError::not_found("That property doesn't exist."))?;

    let trades = matches!(action, Action::Buy | Action::Sell);
    if trades && let Some(until) = me.trade_cooldown_until.filter(|until| *until > now) {
        let secs = (until - now).num_milliseconds().div_euclid(1000) + 1;
        return Err(ApiError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            format!("Trade cooldown: you can buy or sell again in {secs} seconds."),
        ));
    }

    let outcome = match action {
        Action::Buy => rules::buy(&me, &property, &address),
        Action::Sell => rules::sell(&me, &property, &address),
        Action::Burn => rules::burn(&me, &property, &address, &mut || rand::random::<f64>()),
        Action::Invest => rules::invest(&me, &property, &address),
        Action::Transfer { to_player_id } => {
            let sql = concat!(
                "SELECT ",
                player_columns!(),
                player_from!(),
                "WHERE gp.id = $1 AND gp.game_id = $2"
            );
            let to: Option<Player> = sqlx::query_as(sql)
                .bind(to_player_id)
                .bind(game_id)
                .fetch_optional(&mut *tx)
                .await?;
            rules::transfer(&me, &property, &address, to.as_ref())
        }
    }
    .map_err(ApiError::conflict)?;

    let cooldown = trades.then(|| now + TRADE_COOLDOWN);
    write_outcome(&mut tx, &outcome, cooldown, now).await?;
    let player = load_player(&mut tx, me_id, false).await?;
    tx.commit().await?;
    Ok(ActionResult {
        message: outcome.message,
        player,
        property: outcome.property,
    })
}

async fn write_outcome(
    tx: &mut PgConnection,
    o: &Outcome,
    cooldown: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let (p, me) = (&o.property, &o.player);
    sqlx::query(
        "UPDATE game_property SET owner_player_id = $3, worth = $4, health = $5, vested = $6, burns = $7, \
         foreclosed = $8 WHERE game_id = $1 AND bbl = $2",
    )
    .bind(p.game_id)
    .bind(p.bbl)
    .bind(p.owner_player_id)
    .bind(p.worth)
    .bind(&p.health)
    .bind(p.vested)
    .bind(p.burns)
    .bind(p.foreclosed)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE game_player SET balance = $2, foreclosures = $3, status = $4, \
         trade_cooldown_until = COALESCE($5, trade_cooldown_until), \
         in_debt_since = CASE WHEN $2 < 0 THEN COALESCE(in_debt_since, $6) END WHERE id = $1",
    )
    .bind(me.id)
    .bind(me.balance)
    .bind(me.foreclosures)
    .bind(&me.status)
    .bind(cooldown)
    .bind(now) // in debt from now, unless already; out of debt clears it (the debt clock: game_over.rs)
    .execute(&mut *tx)
    .await?;
    if let Some((amount, reason)) = o.cash {
        ledger(tx, me.game_id, me.id, amount, reason, Some(p.bbl)).await?;
    }
    for news in &o.news {
        post_news(
            tx,
            me.game_id,
            news.kind,
            &news.text,
            Some(me.id),
            Some(p.bbl),
        )
        .await?;
    }
    emit(
        tx,
        p.game_id,
        "property",
        json!({ "bbl": p.bbl, "owner_player_id": p.owner_player_id }),
    )
    .await?;
    emit(
        tx,
        p.game_id,
        "player",
        json!({ "player_ids": rules::touched_players(o) }),
    )
    .await?;
    Ok(())
}

// ---- shared helpers ----

pub async fn find_game(pool: &PgPool, game_id: Uuid) -> ApiResult<Game> {
    let sql = concat!("SELECT ", game_columns!(), " FROM game WHERE id = $1");
    sqlx::query_as(sql)
        .bind(game_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::not_found("No such game."))
}

pub async fn lock_game(tx: &mut PgConnection, game_id: Uuid) -> ApiResult<Game> {
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR UPDATE"
    );
    sqlx::query_as(sql)
        .bind(game_id)
        .fetch_optional(tx)
        .await?
        .ok_or_else(|| ApiError::not_found("No such game."))
}

/// The caller's player id in this game (403 if they don't play in it).
pub(crate) async fn member_id(pool: &PgPool, game_id: Uuid, account: &Account) -> ApiResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM game_player WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(account.id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "You're not in this game.",
            )
        })
}

pub(crate) async fn load_player(
    tx: &mut PgConnection,
    player_id: Uuid,
    lock: bool,
) -> ApiResult<Player> {
    let sql = if lock {
        concat!(
            "SELECT ",
            player_columns!(),
            player_from!(),
            "WHERE gp.id = $1 FOR UPDATE OF gp"
        )
    } else {
        concat!(
            "SELECT ",
            player_columns!(),
            player_from!(),
            "WHERE gp.id = $1"
        )
    };
    Ok(sqlx::query_as(sql).bind(player_id).fetch_one(tx).await?)
}

async fn load_property(
    tx: &mut PgConnection,
    game_id: Uuid,
    bbl: i64,
    lock: bool,
) -> ApiResult<Option<Property>> {
    let sql = if lock {
        concat!(
            "SELECT ",
            property_columns!(),
            " FROM game_property WHERE game_id = $1 AND bbl = $2 FOR UPDATE"
        )
    } else {
        concat!(
            "SELECT ",
            property_columns!(),
            " FROM game_property WHERE game_id = $1 AND bbl = $2"
        )
    };
    Ok(sqlx::query_as(sql)
        .bind(game_id)
        .bind(bbl)
        .fetch_optional(tx)
        .await?)
}

/// The street address for messages; falls back to the BBL so a parcel API hiccup doesn't block play.
async fn address_of(parcels: &dyn ParcelApi, bbl: i64) -> String {
    match parcels.lookup(&[bbl]).await {
        Ok(found) => found.into_iter().next().map(|p| p.Address),
        Err(err) => {
            eprintln!("parcel lookup for {bbl} failed: {err}");
            None
        }
    }
    .unwrap_or_else(|| format!("BBL {bbl}"))
}

/// Every balance change is a ledger row; `game_player.balance` is its running total.
pub async fn ledger(
    tx: &mut PgConnection,
    game_id: Uuid,
    player_id: Uuid,
    amount: i64,
    reason: &str,
    bbl: Option<i64>,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO ledger_entry (game_id, player_id, amount, reason, bbl) VALUES ($1, $2, $3, $4, $5)")
        .bind(game_id)
        .bind(player_id)
        .bind(amount)
        .bind(reason)
        .bind(bbl)
        .execute(tx)
        .await?;
    Ok(())
}

/// A news item, plus its `news` event for everyone in the game.
pub async fn post_news(
    tx: &mut PgConnection,
    game_id: Uuid,
    kind: &str,
    text: &str,
    actor: Option<Uuid>,
    bbl: Option<i64>,
) -> ApiResult<()> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO news_item (game_id, kind, text, actor_player_id, bbl) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(game_id)
    .bind(kind)
    .bind(text)
    .bind(actor)
    .bind(bbl)
    .fetch_one(&mut *tx)
    .await?;
    emit(
        tx,
        game_id,
        "news",
        json!({ "id": id, "kind": kind, "text": text }),
    )
    .await
}

/// A realtime event for everyone in the game (phase 3 adds the NOTIFY trigger and the listener).
pub async fn emit(
    tx: &mut PgConnection,
    game_id: Uuid,
    kind: &str,
    payload: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO game_event (game_id, type, payload) VALUES ($1, $2, $3)")
        .bind(game_id)
        .bind(kind)
        .bind(payload)
        .execute(tx)
        .await?;
    Ok(())
}

pub fn parcel_api_down(err: String) -> ApiError {
    eprintln!("parcel API error: {err}");
    ApiError::new(
        axum::http::StatusCode::BAD_GATEWAY,
        "The parcel API is unavailable; try again.",
    )
}
