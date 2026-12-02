//! An in-process parcel API for tests: a 30 x 30 grid of houses ~1.4 miles apart, pricier the
//! further along the grid, so "the cheapest one far enough from the others" is predictable.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use uuid::Uuid;

use super::{ParcelApi, ParcelResult};
use crate::parcel_api::Parcel;

pub const FIRST_BBL: i64 = 9_000_000_000;
const SIDE: i64 = 30;
pub const MIN_MILES: f64 = 3.0;

pub struct FakeParcels {
    parcels: Vec<Parcel>,
    /// (exclude, keep_away_from) of every starting_property call, to check what joins asked for.
    pub starting_calls: Mutex<Vec<(Vec<i64>, Vec<i64>)>>,
    /// How many lookup calls reached the "parcel API" (to check what the parcel store answers itself).
    pub lookup_calls: AtomicUsize,
    /// While true, lookups, random sets and starting properties fail like an unreachable parcel API.
    pub down: AtomicBool,
}

impl FakeParcels {
    pub fn new() -> Self {
        let parcels = (0..SIDE * SIDE)
            .map(|i| Parcel {
                BBL: FIRST_BBL + i,
                Address: format!("{i} Fake Street"),
                Borough: Some("BK".into()),
                ZipCode: Some(11201),
                Latitude: Some(40.5 + (i / SIDE) as f64 * 0.02),
                Longitude: Some(-74.2 + (i % SIDE) as f64 * 0.02),
                curmkttot: Some((1_000_000 + i * 1_000).into()),
                curtaxclass: Some("1".into()),
                // The real API sends more fields than `Parcel` types (and the lot's outline).
                rest: serde_json::json!({ "AssessTot": i * 100, "points": [[1.0, 2.0], [3.0, 4.0]], "parts": [0] })
                    .as_object()
                    .unwrap()
                    .clone(),
            })
            .collect();
        Self {
            parcels,
            starting_calls: Mutex::new(Vec::new()),
            lookup_calls: AtomicUsize::new(0),
            down: AtomicBool::new(false),
        }
    }

    pub fn get(&self, bbl: i64) -> &Parcel {
        self.parcels
            .iter()
            .find(|p| p.BBL == bbl)
            .expect("a fake parcel")
    }

    /// Rough distance in miles (fine at NYC's latitude).
    pub fn miles(a: &Parcel, b: &Parcel) -> f64 {
        let dlat = (a.Latitude.unwrap() - b.Latitude.unwrap()) * 69.0;
        let dlon = (a.Longitude.unwrap() - b.Longitude.unwrap()) * 52.5;
        dlat.hypot(dlon)
    }
}

impl ParcelApi for FakeParcels {
    fn starting_property<'a>(
        &'a self,
        _game_id: Uuid,
        exclude: &'a [i64],
        keep_away_from: &'a [i64],
    ) -> ParcelResult<'a, Option<Parcel>> {
        self.starting_calls
            .lock()
            .unwrap()
            .push((exclude.to_vec(), keep_away_from.to_vec()));
        if self.down.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err("http://fake-parcels/startingProperties: connection refused".into())
            });
        }
        let away: Vec<&Parcel> = keep_away_from.iter().map(|bbl| self.get(*bbl)).collect();
        let pick = self
            .parcels
            .iter()
            .filter(|p| !exclude.contains(&p.BBL) && !keep_away_from.contains(&p.BBL))
            .find(|p| away.iter().all(|a| Self::miles(p, a) >= MIN_MILES))
            .cloned();
        Box::pin(async move { Ok(pick) })
    }

    fn random_set<'a>(
        &'a self,
        _game_id: Option<Uuid>,
        amount: usize,
        exclude: &'a [i64],
    ) -> ParcelResult<'a, Vec<Parcel>> {
        if self.down.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err("http://fake-parcels/generateRandomSet: connection refused".into())
            });
        }
        let mut left: Vec<Parcel> = self
            .parcels
            .iter()
            .filter(|p| !exclude.contains(&p.BBL))
            .cloned()
            .collect();
        rand::seq::SliceRandom::shuffle(left.as_mut_slice(), &mut rand::rng());
        left.truncate(amount);
        Box::pin(async move { Ok(left) })
    }

    fn lookup<'a>(&'a self, _game_id: Uuid, bbls: &'a [i64]) -> ParcelResult<'a, Vec<Parcel>> {
        self.lookup_calls.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err("http://fake-parcels/properties: connection refused".into())
            });
        }
        let found = self
            .parcels
            .iter()
            .filter(|p| bbls.contains(&p.BBL))
            .cloned()
            .collect();
        Box::pin(async move { Ok(found) })
    }
}
