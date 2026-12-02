//! The parcel API with the parcel store in front: every parcel that enters a game (a starting
//! property at a join, market listings at a refresh) is saved to the store, as in that game, in the
//! same step, and lookups (`POST /games/{id}/parcels`, addresses in messages) are served from the
//! store, scoped to the game they're for.
//!
//! A lookup that finds one of the game's parcels missing from the store (e.g. a store emptied by a
//! redeploy without a volume) fetches it from the parcel API once and stores it: a fallback, logged
//! at warn. A BBL the store doesn't have in that game is checked against Postgres
//! (`game_property`): in the game there (a missed write), it's recorded and served; not in the game
//! at all, it isn't served (logged at warn).

use std::collections::HashSet;
use std::sync::Arc;

use sqlx::PgPool;
use uuid::Uuid;

use super::ParcelStore;
use crate::parcel_api::{Parcel, ParcelApi, ParcelResult};

pub struct StoringParcelApi {
    store: ParcelStore,
    api: Arc<dyn ParcelApi>,
    /// The games' database: which BBLs a game really has, when the store doesn't know.
    pool: PgPool,
    /// One fallback fetch at a time: requests missing the same BBLs at once wait for the first to
    /// store them instead of all asking the parcel API.
    fill: tokio::sync::Mutex<()>,
}

impl StoringParcelApi {
    pub fn new(store: ParcelStore, api: Arc<dyn ParcelApi>, pool: PgPool) -> Self {
        Self {
            store,
            api,
            pool,
            fill: tokio::sync::Mutex::new(()),
        }
    }

    /// At startup: indexes the games in Postgres the store doesn't know yet (a file from before
    /// the per-game index, or one that missed writes) and drops those gone from Postgres with
    /// their parcels. Their missing JSON is fetched by the first lookup that needs it.
    pub async fn sync_games(&self) -> Result<super::Synced, String> {
        let games: Vec<(Uuid, i64)> = sqlx::query_as("SELECT game_id, bbl FROM game_property")
            .fetch_all(&self.pool)
            .await
            .map_err(|err| format!("game_property: {err}"))?;
        let synced = self
            .store
            .sync_games(&games)
            .await
            .map_err(|err| format!("parcel store: {err}"))?;
        tracing::info!(
            backfilled = synced.added,
            games = synced.games,
            stale = synced.stale,
            purged = synced.purged,
            "parcel store: backfilled {} rows for {} games",
            synced.added,
            synced.games
        );
        Ok(synced)
    }

    /// How many parcels are stored (the startup line; -1 if the store can't be read).
    pub async fn count(&self) -> i64 {
        self.store.count().await.unwrap_or(-1)
    }

    /// Saves parcels that just came from the parcel API, as in this game. A failed write is
    /// logged, not fatal: the game goes on, and a later lookup fetches them again.
    async fn save(&self, game_id: Uuid, parcels: &[Parcel]) {
        if let Err(err) = self.store.put_many(game_id, parcels).await {
            tracing::error!(%game_id, parcels = parcels.len(), error = %err, "parcel store write failed");
        }
    }

