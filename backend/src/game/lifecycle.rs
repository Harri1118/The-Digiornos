//! Games: create, list, join, start, and the snapshot.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    emit, find_game, ledger, load_player, load_property, lock_game, member_id, parcel_api_down,
};
use crate::entities::account::Account;
use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::property::{Property, property_columns};
use crate::entities::game::{ENDED, Game, LOBBY, game_columns};
use crate::error::{ApiError, ApiResult};
use crate::game::auctions::{self, Auction};
use crate::game::game_over::{self, Standing};
use crate::game::income::{self, IncomeInfo};
use crate::game::penalties::{self, PenaltyInfo};
use crate::game::rules;
use crate::game::{events, market, presence};
use crate::parcel_api::{Parcel, ParcelApi};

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
    crate::auth::refuse_retired_agent(pool, host).await?;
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
    refuse_over_caps(&mut *pool.acquire().await?, host, true).await?;
    let sql = concat!(
        "INSERT INTO game (host_account_id, property_count, starting_balance, price_scale, duration_minutes, \
         seconds_per_game_hour) VALUES ($1, $2, $3, $4, $5, $6) RETURNING ",
        game_columns!()
    );
    let game: Game = sqlx::query_as(sql)
        .bind(host.id)
        .bind(property_count)
        .bind(starting_balance)
        .bind(price_scale)
        .bind(duration_minutes)
        .bind(seconds_per_game_hour)
        .fetch_one(pool)
        .await?;
    tracing::info!(
        game_id = %game.id,
        host_account_id = %host.id,
        duration_minutes,
        dev = new.dev,
        "game created"
    );
    Ok(game)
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
    crate::auth::refuse_retired_agent(pool, account).await?;
    let mut tx = pool.begin().await?;
    // Locking the game serializes joins, so each one sees the others' starts.
    let game = lock_game(&mut tx, game_id).await?;
    let joined = join_locked(&mut tx, parcels, account, &game).await?;
    tx.commit().await?;
    log_join(&joined, account);
    Ok(joined)
}

pub(crate) fn log_join(joined: &Joined, account: &Account) {
    tracing::info!(
        game_id = %joined.player.game_id,
        player_id = %joined.player.id,
        account_id = %account.id,
        kind = %account.kind,
        character = account.profile_id.as_deref(),
        bbl = joined.parcel.BBL,
        "player joined"
    );
}

/// The join itself, in the caller's transaction, which holds `game`'s row lock (bots::add joins
/// several bots in one).
pub(crate) async fn join_locked(
    tx: &mut sqlx::PgConnection,
    parcels: &dyn ParcelApi,
    account: &Account,
    game: &Game,
) -> ApiResult<Joined> {
    let game_id = game.id;
    if game.status != LOBBY {
        return Err(ApiError::conflict("This game has already started."));
    }
    // Locking the account serializes its joins, so two at once can't both pass the cap.
    sqlx::query("SELECT 1 FROM account WHERE id = $1 FOR UPDATE")
        .bind(account.id)
        .execute(&mut *tx)
        .await?;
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
    refuse_over_caps(&mut *tx, account, false).await?;
    // Each character plays at most once per game (the DB's unique index backs this up).
    if let Some(name) = character_taken(&mut *tx, game_id, account.profile_id.as_deref()).await? {
        return Err(character_taken_error(&name));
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
        .starting_property(game_id, &exclude, &starts)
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
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.constraint() == Some("game_player_character_idx") => {
            character_taken_error(account.profile_id.as_deref().unwrap_or("That character"))
        }
        _ => err.into(),
    })?;
    ledger(
        &mut *tx,
        game_id,
        player_id,
        game.starting_balance,
        "start",
        None,
    )
    .await?;
    sqlx::query(
        // Held since the join for now; start_game resets it to the start.
        "INSERT INTO game_property (game_id, bbl, owner_player_id, worth, acquired_at) VALUES ($1, $2, $3, $4, now())",
    )
    .bind(game_id)
    .bind(parcel.BBL)
    .bind(player_id)
    .bind(parcel.worth(game.price_scale))
    .execute(&mut *tx)
    .await?;
    emit(
        &mut *tx,
        game_id,
        "player",
        json!({ "player_id": player_id, "joined": true, "bbl": parcel.BBL, "parcels": [parcel.for_event()] }),
    )
    .await?;

    let player = load_player(&mut *tx, player_id, false).await?;
    let property = load_property(&mut *tx, game_id, parcel.BBL, false)
        .await?
        .expect("just inserted");
    Ok(Joined {
        player,
        property,
        parcel,
    })
}

