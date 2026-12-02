//! How a game ends (integration plan, ERD decision 9): players go out by Flipping or by staying in
//! debt for longer than `rules::debt_limit` (a third of the game's length); the game ends when time runs out or one player is left standing; the
//! standings become PLACEMENT rows and the winner's win; after a grace period the game is torn down.
//! Every function takes `now`, so tests move the clock instead of sleeping.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use std::sync::Arc;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::entities::game::{ENDED, Game, IN_PROGRESS, LOBBY};
use crate::error::{ApiError, ApiResult};
use crate::game::rules::{self, usd};
use crate::game::{emit, find_game, load_player, lock_game, member_id, post_news};
use crate::parcel_api::ParcelApi;

/// How often the background loop looks for games to end or tear down.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(5);
pub const TIME_LIMIT: &str = "time_limit";
pub const LAST_STANDING: &str = "last_standing";
/// Every human who joined is out (only agents and bots are left), or only bots are (a game with
/// agents and no human plays on while an agent is in).
pub const HUMANS_OUT: &str = "humans_out";

/// One line of the final standings.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Standing {
    #[sqlx(default)]
    pub place: i32, // 1 = winner
    pub player_id: Uuid,
    pub name: String,
    pub avatar: Option<String>,
    pub character: Option<String>, // agents: their profile
    pub balance: i64,
    pub property_worth: i64,
    #[sqlx(default)]
    pub net_worth: i64, // balance + property_worth
    pub out_reason: Option<String>, // flipped | debt; None = still in at the end
    #[serde(skip)]
    pub account_id: Uuid,
    pub kind: String, // human | agent | bot: where the placement and the win go (and the AI/Bot badge)
    #[serde(skip)]
    pub joined_at: DateTime<Utc>,
}

/// The standings of a game, best first. Ended by last one standing: that player is 1st; everyone
/// else by net worth, then cash, then who joined first (so ties always come out the same way).
pub async fn standings(conn: &mut PgConnection, game: &Game) -> ApiResult<Vec<Standing>> {
    let mut rows: Vec<Standing> = sqlx::query_as(
        "SELECT gp.id AS player_id, COALESCE(pr.display_name, a.username) AS name, \
                COALESCE(pr.avatar, a.avatar) AS avatar, gp.character, gp.balance, \
                COALESCE((SELECT sum(worth) FROM game_property p \
                          WHERE p.game_id = gp.game_id AND p.owner_player_id = gp.id), 0)::bigint AS property_worth, \
                gp.out_reason, gp.account_id, a.kind, gp.joined_at \
         FROM game_player gp JOIN account a ON a.id = gp.account_id LEFT JOIN profile pr ON pr.id = gp.character \
         WHERE gp.game_id = $1",
    )
    .bind(game.id)
    .fetch_all(conn)
    .await?;
    let last_standing = game.ended_by.as_deref() == Some(LAST_STANDING);
    for row in &mut rows {
        row.net_worth = row.balance + row.property_worth;
    }
    // false sorts first: the last one standing (when that's how it ended), then everyone else.
    let not_last_standing = |s: &Standing| !(last_standing && s.out_reason.is_none());
    rows.sort_by(|a, b| {
        not_last_standing(a)
            .cmp(&not_last_standing(b))
            .then(b.net_worth.cmp(&a.net_worth))
            .then(b.balance.cmp(&a.balance))
            .then(a.joined_at.cmp(&b.joined_at))
            .then(a.player_id.cmp(&b.player_id))
    });
    for (i, row) in rows.iter_mut().enumerate() {
        row.place = i as i32 + 1;
    }
    Ok(rows)
}

#[derive(Debug, Serialize)]
pub struct FlipResult {
    pub message: String,
    pub player: Player,
    pub game: Game, // status "ended" if this flip left one player standing
}

