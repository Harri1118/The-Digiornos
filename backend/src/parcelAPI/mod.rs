//! Client for the parcel API (../parcelAPI): the read-only catalogue of NYC parcels.
//! Behind a trait so tests run against an in-process fake instead of the real service.

use std::{future::Future, pin::Pin};

#[cfg(test)]
pub mod fake;

use crate::entities::parcel::property::Parcel;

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