/// The caps on games per account (limits.rs): how many games that haven't ended an account may
/// play in (not counting those it's out of), and, when `hosting`, how many open lobbies it may host.
async fn refuse_over_caps(
    conn: &mut sqlx::PgConnection,
    account: &Account,
    hosting: bool,
) -> ApiResult<()> {
    use crate::limits::{
        AGENT_GAMES, AGENT_OPEN_LOBBIES, GUEST_GAMES, GUEST_OPEN_LOBBIES, HUMAN_GAMES,
        HUMAN_OPEN_LOBBIES,
    };
    let agent = account.kind == "agent";
    let (max_lobbies, max_games) = if agent {
        (AGENT_OPEN_LOBBIES, AGENT_GAMES)
    } else if account.guest {
        (GUEST_OPEN_LOBBIES, GUEST_GAMES)
    } else {
        (HUMAN_OPEN_LOBBIES, HUMAN_GAMES)
    };
    let (lobbies, games): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM game WHERE host_account_id = $1 AND status = 'lobby'), \
                (SELECT count(*) FROM game_player gp JOIN game g ON g.id = gp.game_id \
                 WHERE gp.account_id = $1 AND g.status <> 'ended' AND gp.out_reason IS NULL)",
    )
    .bind(account.id)
    .fetch_one(conn)
    .await?;
    if hosting && lobbies >= max_lobbies {
        return Err(ApiError::conflict(if max_lobbies == 1 {
            "You already host an open lobby: start it or cancel it before opening another."
                .to_owned()
        } else {
            format!(
                "You already host {lobbies} open lobbies (the most at once): start or cancel one first."
            )
        }));
    }
    if games >= max_games {
        return Err(ApiError::conflict(if agent {
            "You're already in a game: agents play one game at a time. Finish it (or flip) first."
                .to_owned()
        } else if account.guest {
            "You're already in a game: guests play one game at a time. Finish it (or flip) first, \
             or register to play more at once."
                .to_owned()
        } else {
            format!(
                "You're already in {games} games that haven't ended (the most at once): finish or flip one first."
            )
        }));
    }
    Ok(())
}

/// The display name of `character` if someone in this game already plays it.
async fn character_taken(
    tx: &mut sqlx::PgConnection,
    game_id: Uuid,
    character: Option<&str>,
) -> ApiResult<Option<String>> {
    let Some(character) = character else {
        return Ok(None); // humans have no character
    };
    Ok(sqlx::query_scalar(
        "SELECT pr.display_name FROM game_player gp JOIN profile pr ON pr.id = gp.character \
         WHERE gp.game_id = $1 AND gp.character = $2",
    )
    .bind(game_id)
    .bind(character)
    .fetch_optional(tx)
    .await?)
}

