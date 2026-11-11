//! Client for the parcel API (../parcelAPI): the read-only catalogue of NYC parcels.
//! Behind a trait so tests run against an in-process fake instead of the real service.

use std::{future::Future, pin::Pin};

use serde::{Deserialize, Serialize};

#[cfg(test)]
pub mod fake;

/// A parcel as the parcel API sends it (only the fields the game uses; same names as its JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(non_snake_case)] // the parcel API's field names
pub struct Parcel {
    pub BBL: i64,
    pub Address: String,
    pub Borough: Option<String>,
    pub ZipCode: Option<i64>,
    pub Latitude: Option<f64>,
    pub Longitude: Option<f64>,
    pub curmkttot: Option<f64>, // market value: the real price
    pub curtaxclass: Option<String>,
}

impl Parcel {
    /// What the property is worth in this game: the real price scaled down, at least $1.
    pub fn worth(&self, price_scale: i32) -> i64 {
        ((self.curmkttot.unwrap_or(0.0) / f64::from(price_scale)).round() as i64).max(1)
    }
}

pub type ParcelResult<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

pub trait ParcelApi: Send + Sync {
    /// One starting house: the cheapest real house near a random spot far from `keep_away_from`
    /// (the other players' starts), never one of `exclude`. None if the catalogue has nothing left.
    fn starting_property<'a>(
        &'a self,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>>;
    /// Up to `amount` random parcels, none of them in `exclude`.
    fn random_set<'a>(&'a self, amount: usize, exclude: &'a [i64])
    -> ParcelResult<'a, Vec<Parcel>>;
    /// These parcels (unknown BBLs are skipped).
    fn lookup<'a>(&'a self, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>>;
}

/// The real parcel API over HTTP (`PARCEL_URL`).
pub struct HttpParcelApi {
    base_url: String,
    http: reqwest::Client,
}

impl HttpParcelApi {
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            http: reqwest::Client::new(),
        }
    }

    async fn post(&self, path: &str, body: serde_json::Value) -> Result<Vec<Parcel>, String> {
        let url = format!("{}{path}", self.base_url);
        let res = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        if !res.status().is_success() {
            return Err(format!(
                "{url}: {} {}",
                res.status(),
                res.text().await.unwrap_or_default()
            ));
        }
        res.json().await.map_err(|e| format!("{url}: {e}"))
    }
}

impl ParcelApi for HttpParcelApi {
    fn starting_property<'a>(
        &'a self,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>> {
        Box::pin(async move {
            let body = serde_json::json!({ "exclude": exclude, "keepAwayFrom": keep_away_from });
            Ok(self
                .post("/startingProperties?amount=1", body)
                .await?
                .into_iter()
                .next())
        })
    }

    fn random_set<'a>(
        &'a self,
        amount: usize,
        exclude: &'a [i64],
    ) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            self.post(
                &format!("/generateRandomSet?amount={amount}"),
                serde_json::json!(exclude),
            )
            .await
        })
    }

    fn lookup<'a>(&'a self, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            if bbls.is_empty() {
                return Ok(Vec::new()); // the API refuses an empty list
            }
            self.post("/properties", serde_json::json!(bbls)).await
        })
    }
}
