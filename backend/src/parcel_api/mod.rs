//! Client for the parcel API (../parcelAPI): the read-only catalogue of NYC parcels.
//! Behind a trait so tests run against an in-process fake instead of the real service.

use std::{future::Future, pin::Pin, time::Duration};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use uuid::Uuid;

#[cfg(test)]
pub mod fake;

/// A parcel as the parcel API sends it: the fields the game uses, typed, and every other one in
/// `rest`, so it serializes back to the same JSON (same names) for clients and the parcel store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)] // the parcel API's field names
pub struct Parcel {
    pub BBL: i64,
    pub Address: String,
    pub Borough: Option<String>,
    pub ZipCode: Option<i64>,
    pub Latitude: Option<f64>,
    pub Longitude: Option<f64>,
    pub curmkttot: Option<serde_json::Number>, // market value: the real price (a Number, so it's sent back as it came: 537000, not 537000.0)
    pub curtaxclass: Option<String>,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

/// Real parcels as JSON (5,000 sampled, 2026-11-11): median 706 B, p99 1.2 KB, max 57.6 KB.
pub const EVENT_PARCEL_MAX_BYTES: usize = 4096;

impl Parcel {
    /// What the property is worth in this game: the real price scaled down, at least $1.
    pub fn worth(&self, price_scale: i32) -> i64 {
        let price = self.curmkttot.as_ref().and_then(serde_json::Number::as_f64);
        ((price.unwrap_or(0.0) / f64::from(price_scale)).round() as i64).max(1)
    }

    /// The parcel for a realtime event: the whole parcel, unless it's over `EVENT_PARCEL_MAX_BYTES`
    /// (a rare huge lot outline): then without the outline (`points`, `parts` left out), which
    /// clients fetch from `POST /games/{id}/parcels`. Keeps a 15-listing market event under ~60 KB.
    pub fn for_event(&self) -> Value {
        let mut json = serde_json::to_value(self).expect("a parcel serializes");
        if json.to_string().len() > EVENT_PARCEL_MAX_BYTES
            && let Value::Object(fields) = &mut json
        {
            fields.remove("points");
            fields.remove("parts");
        }
        json
    }
}

/// The lot outline's fields (`parts`/`points` and their shape metadata): the map draws them, an
/// MCP agent doesn't need them, and they are most of a parcel's size.
const OUTLINE_FIELDS: [&str; 9] = [
    "points",
    "parts",
    "num_points",
    "num_parts",
    "shape_type",
    "bbox_xmin",
    "bbox_ymin",
    "bbox_xmax",
    "bbox_ymax",
];

/// For MCP results: drops the outline from every parcel in an event payload's `parcels` (market
/// refreshes, joins). The WebSocket keeps them (the map needs them); get_parcels has them all.
pub fn strip_outlines(payload: &mut Value) {
    let Some(parcels) = payload.get_mut("parcels").and_then(Value::as_array_mut) else {
        return;
    };
    for parcel in parcels.iter_mut().filter_map(Value::as_object_mut) {
        for field in OUTLINE_FIELDS {
            parcel.remove(field);
        }
    }
}

pub type ParcelResult<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// The methods that serve a game take its id: the parcel store (`StoringParcelApi`) indexes and
/// scopes its parcels by game; the parcel API itself ignores it.
pub trait ParcelApi: Send + Sync {
    /// One starting house for a player joining `game_id`: the cheapest real house near a random
    /// spot far from `keep_away_from` (the other players' starts), never one of `exclude`. None if
    /// the catalogue has nothing left.
    fn starting_property<'a>(
        &'a self,
        game_id: Uuid,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>>;
    /// Up to `amount` random parcels for `game_id` (None: for no game, e.g. dev properties), none
    /// of them in `exclude`.
    fn random_set<'a>(
        &'a self,
        game_id: Option<Uuid>,
        amount: usize,
        exclude: &'a [i64],
    ) -> ParcelResult<'a, Vec<Parcel>>;
    /// These parcels of `game_id` (unknown BBLs, and for the store BBLs not in that game, are skipped).
    fn lookup<'a>(&'a self, game_id: Uuid, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>>;
    /// A game just started with these starting properties: the parcel store makes sure it has
    /// them; nothing to do for the parcel API itself.
    fn game_started<'a>(&'a self, _game_id: Uuid, _starting: &'a [i64]) -> ParcelResult<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// A game ended and was torn down: the parcel store drops its parcels that no other game has
    /// (never one in `keep`: those of the games still in the database) and returns how many it
    /// dropped; 0 for the parcel API.
    fn game_torn_down<'a>(&'a self, _game_id: Uuid, _keep: &'a [i64]) -> ParcelResult<'a, u64> {
        Box::pin(async { Ok(0) })
    }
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
            // Bounded, so a parcel API that doesn't answer (e.g. a wrong private address) fails the
            // request instead of hanging it. Every call takes milliseconds.
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .build()
                .expect("an HTTP client"),
        }
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> Result<Vec<T>, String> {
        let url = format!("{}{path}", self.base_url);
        let res = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("{url}: {}", crate::error::chain(&e)))?;
        if !res.status().is_success() {
            return Err(format!(
                "{url}: {} {}",
                res.status(),
                res.text().await.unwrap_or_default()
            ));
        }
        res.json()
            .await
            .map_err(|e| format!("{url}: {}", crate::error::chain(&e)))
    }
}