fn character_taken_error(name: &str) -> ApiError {
    ApiError::conflict(format!(
        "{name} is already in this game: register as another character to join."
    ))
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
    if players < rules::MIN_PLAYERS_TO_START {
        let joined = match players {
            0 => "nobody has joined yet".to_owned(),
            1 => "only 1 has joined".to_owned(),
            n => format!("only {n} have joined"),
        };
        return Err(ApiError::conflict(format!(
            "A game needs at least {} players to start; {joined}.",
            rules::MIN_PLAYERS_TO_START
        )));
    }
    // The starting properties (the game is locked, so no join can add one now).
    let starting: Vec<i64> = sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1")
        .bind(game_id)
        .fetch_all(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE game SET status = 'in_progress', started_at = now(), next_market_refresh_at = now() WHERE id = $1",
    )
    .bind(game_id)
    .execute(&mut *tx)
    .await?;
    // Starting properties are held from the start (joins happen in the lobby): burnable
    // BURN_WAIT_GAME_HOURS in. now() is the transaction's time, the same as started_at.
    sqlx::query(
        "UPDATE game_property SET acquired_at = now() WHERE game_id = $1 AND owner_player_id IS NOT NULL",
    )
    .bind(game_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    tracing::info!(%game_id, players, "game started");
    // The parcel store makes sure it has this game's starting parcels (other games keep theirs).
    if let Err(err) = parcels.game_started(game_id, &starting).await {
        tracing::error!(%game_id, error = %err, "storing the starting parcels failed (lookups will fetch them)");
    }
    if let Err(err) = market::refresh_game(pool, parcels, game_id).await {
        tracing::error!(%game_id, error = %err, "first market refresh failed (the loop will retry)");
    }
    find_game(pool, game_id).await
}

// ---- snapshot ----

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub game: Game,
    pub game_hours: Option<f64>, // in-game hours elapsed (None before the start)
    pub me: Uuid,                // the caller's player id
    pub players: Vec<PlayerView>,
    pub properties: Vec<Property>, // owned, on the market, and foreclosed; parcel details by bbl: POST /games/{id}/parcels
    pub standings: Option<Vec<Standing>>, // once the game has ended
    #[serde(flatten)]
    pub social: crate::social::SocialSnapshot, // crews, my_invites, my_sitdowns, news
    pub auctions: Vec<Auction>,    // live auctions (all public)
    pub penalties: PenaltyInfo,    // tax + upkeep: rates, next charge, the caller's bill
    pub income: IncomeInfo,        // every 30 s: rate, next payout, the caller's next amount
    /// The highest event id in the game when this was read: the WebSocket's first `after`.
    pub last_event_id: i64,
}

/// A player as the snapshot shows them: plus `kind` (agents get the AI badge, bots the Bot badge)
/// and `online` (presence; a bot is always online: the server plays it).
#[derive(Debug, Serialize)]
pub struct PlayerView {
    #[serde(flatten)]
    pub player: Player,
    pub kind: String, // human | agent | bot
    pub online: bool,
}

// Reads like the Player it wraps (`view.balance`), so code using snapshot players keeps working.
impl std::ops::Deref for PlayerView {
    type Target = Player;
    fn deref(&self) -> &Player {
        &self.player
    }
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
    // Read before the state: every event up to here is reflected below (the client replays after it).
    let last_event_id = events::last_event_id(pool, game_id).await?;
    let sql = concat!(
        "SELECT ",
        player_columns!(),
        player_from!(),
        "WHERE gp.game_id = $1 ORDER BY gp.joined_at"
    );
    let players: Vec<Player> = sqlx::query_as(sql).bind(game_id).fetch_all(pool).await?;
    let ids: Vec<Uuid> = players.iter().map(|p| p.account_id).collect();
    let kinds: std::collections::HashMap<Uuid, String> =
        sqlx::query_as::<_, (Uuid, String)>("SELECT id, kind FROM account WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();
    let players = players
        .into_iter()
        .map(|player| {
            let kind = kinds
                .get(&player.account_id)
                .cloned()
                .unwrap_or_else(|| "human".into());
            PlayerView {
                online: kind == "bot" || presence::is_online(game_id, player.id, player.account_id),
                kind,
                player,
            }
        })
        .collect();
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 ORDER BY bbl"
    );
    let properties: Vec<Property> = sqlx::query_as(sql).bind(game_id).fetch_all(pool).await?;
    let properties = properties
        .into_iter()
        .map(|p| rules::with_burnable_at(p, game.seconds_per_game_hour))
        .collect();
    let mut conn = pool.acquire().await?;
    let standings = if game.status == ENDED {
        Some(game_over::standings(&mut conn, &game).await?)
    } else {
        None
    };
    let me_player = load_player(&mut conn, me, false).await?;
    let auctions = auctions::for_snapshot(&mut conn, game_id, &me_player, now).await?;
    let penalties = penalties::info(&mut conn, &game, &me_player).await?;
    let income = income::info(&mut conn, &game, &me_player).await?;
    let social = crate::social::snapshot(pool, game_id, me).await?;
    Ok(Snapshot {
        social,
        standings,
        game_hours: game.game_hours(now),
        game,
        me,
        players,
        properties,
        last_event_id,
        auctions,
        penalties,
        income,
    })
}
