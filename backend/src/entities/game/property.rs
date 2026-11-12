use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// A parcel's state in one game. Its address and map position live in the parcel API (by `bbl`).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Property {
    pub game_id: Uuid,
    pub bbl: i64,
    pub owner_player_id: Option<Uuid>, // None = on the market (or foreclosed)
    pub worth: i64,
    pub health: String, // intact | enhanced | burnt
    // When the market (or a player leaving) listed it; None = a starting property. History, not a
    // status: a buy or an auction win keeps it (joins tell starts from listings by it), and "on the
    // market" is owner None and not foreclosed.
    pub listed_at: Option<DateTime<Utc>>,
    pub vested: i64,    // lifetime total invested
    pub uninsured: i64, // worth investments added since the last burn: not insured or marked up on a sale
    pub apy: f64,
    pub burns: i32,
    pub foreclosed: bool,
    pub on_auction: bool,
}

pub const INTACT: &str = "intact";
pub const ENHANCED: &str = "enhanced";
pub const BURNT: &str = "burnt";

// apy is numeric in Postgres; the game only shows it, so read it as a float.
macro_rules! property_columns {
    () => {
        "game_id, bbl, owner_player_id, worth, health, listed_at, vested, uninsured, apy::float8 AS apy, burns, \
         foreclosed, on_auction"
    };
}
pub(crate) use property_columns;
