//! The market refresh: every 20–40 seconds a running game gets 2–6 new listings from the parcel
//! API (5–15 when its market is empty: the start, or everything bought; never more than
//! MAX_LISTED unsold at once), and 1–2 unsold ones are taken off (their rows
//! deleted, so they can be dealt again later). Fast, so there's always something to buy in a
//! 10-minute game, even with a dozen players buying.

use std::{sync::Arc, time::Duration};

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::game::IN_PROGRESS;
use crate::error::{ApiError, ApiResult};
use crate::game::{emit, find_game, lock_game, parcel_api_down, post_news};
use crate::parcel_api::ParcelApi;

/// How often the loop looks for games whose refresh is due.
pub const TICK: Duration = Duration::from_secs(5);
const ADD: std::ops::RangeInclusive<usize> = 2..=6;
/// An empty market (the game's start, or everything bought) gets a bigger restock.
const RESTOCK: std::ops::RangeInclusive<usize> = 5..=15;
const REMOVE: std::ops::RangeInclusive<i64> = 1..=2;
const NEXT_REFRESH_SECS: std::ops::RangeInclusive<i64> = 20..=40;
/// At most this many unsold listings at once: a refresh adds only up to it.
const MAX_LISTED: i64 = 30;

/// The background task (spawned in main): refreshes every running game that's due.
pub async fn run(pool: PgPool, parcels: Arc<dyn ParcelApi>) {
    let mut every = tokio::time::interval(TICK);
    loop {
        every.tick().await;
        crate::logging::tick("market", tick(&pool, parcels.as_ref())).await;
    }
}

async fn tick(pool: &PgPool, parcels: &dyn ParcelApi) {
    let due: Vec<Uuid> = match sqlx::query_scalar(
        "SELECT id FROM game WHERE status = 'in_progress' AND next_market_refresh_at <= now()",
    )
    .fetch_all(pool)
    .await
    {
        Ok(due) => due,
        Err(err) => {
            let err = ApiError::from(err);
            tracing::error!(error = %err, "market loop: listing due games failed");
            return;
        }
    };
    for game_id in due {
        // "market refreshed" is logged by refresh_game
        if let Err(err) = refresh_game(pool, parcels, game_id).await {
            tracing::error!(%game_id, error = %err, "market refresh failed");
        }
    }
}

#[derive(Debug)]
#[cfg_attr(not(test), allow(dead_code))] // the tests read it; the server only logs the counts
pub struct Refresh {
    pub added: Vec<i64>,
    pub removed: Vec<i64>,
}

/// One refresh of one game (None if it isn't running). Tests call this directly.
pub async fn refresh_game(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    game_id: Uuid,
) -> ApiResult<Option<Refresh>> {
    let game = find_game(pool, game_id).await?;
    if game.status != IN_PROGRESS {
        return Ok(None);
    }
    // Fetch the new listings before taking locks: the network call shouldn't hold up play.
    // Only joins add starting properties, and they're over once the game runs, so this list stays valid.
    let in_game: Vec<i64> = sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1")
        .bind(game_id)
        .fetch_all(pool)
        .await?;
    let listed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game_property \
         WHERE game_id = $1 AND owner_player_id IS NULL AND listed_at IS NOT NULL AND NOT foreclosed",
    )
    .bind(game_id)
    .fetch_one(pool)
    .await?;
    let amount = rand::random_range(if listed == 0 { RESTOCK } else { ADD })
        .min((MAX_LISTED - listed).max(0) as usize);
    let new = parcels
        .random_set(Some(game_id), amount, &in_game)
        .await
        .map_err(parcel_api_down)?;

    let mut tx = pool.begin().await?;
    let game = lock_game(&mut tx, game_id).await?;
    if game.status != IN_PROGRESS {
        return Ok(None);
    }
    // SKIP LOCKED: a listing someone is buying right now isn't a candidate.
    let removed: Vec<i64> = sqlx::query_scalar(
        "SELECT bbl FROM game_property \
         WHERE game_id = $1 AND owner_player_id IS NULL AND listed_at IS NOT NULL AND NOT foreclosed AND NOT on_auction \
         ORDER BY random() LIMIT $2 FOR UPDATE SKIP LOCKED",
    )
    .bind(game_id)
    .bind(rand::random_range(REMOVE))
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM game_property WHERE game_id = $1 AND bbl = ANY($2)")
        .bind(game_id)
        .bind(&removed)
        .execute(&mut *tx)
        .await?;

    let mut added = Vec::new();
    for parcel in new.iter().filter(|p| p.curmkttot.is_some()) {
        let inserted: Option<i64> = sqlx::query_scalar(
            "INSERT INTO game_property (game_id, bbl, worth, listed_at) VALUES ($1, $2, $3, now()) \
             ON CONFLICT DO NOTHING RETURNING bbl",
        )
        .bind(game_id)
        .bind(parcel.BBL)
        .bind(parcel.worth(game.price_scale))
        .fetch_optional(&mut *tx)
        .await?;
        added.extend(inserted);
    }

    sqlx::query(
        "UPDATE game SET next_market_refresh_at = now() + make_interval(secs => $2) WHERE id = $1",
    )
    .bind(game_id)
    .bind(rand::random_range(NEXT_REFRESH_SECS) as f64)
    .execute(&mut *tx)
    .await?;
    if !added.is_empty() {
        let text = match added.len() {
            1 => "1 new property hit the market.".to_owned(),
            n => format!("{n} new properties hit the market."),
        };
        post_news(&mut tx, game_id, "market", &text, None, None).await?;
    }
    // The new listings' parcel details ride along, so clients can show them without asking.
    let parcels: Vec<_> = new
        .iter()
        .filter(|p| added.contains(&p.BBL))
        .map(|p| p.for_event())
        .collect();
    // No event when nothing changed (a full market, nothing removable): it would only wake clients.
    if !added.is_empty() || !removed.is_empty() {
        emit(
            &mut tx,
            game_id,
            "property",
            json!({ "market": { "added": added, "removed": removed }, "parcels": parcels }),
        )
        .await?;
    }
    tx.commit().await?;
    tracing::info!(
        %game_id,
        added = added.len(),
        removed = removed.len(),
        "market refreshed"
    );
    Ok(Some(Refresh { added, removed }))
}
