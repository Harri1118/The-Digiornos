//! Properties for the webapp's dev games (local, simulated): random real parcels with a random game
//! state, shaped like the snapshot's properties, so a dev game draws and plays like an online one.
//! Nothing is stored in Postgres: the webapp deals the owned ones to its players itself.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use rand::RngExt;
use rand::seq::SliceRandom;
use serde::Serialize;

use super::rules::{BURNT_WORTH, INVEST_STEP};
use crate::entities::game::property::{BURNT, ENHANCED, INTACT};
use crate::error::{ApiError, ApiResult};
use crate::parcel_api::{Parcel, ParcelApi};

pub const MAX_AMOUNT: usize = 20;
pub const DEFAULT_AMOUNT: usize = 10;
/// The game's default price scale (`create_game`): worth = market value / 100.
const PRICE_SCALE: i32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DevState {
    Vacant,    // on the market: unowned, intact
    Owned,     // dealt to a player: intact, sometimes Enhanced
    Destroyed, // dealt to a player and burnt
}

/// A dev property: the snapshot's property fields (no `game_id`: there's no game), the state it was
/// dealt, and the whole parcel as the parcel API sent it.
#[derive(Debug, Serialize)]
pub struct DevProperty {
    pub bbl: i64,
    pub owner_player_id: Option<uuid::Uuid>, // always None: the webapp deals owned ones
    pub worth: i64,
    pub health: &'static str,
    pub listed_at: Option<DateTime<Utc>>, // vacant: on the market since now; dealt: None (a start)
    pub vested: i64,
    pub uninsured: i64, // always 0: a dealt property hasn't been invested in during this game
    pub apy: f64,
    pub burns: i32,
    pub foreclosed: bool,
    pub on_auction: bool,
    pub state: DevState,
    pub parcel: Parcel,
}

/// `n` states, shuffled: about 40% owned, 30% vacant, 30% destroyed (±1 each time), and from 3 on
/// every state at least once.
pub fn deal_states<R: rand::Rng + ?Sized>(n: usize, rng: &mut R) -> Vec<DevState> {
    let jitter =
        |rng: &mut R, x: f64| (x.round() as i64 + rng.random_range(-1..=1)).max(0) as usize;
    let floor = usize::from(n >= 3);
    let mut owned = jitter(rng, n as f64 * 0.4).clamp(floor, n - floor);
    let mut destroyed = jitter(rng, n as f64 * 0.3).clamp(floor, n - owned);
    // Leave room for a vacant one (taken from the bigger of the other two).
    if n >= 3 && owned + destroyed == n {
        if owned > destroyed {
            owned -= 1;
        } else {
            destroyed -= 1;
        }
    }
    let mut states: Vec<DevState> = std::iter::repeat_n(DevState::Owned, owned)
        .chain(std::iter::repeat_n(DevState::Destroyed, destroyed))
        .chain(std::iter::repeat_n(DevState::Vacant, n - owned - destroyed))
        .collect();
    states.shuffle(rng);
    states
}

/// The game state for one parcel dealt `state`.
fn dev_property<R: rand::Rng + ?Sized>(
    parcel: Parcel,
    state: DevState,
    now: DateTime<Utc>,
    rng: &mut R,
) -> DevProperty {
    let full = parcel.worth(PRICE_SCALE);
    let mut p = DevProperty {
        bbl: parcel.BBL,
        owner_player_id: None,
        worth: full,
        health: INTACT,
        listed_at: None,
        vested: 0,
        uninsured: 0,
        apy: 0.0,
        burns: 0,
        foreclosed: false,
        on_auction: false,
        state,
        parcel,
    };
    match state {
        DevState::Vacant => p.listed_at = Some(now),
        // About one owned property in three has been renovated: Enhanced is vested >= half its worth.
        DevState::Owned if rng.random_ratio(1, 3) => {
            p.health = ENHANCED;
            p.vested =
                ((full + 2 * INVEST_STEP - 1) / (2 * INVEST_STEP) * INVEST_STEP).max(INVEST_STEP);
            p.apy = f64::from(rng.random_range(40..=90)) / 1000.0;
        }
        DevState::Owned => {}
        DevState::Destroyed => {
            p.health = BURNT;
            p.burns = rng.random_range(1..=3);
            p.worth = ((full as f64 * BURNT_WORTH).round() as i64).max(1);
        }
    }
    p
}

/// GET /dev/properties: `amount` random parcels from the parcel API, each with a random state, or
/// all in `only` (the webapp's dev market loop asks for vacant ones: new listings).
pub async fn dev_properties(
    parcels: &dyn ParcelApi,
    amount: usize,
    only: Option<DevState>,
) -> ApiResult<Vec<DevProperty>> {
    if !(1..=MAX_AMOUNT).contains(&amount) {
        return Err(ApiError::bad_request(format!(
            "amount must be between 1 and {MAX_AMOUNT}."
        )));
    }
    let found = parcels.random_set(None, amount, &[]).await.map_err(|err| {
        ApiError::new(StatusCode::BAD_GATEWAY, "Can't reach the parcel API.").log_as(format!(
            "parcel API random set failed (dev properties, amount {amount}): {err}"
        ))
    })?;
    let mut rng = rand::rng();
    let states = match only {
        Some(state) => vec![state; found.len()],
        None => deal_states(found.len(), &mut rng),
    };
    let now = Utc::now();
    let dealt: Vec<DevProperty> = found
        .into_iter()
        .zip(states)
        .map(|(parcel, state)| dev_property(parcel, state, now, &mut rng))
        .collect();
    let count = |s: DevState| dealt.iter().filter(|p| p.state == s).count();
    tracing::info!(
        amount,
        only = ?only,
        owned = count(DevState::Owned),
        vacant = count(DevState::Vacant),
        destroyed = count(DevState::Destroyed),
        "dev properties dealt"
    );
    Ok(dealt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_sum_to_n_with_every_state_from_3_on() {
        let mut rng = rand::rng();
        for n in 0..=MAX_AMOUNT {
            for _ in 0..200 {
                let states = deal_states(n, &mut rng);
                assert_eq!(states.len(), n);
                if n >= 3 {
                    for s in [DevState::Vacant, DevState::Owned, DevState::Destroyed] {
                        assert!(states.contains(&s), "{n}: no {s:?} in {states:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn ten_is_about_4_owned_3_vacant_3_destroyed() {
        let mut rng = rand::rng();
        for _ in 0..500 {
            let states = deal_states(10, &mut rng);
            let count = |s| states.iter().filter(|x| **x == s).count();
            assert!((3..=5).contains(&count(DevState::Owned)), "{states:?}");
            assert!((2..=4).contains(&count(DevState::Destroyed)), "{states:?}");
            assert!((1..=5).contains(&count(DevState::Vacant)), "{states:?}");
        }
    }
}
