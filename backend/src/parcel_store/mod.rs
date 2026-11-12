//! The backend's own copy of the parcel catalogue: a local SQLite file (`PARCEL_DB_PATH`, default
//! `data/parcels.sqlite`), separate from the Postgres that holds games and accounts. One row per BBL:
//! the parcel's full JSON as the parcel API sends it (every field, so clients get the whole parcel),
//! with Latitude / Longitude as columns too (for map queries later).
//!
//! The rows are written when parcels enter a game (`storing.rs`: starting properties, market
//! listings), so clients read them from here, never from the parcel API. **One game at a time**
//! (for now): when a game starts, the store is emptied down to that game's starting parcels.

pub mod storing;

use std::path::Path;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use crate::parcel_api::Parcel;

pub struct ParcelStore {
    pool: SqlitePool,
}

impl ParcelStore {
    /// Opens the file, creating it (and its directory) if it's missing.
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
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS parcel (
                bbl INTEGER PRIMARY KEY,
                latitude REAL,
                longitude REAL,
                json TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await?;
        Ok(Self { pool })
    }

    /// The stored parcels among `bbls` (the others are skipped).
    pub async fn get_many(&self, bbls: &[i64]) -> Result<Vec<Parcel>, sqlx::Error> {
        if bbls.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT json FROM parcel WHERE bbl IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(bbls).expect("a list of numbers"))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|json| serde_json::from_str(json).map_err(|e| sqlx::Error::Decode(Box::new(e))))
            .collect()
    }

    /// Stores these parcels (their full JSON), replacing any stored before.
    pub async fn put_many(&self, parcels: &[Parcel]) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        insert(&mut tx, parcels).await?;
        tx.commit().await
    }

    /// Empties the store and keeps only `parcels` (one transaction); returns how many rows were
    /// deleted. Called when a game starts: one game at a time for now, so nothing else needs them.
    pub async fn replace_all(&self, parcels: &[Parcel]) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let deleted = sqlx::query("DELETE FROM parcel")
            .execute(&mut *tx)
            .await?
            .rows_affected();
        insert(&mut tx, parcels).await?;
        tx.commit().await?;
        Ok(deleted)
    }

    /// Deletes every stored parcel except `keep`; returns how many it deleted. Called when a game
    /// is torn down, so the next game starts from an empty store (the games still in the database
    /// keep theirs).
    pub async fn retain(&self, keep: &[i64]) -> Result<u64, sqlx::Error> {
        let keep = serde_json::to_string(keep).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
        Ok(
            sqlx::query("DELETE FROM parcel WHERE bbl NOT IN (SELECT value FROM json_each(?))")
                .bind(keep)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }

    /// How many parcels are stored (the startup line).
    pub async fn count(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT count(*) FROM parcel")
            .fetch_one(&self.pool)
            .await
    }
}

async fn insert(tx: &mut sqlx::SqliteConnection, parcels: &[Parcel]) -> Result<(), sqlx::Error> {
    for parcel in parcels {
        let json = serde_json::to_string(parcel).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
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
    Ok(())
}
