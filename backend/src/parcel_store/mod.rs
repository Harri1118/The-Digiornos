//! The backend's own copy of the parcel catalogue: a local SQLite file (`PARCEL_DB_PATH`, default
//! `data/parcels.sqlite`), separate from the Postgres that holds games and accounts. One row per BBL
//! in `parcel`: the parcel's full JSON as the parcel API sends it (every field, so clients get the
//! whole parcel), with Latitude / Longitude as columns too (for map queries later).
//!
//! Indexed per game: `game_parcel (game_id, bbl)` says which games each stored parcel is in. Rows
//! are written when parcels enter a game (`storing.rs`: starting properties, market listings),
//! lookups are scoped to one game, and a game's teardown drops only the parcels no other game has,
//! so games running side by side never evict each other's parcels.

pub mod storing;

use std::path::Path;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use uuid::Uuid;

use crate::parcel_api::Parcel;

pub struct ParcelStore {
    pool: SqlitePool,
}

/// What `sync_games` changed (the startup line).
#[derive(Debug, Default, PartialEq)]
pub struct Synced {
    /// Membership rows added for games in Postgres the store didn't index yet.
    pub added: u64,
    /// Games those rows belong to.
    pub games: usize,
    /// Membership rows of games no longer in Postgres, dropped.
    pub stale: u64,
    /// Parcels no game has any more, dropped.
    pub purged: u64,
}

