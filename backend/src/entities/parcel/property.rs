use serde::{Deserialize, Serialize};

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