/// POST /games/:id/flip: the caller leaves the game for good. Their properties go back on the market
/// (economy.md: out players); their cash still counts for the standings. Ends the game if that leaves
/// one player standing.
pub async fn flip(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<FlipResult> {
    find_game(pool, game_id).await?; // 404 before 403
    let me_id = member_id(pool, game_id, account).await?;
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    refuse_unless_running(&game, now)?;
    let me = load_player(&mut tx, me_id, true).await?;
    if me.out_reason.is_some() {
        return Err(ApiError::conflict("You're already out of this game."));
    }
    sqlx::query("UPDATE game_player SET out_reason = 'flipped', status = 'defeated' WHERE id = $1")
        .bind(me_id)
        .execute(&mut *tx)
        .await?;
    // Their properties go back on the market (economy.md: out players).
    crate::game::auctions::release_out_player(&mut tx, game_id, me_id, &me.name, now).await?;
    post_news(
        &mut tx,
        game_id,
        "out",
        &format!("{} flipped and left the game.", me.name),
        Some(me_id),
        None,
    )
    .await?;
    emit(
        &mut tx,
        game_id,
        "player",
        json!({ "player_ids": [me_id], "out_reason": "flipped" }),
    )
    .await?;
    end_if_over(&mut tx, &game, now).await?;

    let player = load_player(&mut tx, me_id, false).await?;
    let game = lock_game(&mut tx, game_id).await?;
    tx.commit().await?;
    tracing::info!(%game_id, player_id = %me_id, reason = "flipped", "player out");
    Ok(FlipResult {
        message: "You flipped: you're out of the game.".into(),
        player,
        game,
    })
}

/// 409 unless the game is running and its time isn't up (the loop may not have ended it yet).
pub fn refuse_unless_running(game: &Game, now: DateTime<Utc>) -> ApiResult<()> {
    if game.status == LOBBY {
        return Err(ApiError::conflict("The game hasn't started yet."));
    }
    if game.status != IN_PROGRESS || game.ends_at.is_some_and(|ends_at| ends_at <= now) {
        return Err(ApiError::conflict("The game is over."));
    }
    Ok(())
}

/// Puts out the players whose debt ran past the limit, then ends the game if it's over.
/// Returns whether it ended. The background loop calls this; tests call it with a chosen `now`.
pub async fn check_game(pool: &PgPool, game_id: Uuid, now: DateTime<Utc>) -> ApiResult<bool> {
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if game.status != IN_PROGRESS {
        return Ok(false);
    }
    let limit = rules::debt_limit(game.duration_minutes);
    let broke: Vec<(Uuid, String)> = sqlx::query_as(
        "WITH out AS ( \
            UPDATE game_player SET out_reason = 'debt', status = 'defeated' \
            WHERE game_id = $1 AND out_reason IS NULL AND in_debt_since <= $2 RETURNING id, account_id, character) \
         SELECT out.id, COALESCE(pr.display_name, a.username) \
         FROM out JOIN account a ON a.id = out.account_id LEFT JOIN profile pr ON pr.id = out.character",
    )
    .bind(game_id)
    .bind(now - limit)
    .fetch_all(&mut *tx)
    .await?;
    for (player_id, name) in &broke {
        let text = format!(
            "{name} was in debt for {} and is out of the game.",
            rules::duration_text(limit)
        );
        post_news(&mut tx, game_id, "out", &text, Some(*player_id), None).await?;
        crate::game::auctions::release_out_player(&mut tx, game_id, *player_id, name, now).await?;
        emit(
            &mut tx,
            game_id,
            "player",
            json!({ "player_ids": [player_id], "out_reason": "debt" }),
        )
        .await?;
    }
    let ended = end_if_over(&mut tx, &game, now).await?;
    tx.commit().await?;
    for (player_id, _) in &broke {
        tracing::info!(%game_id, %player_id, reason = "debt", "player out");
    }
    Ok(ended)
}

/// Ends the game (in the caller's transaction) if one player is left standing (of 2+), every human
/// is out (only agents and bots left), only bots are left, or time is up.
async fn end_if_over(tx: &mut PgConnection, game: &Game, now: DateTime<Utc>) -> ApiResult<bool> {
    let (players, standing, humans, humans_in, bots, others_in): (i64, i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE gp.out_reason IS NULL), \
                count(*) FILTER (WHERE a.kind = 'human'), \
                count(*) FILTER (WHERE a.kind = 'human' AND gp.out_reason IS NULL), \
                count(*) FILTER (WHERE a.kind = 'bot'), \
                count(*) FILTER (WHERE a.kind <> 'bot' AND gp.out_reason IS NULL) \
         FROM game_player gp JOIN account a ON a.id = gp.account_id WHERE gp.game_id = $1",
        )
        .bind(game.id)
        .fetch_one(&mut *tx)
        .await?;
    let ended_by = if players >= 2 && standing <= 1 {
        LAST_STANDING
    } else if (humans >= 1 && humans_in == 0) || (bots >= 1 && others_in == 0) {
        // Bots never play on alone (they'd run a dev game forever).
        HUMANS_OUT
    } else if game.ends_at.is_some_and(|ends_at| ends_at <= now) {
        TIME_LIMIT
    } else {
        return Ok(false);
    };
    end_game(tx, game, ended_by, now).await?;
    Ok(true)
}

