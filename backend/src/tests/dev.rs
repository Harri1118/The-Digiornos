//! GET /dev/properties: random parcels with random states for the webapp's dev games.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::{Router, http::Method, http::StatusCode};
use serde_json::{Value, json};

use crate::api::{self, AppState};
use crate::game::rules::{BURNT_WORTH, INVEST_STEP};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{call, test_pool};

async fn setup() -> (Arc<FakeParcels>, Router) {
    let fake = Arc::new(FakeParcels::new());
    let app = api::router(AppState {
        pool: test_pool().await,
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    (fake, app)
}

/// No login: no Authorization header.
async fn get(app: &Router, query: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::GET,
        &format!("/dev/properties{query}"),
        None,
        None,
    )
    .await
}

#[tokio::test]
async fn amount_is_1_to_20_default_10() {
    let (_, app) = setup().await;
    for query in ["?amount=0", "?amount=21", "?amount=abc", "?amount=-1"] {
        let (status, body) = get(&app, query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(
            body,
            json!({ "error": "amount must be between 1 and 20." }),
            "{query}"
        );
    }
    for (query, n) in [
        ("", 10),
        ("?amount=1", 1),
        ("?amount=20", 20),
        ("?amount=7", 7),
    ] {
        let (status, body) = get(&app, query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(body.as_array().unwrap().len(), n, "{query}");
    }
}

#[tokio::test]
async fn a_mix_of_vacant_owned_and_destroyed() {
    let (fake, app) = setup().await;
    let (status, body) = get(&app, "?amount=10").await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    let states: Vec<&str> = items.iter().map(|p| p["state"].as_str().unwrap()).collect();
    for s in ["vacant", "owned", "destroyed"] {
        assert!(states.contains(&s), "no {s} in {states:?}");
    }
    let bbls: BTreeSet<i64> = items.iter().map(|p| p["bbl"].as_i64().unwrap()).collect();
    assert_eq!(bbls.len(), 10, "distinct parcels");

    for p in items {
        let full = fake.get(p["bbl"].as_i64().unwrap()).worth(100);
        assert!(
            p["owner_player_id"].is_null() && p["foreclosed"] == false && p["on_auction"] == false
        );
        match p["state"].as_str().unwrap() {
            "vacant" => {
                assert_eq!(p["health"], "intact");
                assert!(
                    chrono::DateTime::parse_from_rfc3339(p["listed_at"].as_str().unwrap()).is_ok()
                );
                assert_eq!(
                    (
                        p["worth"].as_i64(),
                        p["vested"].as_i64(),
                        p["burns"].as_i64()
                    ),
                    (Some(full), Some(0), Some(0))
                );
            }
            "owned" => {
                assert!(p["listed_at"].is_null(), "a starting property");
                assert_eq!(
                    (p["worth"].as_i64(), p["burns"].as_i64()),
                    (Some(full), Some(0))
                );
                let vested = p["vested"].as_i64().unwrap();
                match p["health"].as_str().unwrap() {
                    "intact" => assert_eq!((vested, p["apy"].as_f64()), (0, Some(0.0))),
                    "enhanced" => {
                        assert!(vested * 2 >= full && vested % INVEST_STEP == 0 && vested > 0);
                        assert!((0.04..=0.09).contains(&p["apy"].as_f64().unwrap()));
                    }
                    other => panic!("owned but {other}"),
                }
            }
            "destroyed" => {
                assert_eq!(p["health"], "burnt");
                assert!(p["listed_at"].is_null());
                assert!(p["burns"].as_i64().unwrap() >= 1);
                assert_eq!(
                    p["worth"].as_i64().unwrap(),
                    ((full as f64 * BURNT_WORTH).round() as i64).max(1)
                );
            }
            other => panic!("unknown state {other}"),
        }
    }
}

#[tokio::test]
async fn the_snapshot_property_shape_plus_state_and_the_whole_parcel() {
    let (fake, app) = setup().await;
    let (_, body) = get(&app, "?amount=5").await;
    let keys: BTreeSet<&str> = [
        "bbl",
        "owner_player_id",
        "worth",
        "health",
        "listed_at",
        "vested",
        "uninsured",
        "apy",
        "burns",
        "foreclosed",
        "on_auction",
        "state",
        "parcel",
    ]
    .into();
    for p in body.as_array().unwrap() {
        assert_eq!(
            p.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            keys
        );
        let bbl = p["bbl"].as_i64().unwrap();
        assert_eq!(p["parcel"]["BBL"].as_i64(), Some(bbl));
        // Every field the parcel API sent (the outline too), as it sent it.
        assert_eq!(p["parcel"], serde_json::to_value(fake.get(bbl)).unwrap());
    }
}

#[tokio::test]
async fn parcel_api_down_is_a_502() {
    let (fake, app) = setup().await;
    fake.down.store(true, Ordering::SeqCst);
    let (status, body) = get(&app, "").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, json!({ "error": "Can't reach the parcel API." }));
}

#[tokio::test]
async fn state_filters_to_one_state() {
    let (_, app) = setup().await;
    for s in ["vacant", "owned", "destroyed"] {
        let (status, body) = get(&app, &format!("?amount=12&state={s}")).await;
        assert_eq!(status, StatusCode::OK, "{s}");
        let items = body.as_array().unwrap();
        assert_eq!(items.len(), 12, "{s}");
        assert!(items.iter().all(|p| p["state"] == s), "{s}: {items:?}");
    }
    // The dev market loop's new listings: unowned, intact, listed now.
    let (_, body) = get(&app, "?amount=3&state=vacant").await;
    for p in body.as_array().unwrap() {
        assert!(p["owner_player_id"].is_null() && p["health"] == "intact" && p["burns"] == 0);
        assert!(chrono::DateTime::parse_from_rfc3339(p["listed_at"].as_str().unwrap()).is_ok());
    }
}

#[tokio::test]
async fn an_unknown_state_is_a_400() {
    let (_, app) = setup().await;
    for query in [
        "?state=sold",
        "?state=",
        "?state=VACANT",
        "?amount=3&state=burnt",
    ] {
        let (status, body) = get(&app, query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(
            body,
            json!({ "error": "state must be vacant, owned or destroyed." }),
            "{query}"
        );
    }
}