    /// Of `bbls` (not in this game in the store), those really in it (Postgres), recorded as
    /// members; the others are logged and dropped.
    async fn adopt(&self, game_id: Uuid, bbls: &[i64]) -> Result<Vec<i64>, String> {
        let in_game: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT bbl FROM game_property WHERE game_id = $1 AND bbl = ANY($2)",
        )
        .bind(game_id)
        .bind(bbls)
        .fetch_all(&self.pool)
        .await
        .map_err(|err| format!("game_property: {err}"))?;
        if in_game.len() < bbls.len() {
            let have: HashSet<i64> = in_game.iter().copied().collect();
            let strays: Vec<i64> = bbls.iter().copied().filter(|b| !have.contains(b)).collect();
            tracing::warn!(%game_id, ?strays, "parcels asked for a game they aren't in: not served");
        }
        if !in_game.is_empty()
            && let Err(err) = self.store.add_members(game_id, &in_game).await
        {
            tracing::error!(%game_id, bbls = in_game.len(), error = %err, "parcel store write failed");
        }
        Ok(in_game)
    }

    async fn lookup_stored(&self, game_id: Uuid, bbls: &[i64]) -> Result<Vec<Parcel>, String> {
        let mut found = read(self.store.get_game(game_id, bbls).await, bbls.len());
        if found.len() == bbls.len() {
            return Ok(found);
        }
        let _fill = self.fill.lock().await;
        // Another request may have stored some of them while this one waited.
        let not_stored = missing(bbls, &found);
        found.extend(read(
            self.store.get_game(game_id, &not_stored).await,
            not_stored.len(),
        ));
        let not_stored = missing(&not_stored, &found);
        if not_stored.is_empty() {
            return Ok(found);
        }
        // Members whose JSON is missing, and BBLs the store doesn't have in this game.
        let members = read(
            self.store.members(game_id, &not_stored).await,
            not_stored.len(),
        );
        let mut wanted = members.clone();
        let members: HashSet<i64> = members.into_iter().collect();
        let others: Vec<i64> = not_stored
            .iter()
            .copied()
            .filter(|b| !members.contains(b))
            .collect();
        if !others.is_empty() {
            let adopted = self.adopt(game_id, &others).await?;
            // Another game may have stored them already.
            let shared = read(self.store.get_many(&adopted).await, adopted.len());
            wanted.extend(missing(&adopted, &shared));
            found.extend(shared);
        }
        if wanted.is_empty() {
            return Ok(found);
        }
        tracing::warn!(
            %game_id,
            missing = wanted.len(),
            asked = bbls.len(),
            "parcels missing from the parcel store: fetching them from the parcel API \
             (an empty store after a redeploy without a volume?)"
        );
        let fetched = self.api.lookup(game_id, &wanted).await?;
        self.save(game_id, &fetched).await;
        found.extend(fetched);
        Ok(found)
    }
}

/// A store read; one that fails counts as empty (logged).
fn read<T>(what: Result<Vec<T>, sqlx::Error>, bbls: usize) -> Vec<T> {
    what.unwrap_or_else(|err| {
        tracing::error!(bbls, error = %err, "parcel store read failed");
        Vec::new()
    })
}

/// `bbls` that aren't among `found`.
fn missing(bbls: &[i64], found: &[Parcel]) -> Vec<i64> {
    let have: HashSet<i64> = found.iter().map(|p| p.BBL).collect();
    bbls.iter().copied().filter(|b| !have.contains(b)).collect()
}

impl ParcelApi for StoringParcelApi {
    fn starting_property<'a>(
        &'a self,
        game_id: Uuid,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>> {
        Box::pin(async move {
            let parcel = self
                .api
                .starting_property(game_id, exclude, keep_away_from)
                .await?;
            if let Some(parcel) = &parcel {
                self.save(game_id, std::slice::from_ref(parcel)).await;
            }
            Ok(parcel)
        })
    }

    /// Saved as in `game_id`; not saved without one (`/dev/properties`: no game ever looks them up).
    fn random_set<'a>(
        &'a self,
        game_id: Option<Uuid>,
        amount: usize,
        exclude: &'a [i64],
    ) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            let parcels = self.api.random_set(game_id, amount, exclude).await?;
            if let Some(game_id) = game_id {
                self.save(game_id, &parcels).await;
            }
            Ok(parcels)
        })
    }

    /// Makes sure the starting parcels are stored and indexed (the joins saved them; this covers
    /// a write that failed). Other games' parcels are untouched.
    fn game_started<'a>(&'a self, game_id: Uuid, starting: &'a [i64]) -> ParcelResult<'a, ()> {
        Box::pin(async move {
            let parcels = self.lookup(game_id, starting).await?;
            tracing::info!(%game_id, starting = parcels.len(), "parcel store ready for the new game");
            Ok(())
        })
    }

    /// The game is gone from the database: drop its index, then the parcels no other game has
    /// (never one in `keep`: the BBLs of the games still in the database).
    fn game_torn_down<'a>(&'a self, game_id: Uuid, keep: &'a [i64]) -> ParcelResult<'a, u64> {
        Box::pin(async move {
            let deleted = self
                .store
                .drop_game(game_id, keep)
                .await
                .map_err(|err| format!("parcel store: {err}"))?;
            tracing::info!(%game_id, deleted, "parcel store purged after the game ended");
            Ok(deleted)
        })
    }

    fn lookup<'a>(&'a self, game_id: Uuid, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            let mut unique = bbls.to_vec();
            unique.sort_unstable();
            unique.dedup();
            self.lookup_stored(game_id, &unique).await
        })
    }
}