/// The end, in one transaction: status, a placement per player, the winner's win, news + event.
async fn end_game(
    tx: &mut PgConnection,
    game: &Game,
    ended_by: &str,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    // Auctions still running close as they stand, before the standings count the money.
    crate::game::auctions::settle_all(tx, game.id, now).await?;
    sqlx::query("UPDATE game SET status = 'ended', ended_at = $2, ended_by = $3 WHERE id = $1")
        .bind(game.id)
        .bind(now)
        .bind(ended_by)
        .execute(&mut *tx)
        .await?;
    let game = Game {
        status: ENDED.into(),
        ended_at: Some(now),
        ended_by: Some(ended_by.into()),
        ..game.clone()
    };
    let standings = standings(tx, &game).await?;
    let game_hours = game.game_hours(now).unwrap_or(0.0).floor() as i32;

    for s in &standings {
        // A human's result goes on their account; an agent's on its profile (its account is deleted).
        // A bot's is kept with no owner (so everyone's "place out of N" adds up): it has no record.
        let (account_id, profile_id) = match s.kind.as_str() {
            "agent" => (None, s.character.as_deref()),
            "bot" => (None, None),
            _ => (Some(s.account_id), None),
        };
        sqlx::query(
            "INSERT INTO placement (account_id, profile_id, place, players, net_worth, ended_by, out_reason, \
             game_hours, finished_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(account_id)
        .bind(profile_id)
        .bind(s.place)
        .bind(standings.len() as i32)
        .bind(s.net_worth)
        .bind(ended_by)
        .bind(&s.out_reason)
        .bind(game_hours)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let status = if s.place == 1 { "won" } else { "defeated" };
        sqlx::query("UPDATE game_player SET status = $2 WHERE id = $1")
            .bind(s.player_id)
            .bind(status)
            .execute(&mut *tx)
            .await?;
    }

    tracing::info!(
        game_id = %game.id,
        reason = ended_by,
        players = standings.len(),
        winner_player_id = standings.first().map(|w| tracing::field::display(w.player_id)),
        game_hours,
        "game ended"
    );
    let Some(winner) = standings.first() else {
        return Ok(());
    };
    match winner.kind.as_str() {
        "agent" => {
            sqlx::query("UPDATE profile SET wins = wins + 1 WHERE id = $1")
                .bind(&winner.character)
                .execute(&mut *tx)
                .await?;
        }
        "bot" => {} // no record to count it on
        _ => {
            sqlx::query("UPDATE account SET wins = wins + 1 WHERE id = $1")
                .bind(winner.account_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    let text = if ended_by == LAST_STANDING {
        format!(
            "Game over: {} is the last one standing and wins.",
            winner.name
        )
    } else if ended_by == HUMANS_OUT {
        format!(
            "Game over: no human players are left. {} wins with a net worth of {}.",
            winner.name,
            usd(winner.net_worth)
        )
    } else {
        format!(
            "Time's up! {} wins with a net worth of {}.",
            winner.name,
            usd(winner.net_worth)
        )
    };
    post_news(
        tx,
        game.id,
        "game_over",
        &text,
        Some(winner.player_id),
        None,
    )
    .await?;
    emit(
        tx,
        game.id,
        "game_over",
        json!({ "ended_by": ended_by, "standings": standings }),
    )
    .await?;
    Ok(())
}

/// Deletes an ended game once the grace period is over: everything in it (cascade) and the agent
/// and bot accounts that played it. Placements and human accounts stay. Returns whether it deleted it.
pub async fn teardown_if_due(
    pool: &PgPool,
    game_id: Uuid,
    now: DateTime<Utc>,
    grace: Duration,
) -> ApiResult<bool> {
    let mut tx = pool.begin().await?;
    let ended_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT ended_at FROM game WHERE id = $1 AND status = 'ended' FOR UPDATE",
    )
    .bind(game_id)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    if ended_at.is_none_or(|ended_at| ended_at + grace > now) {
        return Ok(false);
    }
    let removed = remove_game(&mut tx, game_id).await?;
    tx.commit().await?;
    tracing::info!(
        %game_id,
        players = removed.players,
        properties = removed.properties,
        events = removed.events,
        agent_accounts = removed.agent_accounts,
        "game torn down"
    );
    Ok(true)
}

/// What deleting a game took with it (for the log line).
struct Removed {
    players: i64,
    properties: i64,
    events: i64,
    agent_accounts: u64,
}

/// Deletes a game (everything in it goes by cascade) and the agent accounts that played only it,
/// and its bots' accounts (made for this game only).
/// Placements and human accounts stay. The caller holds the game's row lock.
async fn remove_game(tx: &mut PgConnection, game_id: Uuid) -> ApiResult<Removed> {
    // What the cascade takes with it, for the log line.
    let (players, properties, events): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM game_player WHERE game_id = $1), \
                (SELECT count(*) FROM game_property WHERE game_id = $1), \
                (SELECT count(*) FROM game_event WHERE game_id = $1)",
    )
    .bind(game_id)
    .fetch_one(&mut *tx)
    .await?;
    let agents: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM game_player gp JOIN account a ON a.id = gp.account_id \
         WHERE gp.game_id = $1 AND a.kind IN ('agent', 'bot')",
    )
    .bind(game_id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&mut *tx)
        .await?;
    // Only agents with nothing else left: one still in another game would block the delete (FK).
    let agent_accounts = sqlx::query(
        "DELETE FROM account WHERE id = ANY($1) AND kind IN ('agent', 'bot') \
         AND NOT EXISTS (SELECT 1 FROM game_player WHERE account_id = account.id) \
         AND NOT EXISTS (SELECT 1 FROM game WHERE host_account_id = account.id)",
    )
    .bind(&agents)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    Ok(Removed {
        players,
        properties,
        events,
        agent_accounts,
    })
}

