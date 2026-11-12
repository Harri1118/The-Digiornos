//! The parcel API with the parcel store in front: every parcel that enters a game (a starting
//! property at a join, market listings at a refresh) is saved to the store in the same step, and
//! lookups (`POST /games/{id}/parcels`, addresses in messages) are served from the store.
//!
//! A lookup that finds parcels missing from the store (e.g. a store emptied by a redeploy without a
//! volume) fetches them from the parcel API once and stores them: a fallback, logged at warn.

use std::collections::HashSet;
use std::sync::Arc;

use uuid::Uuid;

use super::ParcelStore;
use crate::parcel_api::{Parcel, ParcelApi, ParcelResult};

pub struct StoringParcelApi {
    store: ParcelStore,
    api: Arc<dyn ParcelApi>,
    /// One fallback fetch at a time: requests missing the same BBLs at once wait for the first to
    /// store them instead of all asking the parcel API.
    fill: tokio::sync::Mutex<()>,
}

impl StoringParcelApi {
    pub fn new(store: ParcelStore, api: Arc<dyn ParcelApi>) -> Self {
        Self {
            store,
            api,
            fill: tokio::sync::Mutex::new(()),
        }
    }

    /// Saves parcels that just came from the parcel API. A failed write is logged, not fatal: the
    /// game goes on, and a later lookup fetches them again.
    async fn save(&self, parcels: &[Parcel]) {
        if let Err(err) = self.store.put_many(parcels).await {
            tracing::error!(parcels = parcels.len(), error = %err, "parcel store write failed");
        }
    }

    /// The stored parcels among `bbls`. A store that can't be read counts as empty (logged).
    async fn stored(&self, bbls: &[i64]) -> Vec<Parcel> {
        self.store.get_many(bbls).await.unwrap_or_else(|err| {
            tracing::error!(bbls = bbls.len(), error = %err, "parcel store read failed");
            Vec::new()
        })
    }

    async fn lookup_stored(&self, bbls: &[i64]) -> Result<Vec<Parcel>, String> {
        let mut found = self.stored(bbls).await;
        if found.len() == bbls.len() {
            return Ok(found);
        }
        let _fill = self.fill.lock().await;
        // Another request may have stored some of them while this one waited.
        let not_stored = missing(bbls, &found);
        found.extend(self.stored(&not_stored).await);
        let to_fetch = missing(&not_stored, &found);
        if to_fetch.is_empty() {
            return Ok(found);
        }
        tracing::warn!(
            missing = to_fetch.len(),
            asked = bbls.len(),
            "parcels missing from the parcel store: fetching them from the parcel API \
             (an empty store after a redeploy without a volume?)"
        );
        let fetched = self.api.lookup(&to_fetch).await?;
        self.save(&fetched).await;
        found.extend(fetched);
        Ok(found)
    }
}

/// `bbls` that aren't among `found`.
fn missing(bbls: &[i64], found: &[Parcel]) -> Vec<i64> {
    let have: HashSet<i64> = found.iter().map(|p| p.BBL).collect();
    bbls.iter().copied().filter(|b| !have.contains(b)).collect()
}

impl ParcelApi for StoringParcelApi {
    fn starting_property<'a>(
        &'a self,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>> {
        Box::pin(async move {
            let parcel = self.api.starting_property(exclude, keep_away_from).await?;
            if let Some(parcel) = &parcel {
                self.save(std::slice::from_ref(parcel)).await;
            }
            Ok(parcel)
        })
    }

    fn random_set<'a>(
        &'a self,
        amount: usize,
        exclude: &'a [i64],
    ) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            let parcels = self.api.random_set(amount, exclude).await?;
            self.save(&parcels).await;
            Ok(parcels)
        })
    }

    /// One game at a time (for now): a start empties the store, keeping only the new game's
    /// starting parcels (its market listings are saved by the refresh that follows).
    fn game_started<'a>(&'a self, game_id: Uuid, starting: &'a [i64]) -> ParcelResult<'a, ()> {
        Box::pin(async move {
            let parcels = self.lookup(starting).await?;
            let deleted = self
                .store
                .replace_all(&parcels)
                .await
                .map_err(|err| format!("parcel store: {err}"))?;
            tracing::info!(%game_id, deleted, kept = parcels.len(), "parcel store cleared for the new game");
            Ok(())
        })
    }

    /// The game is gone from the database: drop its parcels (everything not in `keep`).
    fn game_torn_down<'a>(&'a self, game_id: Uuid, keep: &'a [i64]) -> ParcelResult<'a, u64> {
        Box::pin(async move {
            let deleted = self
                .store
                .retain(keep)
                .await
                .map_err(|err| format!("parcel store: {err}"))?;
            tracing::info!(%game_id, deleted, kept = keep.len(), "parcel store purged after the game ended");
            Ok(deleted)
        })
    }

    fn lookup<'a>(&'a self, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            let mut unique = bbls.to_vec();
            unique.sort_unstable();
            unique.dedup();
            self.lookup_stored(&unique).await
        })
    }
}