impl ParcelStore {
    /// Opens the file, creating it (and its directory, and the tables) if it's missing.
    pub async fn open(path: &Path) -> Result<Self, sqlx::Error> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal); // readers don't wait for a writer
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        for ddl in [
            "CREATE TABLE IF NOT EXISTS parcel (
                bbl INTEGER PRIMARY KEY,
                latitude REAL,
                longitude REAL,
                json TEXT NOT NULL
            )",
            // Which games each parcel is in (a BBL can be in several). No foreign key to `parcel`:
            // a member whose JSON is missing is fetched on its next lookup.
            "CREATE TABLE IF NOT EXISTS game_parcel (
                game_id TEXT NOT NULL,
                bbl INTEGER NOT NULL,
                PRIMARY KEY (game_id, bbl)
            )",
            "CREATE INDEX IF NOT EXISTS game_parcel_bbl ON game_parcel (bbl)",
        ] {
            sqlx::query(ddl).execute(&pool).await?;
        }
        Ok(Self { pool })
    }

    /// The stored parcels among `bbls` (the others are skipped), whatever game they're in.
    pub async fn get_many(&self, bbls: &[i64]) -> Result<Vec<Parcel>, sqlx::Error> {
        if bbls.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT json FROM parcel WHERE bbl IN (SELECT value FROM json_each(?))",
        )
        .bind(list(bbls))
        .fetch_all(&self.pool)
        .await?;
        decode(rows)
    }

    /// This game's stored parcels among `bbls`: members whose JSON is stored.
    pub async fn get_game(&self, game_id: Uuid, bbls: &[i64]) -> Result<Vec<Parcel>, sqlx::Error> {
        if bbls.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT p.json FROM game_parcel g JOIN parcel p ON p.bbl = g.bbl
             WHERE g.game_id = ? AND g.bbl IN (SELECT value FROM json_each(?))",
        )
        .bind(game_id.to_string())
        .bind(list(bbls))
        .fetch_all(&self.pool)
        .await?;
        decode(rows)
    }

    /// Which of `bbls` are in this game (stored or not).
    pub async fn members(&self, game_id: Uuid, bbls: &[i64]) -> Result<Vec<i64>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT bbl FROM game_parcel WHERE game_id = ? AND bbl IN (SELECT value FROM json_each(?))",
        )
        .bind(game_id.to_string())
        .bind(list(bbls))
        .fetch_all(&self.pool)
        .await
    }

    /// Stores these parcels (their full JSON, replacing any stored before) as in this game.
    pub async fn put_many(&self, game_id: Uuid, parcels: &[Parcel]) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        for parcel in parcels {
            let json =
                serde_json::to_string(parcel).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
            sqlx::query(
                "INSERT INTO parcel (bbl, latitude, longitude, json) VALUES (?, ?, ?, ?)
                 ON CONFLICT (bbl) DO UPDATE SET latitude = excluded.latitude,
                     longitude = excluded.longitude, json = excluded.json",
            )
            .bind(parcel.BBL)
            .bind(parcel.Latitude)
            .bind(parcel.Longitude)
            .bind(json)
            .execute(&mut *tx)
            .await?;
        }
        let bbls: Vec<i64> = parcels.iter().map(|p| p.BBL).collect();
        add_members(&mut tx, game_id, &bbls).await?;
        tx.commit().await
    }

    /// Records these BBLs as in this game (their JSON may be stored already, or come later).
    pub async fn add_members(&self, game_id: Uuid, bbls: &[i64]) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let added = add_members(&mut tx, game_id, bbls).await?;
        tx.commit().await?;
        Ok(added)
    }

    /// A game is gone: drops its membership, then every parcel no game has any more, except
    /// `keep` (the BBLs of the games still in Postgres: a safety net). Returns the parcels dropped.
    pub async fn drop_game(&self, game_id: Uuid, keep: &[i64]) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM game_parcel WHERE game_id = ?")
            .bind(game_id.to_string())
            .execute(&mut *tx)
            .await?;
        let purged = purge_unused(&mut tx, keep).await?;
        tx.commit().await?;
        Ok(purged)
    }

    /// Makes the index match Postgres (at startup): `games` is every (game, BBL) in
    /// `game_property`. Adds the missing membership (a file from before the index, or one that
    /// missed a write), drops that of games gone from Postgres, then the parcels no game has.
    pub async fn sync_games(&self, games: &[(Uuid, i64)]) -> Result<Synced, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let mut synced = Synced::default();
        let mut by_game: std::collections::BTreeMap<Uuid, Vec<i64>> = Default::default();
        for (game_id, bbl) in games {
            by_game.entry(*game_id).or_default().push(*bbl);
        }
        for (game_id, bbls) in &by_game {
            let added = add_members(&mut tx, *game_id, bbls).await?;
            if added > 0 {
                synced.added += added;
                synced.games += 1;
            }
        }
        let live: Vec<String> = by_game.keys().map(Uuid::to_string).collect();
        synced.stale = sqlx::query(
            "DELETE FROM game_parcel WHERE game_id NOT IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(&live).expect("a list of strings"))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        synced.purged = purge_unused(&mut tx, &[]).await?;
        tx.commit().await?;
        Ok(synced)
    }

    /// How many parcels are stored (the startup line).
    pub async fn count(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT count(*) FROM parcel")
            .fetch_one(&self.pool)
            .await
    }
}

fn list(bbls: &[i64]) -> String {
    serde_json::to_string(bbls).expect("a list of numbers")
}

fn decode(rows: Vec<String>) -> Result<Vec<Parcel>, sqlx::Error> {
    rows.iter()
        .map(|json| serde_json::from_str(json).map_err(|e| sqlx::Error::Decode(Box::new(e))))
        .collect()
}

async fn add_members(
    tx: &mut sqlx::SqliteConnection,
    game_id: Uuid,
    bbls: &[i64],
) -> Result<u64, sqlx::Error> {
    if bbls.is_empty() {
        return Ok(0);
    }
    Ok(sqlx::query(
        "INSERT OR IGNORE INTO game_parcel (game_id, bbl) SELECT ?, value FROM json_each(?)",
    )
    .bind(game_id.to_string())
    .bind(list(bbls))
    .execute(&mut *tx)
    .await?
    .rows_affected())
}

/// Deletes the parcels no game has, except `keep`.
async fn purge_unused(tx: &mut sqlx::SqliteConnection, keep: &[i64]) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "DELETE FROM parcel WHERE bbl NOT IN (SELECT bbl FROM game_parcel)
         AND bbl NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(list(keep))
    .execute(&mut *tx)
    .await?
    .rows_affected())
}