/// Why a lobby was closed (the `lobby_closed` event's `reason`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LobbyClosed {
    /// The host called it off (POST /games/{id}/cancel, MCP cancel_game).
    Cancelled,
    /// Not started within LOBBY_TTL_HOURS (the game-over loop).
    Expired { ttl_hours: i64 },
}

impl LobbyClosed {
    fn reason(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Expired { .. } => "expired",
        }
    }
    fn message(self) -> String {
        match self {
            Self::Cancelled => "The host cancelled the lobby.".to_owned(),
            Self::Expired { ttl_hours } => format!(
                "The lobby closed: it wasn't started within {ttl_hours} {}.",
                if ttl_hours == 1 { "hour" } else { "hours" }
            ),
        }
    }
}

/// Deletes a lobby, the same way an ended game is torn down (cascade, agent accounts, parcel
/// store), and tells everyone connected with a `lobby_closed` event. `by`: the account cancelling
/// it, who must be its host (403); None for the expiry loop. 409 if it has started. The event
/// can't be a GAME_EVENT row (the cascade deletes it), so it goes straight to this process's hub,
/// with an id from the events' sequence (clients' cursors stay in order).
pub async fn close_lobby(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    game_id: Uuid,
    by: Option<&Account>,
    why: LobbyClosed,
    now: DateTime<Utc>,
) -> ApiResult<String> {
    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if let Some(account) = by
        && game.host_account_id != account.id
    {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "Only the host can cancel the lobby.",
        ));
    }
    if game.status != LOBBY {
        return Err(ApiError::conflict(
            "This game has already started: only a lobby can be cancelled.",
        ));
    }
    let event_id: i64 =
        sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('game_event', 'id'))")
            .fetch_one(&mut *tx)
            .await?;
    let removed = remove_game(&mut tx, game_id).await?;
    tx.commit().await?;
    let message = why.message();
    tracing::info!(
        %game_id,
        reason = why.reason(),
        age_minutes = (now - game.created_at).num_minutes(),
        players = removed.players,
        agent_accounts = removed.agent_accounts,
        "lobby deleted"
    );
    crate::game::events::announce(crate::game::events::LiveEvent {
        id: event_id,
        game_id,
        kind: crate::game::events::LOBBY_CLOSED.to_owned(),
        payload: json!({ "reason": why.reason(), "message": message }),
        audience: None,
        at: now,
    });
    if let Err(err) = purge_parcels(pool, parcels, game_id).await {
        tracing::error!(%game_id, error = %err, "purging the parcel store failed");
    }
    Ok(message)
}

/// After a game is torn down: the parcel store (the backend's SQLite) drops this game's index and
/// the parcels no other game has, never one a game left in the database uses. Returns how many
/// it dropped.
pub async fn purge_parcels(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    game_id: Uuid,
) -> Result<u64, String> {
    let keep: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT bbl FROM game_property")
        .fetch_all(pool)
        .await
        .map_err(|err| err.to_string())?;
    parcels.game_torn_down(game_id, &keep).await
}

/// The background task (spawned in main): ends games that are due and tears down ended games past
/// the grace period, deletes expired lobbies and idle guest accounts. Restart-safe: it works only
/// from what's in the database.
pub async fn run(
    pool: PgPool,
    parcels: Arc<dyn ParcelApi>,
    grace: Duration,
    lobby_ttl: Duration,
    guest_idle: Duration,
) {
    let mut every = tokio::time::interval(TICK);
    loop {
        every.tick().await;
        let ticked = tick(
            &pool,
            parcels.as_ref(),
            Utc::now(),
            grace,
            lobby_ttl,
            guest_idle,
        );
        if let Err(err) = crate::logging::tick("game_over", ticked).await {
            tracing::error!(error = %err, "game-over loop tick failed");
        }
    }
}