impl ParcelApi for HttpParcelApi {
    fn starting_property<'a>(
        &'a self,
        _game_id: Uuid,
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
        _game_id: Option<Uuid>,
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

    fn lookup<'a>(&'a self, _game_id: Uuid, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>> {
        Box::pin(async move {
            if bbls.is_empty() {
                return Ok(Vec::new()); // the API refuses an empty list
            }
            self.post("/properties", serde_json::json!(bbls)).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fields the parcel API adds later (e.g. PropertyType) pass through untouched: they land in
    /// `rest`, and the store, the endpoint and the events serialize the whole parcel.
    #[test]
    fn unknown_fields_pass_through() {
        let sent = serde_json::json!({
            "BBL": 4002150015_i64, "Address": "41-29 38 STREET", "Borough": "QN", "ZipCode": 11101,
            "Latitude": 40.75, "Longitude": -73.92, "curmkttot": 1180000, "curtaxclass": "1",
            "LandUse": "01", "BldgClass": "A1", "NumFloors": 2, "UnitsRes": 1, "YearBuilt": 1925,
            "PropertyType": "One & two family homes", "PropertyTypeSource": "landuse",
            "points": [[1.0, 2.0]], "parts": [0]
        });
        let parcel: Parcel = serde_json::from_value(sent.clone()).unwrap();
        assert_eq!(parcel.rest["PropertyType"], "One & two family homes");
        assert_eq!(serde_json::to_value(&parcel).unwrap(), sent);
        assert_eq!(parcel.for_event(), sent);
    }

    #[test]
    fn events_carry_the_whole_parcel_unless_its_outline_is_huge() {
        let fake = fake::FakeParcels::new();
        let small = fake.get(fake::FIRST_BBL).clone();
        assert_eq!(
            small.for_event(),
            serde_json::to_value(&small).unwrap(),
            "whole"
        );

        let mut huge = small.clone();
        let points: Vec<[f64; 2]> = (0..500)
            .map(|i| [1_000_000.5 + f64::from(i), 200_000.25])
            .collect();
        huge.rest.insert("points".into(), serde_json::json!(points));
        let event = huge.for_event();
        assert!(event.get("points").is_none() && event.get("parts").is_none());
        assert_eq!(event["Address"], small.Address);
        assert_eq!(event["AssessTot"], small.rest["AssessTot"]);
        assert!(event.to_string().len() <= EVENT_PARCEL_MAX_BYTES);
    }
}
