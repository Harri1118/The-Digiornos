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
    pub acquired_at: Option<DateTime<Utc>>, // when the current owner got it; None = no owner
    /// The current owner has burnt it (one insurance claim per ownership): they can't burn it again
    /// while they own it, repaired or not. Cleared on every change of owner; false with no owner.
    pub insurance_claimed: bool,
    /// When its owner may burn it (acquired_at + the insurance waiting period, `rules::burnable_at`).
    /// Not stored: filled in for the snapshot and action results (`with_burnable_at`), else None.
    #[sqlx(default)]
    pub burnable_at: Option<DateTime<Utc>>,
}

pub const INTACT: &str = "intact";
pub const ENHANCED: &str = "enhanced";
pub const BURNT: &str = "burnt";

// apy is numeric in Postgres; the game only shows it, so read it as a float.
macro_rules! property_columns {
    () => {
        "game_id, bbl, owner_player_id, worth, health, listed_at, vested, uninsured, apy::float8 AS apy, burns, \
         foreclosed, on_auction, acquired_at, insurance_claimed"
    };
}
pub(crate) use property_columns;