async fn tick(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    now: DateTime<Utc>,
    grace: Duration,
    lobby_ttl: Duration,
    guest_idle: Duration,
) -> ApiResult<()> {
    // Auctions whose time is up, then the hourly tax and upkeep, then income, then the game itself (economy.md).
    if let Err(err) = crate::game::auctions::tick(pool, now).await {
        tracing::error!(error = %err, "auction tick failed");
    }
    if let Err(err) = crate::game::penalties::tick(pool, now).await {
        tracing::error!(error = %err, "penalty tick failed");
    }
    if let Err(err) = crate::game::income::tick(pool, now).await {
        tracing::error!(error = %err, "income tick failed");
    }
    crate::game::events::prune(pool, now).await?;
    // Running games whose time is up, or with someone in debt past the limit (it depends on the game's length).
    #[derive(sqlx::FromRow)]
    struct Running {
        id: Uuid,
        duration_minutes: Option<i32>,
        time_up: bool,
        in_debt_since: Option<DateTime<Utc>>, // the earliest, among players still in
        humans_out: bool, // humans joined and all of them are out, or only bots are still in
    }
    let running: Vec<Running> = sqlx::query_as(
        "SELECT id, duration_minutes, \
                COALESCE(started_at + make_interval(mins => duration_minutes) <= $1, false) AS time_up, \
                (SELECT min(in_debt_since) FROM game_player WHERE game_id = g.id AND out_reason IS NULL) AS in_debt_since, \
                COALESCE((SELECT bool_and(gp.out_reason IS NOT NULL) FROM game_player gp \
                          JOIN account a ON a.id = gp.account_id \
                          WHERE gp.game_id = g.id AND a.kind = 'human'), false) \
                OR (EXISTS (SELECT 1 FROM game_bot WHERE game_id = g.id) \
                    AND NOT EXISTS (SELECT 1 FROM game_player gp JOIN account a ON a.id = gp.account_id \
                                    WHERE gp.game_id = g.id AND a.kind <> 'bot' AND gp.out_reason IS NULL)) AS humans_out \
         FROM game g WHERE status = 'in_progress'",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    let due = running.into_iter().filter(|g| {
        g.time_up
            || g.humans_out
            || g.in_debt_since
                .is_some_and(|since| since <= now - rules::debt_limit(g.duration_minutes))
    });
    for Running { id: game_id, .. } in due {
        match check_game(pool, game_id, now).await {
            Ok(_) => {} // "game ended" is logged by end_game
            Err(err) => tracing::error!(%game_id, error = %err, "ending a game failed"),
        }
    }
    let ended: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM game WHERE status = 'ended' AND ended_at <= $1")
            .bind(now - grace)
            .fetch_all(pool)
            .await?;
    for game_id in ended {
        match teardown_if_due(pool, game_id, now, grace).await {
            Ok(true) => {
                // "game torn down" is logged by teardown_if_due; then its parcels go too.
                if let Err(err) = purge_parcels(pool, parcels, game_id).await {
                    tracing::error!(%game_id, error = %err, "purging the parcel store failed");
                }
            }
            Ok(false) => {}
            Err(err) => tracing::error!(%game_id, error = %err, "tearing down a game failed"),
        }
    }
    expire_lobbies(pool, parcels, now, lobby_ttl).await?;
    // Guests whose games are gone (torn down above) and who have been idle (auth/guests.rs).
    crate::auth::guests::delete_idle(pool, now, guest_idle, None).await?;
    Ok(())
}

/// Deletes the lobbies nobody started within `ttl` (close_lobby logs each one). Returns how many.
pub async fn expire_lobbies(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    now: DateTime<Utc>,
    ttl: Duration,
) -> ApiResult<usize> {
    let stale: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM game WHERE status = 'lobby' AND created_at <= $1")
            .bind(now - ttl)
            .fetch_all(pool)
            .await?;
    let why = LobbyClosed::Expired {
        ttl_hours: ttl.num_hours(),
    };
    let mut closed = 0;
    for game_id in stale {
        match close_lobby(pool, parcels, game_id, None, why, now).await {
            Ok(_) => closed += 1,
            // started or deleted meanwhile
            Err(err) if err.status.is_client_error() => {}
            Err(err) => tracing::error!(%game_id, error = %err, "deleting an expired lobby failed"),
        }
    }
    Ok(closed)
}
