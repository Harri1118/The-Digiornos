//! The profile seed (every character and its details) and records.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::json;

use crate::api::{self, AppState};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{call, human, test_pool, token};

#[tokio::test]
async fn profile_seed_has_the_33_characters() {
    let pool = test_pool().await;
    let rows: Vec<(String, String, String, String, String)> =
        sqlx::query_as("SELECT id, avatar, persona, voice, playstyle FROM profile WHERE id NOT LIKE 'test-%' ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        ids,
        [
            "adriana-la-cerva",
            "aj-soprano",
            "annalisa-zucca",
            "artie-bucco",
            "big-pussy-bonpensiero",
            "bobby-baccalieri",
            "carmela-soprano",
            "carmine-lupertazzi-jr",
            "carmine-lupertazzi-sr",
            "charmaine-bucco",
            "christopher-moltisanti",
            "feech-la-manna",
            "furio-giunta",
            "hesh-rabkin",
            "jackie-aprile-jr",
            "jackie-aprile-sr",
            "jennifer-melfi",
            "johnny-sack",
            "junior-soprano",
            "livia-soprano",
            "massive-genius",
            "meadow-soprano",
            "noah-tannenbaum",
            "patsy-parisi",
            "paulie-walnuts",
            "phil-leotardo",
            "ralph-cifaretto",
            "richie-aprile",
            "silvio-dante",
            "sungyon-kim",
            "tony-blundetto",
            "tony-soprano",
            "vito-spatafore"
        ]
    );
    for (id, avatar, persona, voice, playstyle) in &rows {
        assert_eq!(avatar, &format!("players/{id}.jpg"));
        assert!(
            !persona.trim().is_empty() && !voice.trim().is_empty() && !playstyle.trim().is_empty(),
            "{id}"
        );
    }
}

/// Every character has enough to stay in voice: sample lines, up to 10 reference quotes, and
/// relationships (more for the main cast). Nobody has a relationship with themselves.
#[tokio::test]
async fn every_profile_has_character_details() {
    const MINOR: [&str; 4] = [
        "sungyon-kim",
        "massive-genius",
        "noah-tannenbaum",
        "annalisa-zucca",
    ];
    let pool = test_pool().await;
    let rows: Vec<(String, Vec<String>, Vec<String>, i64)> = sqlx::query_as(
        "SELECT p.id, p.sample_lines, p.reference_quotes,
                (SELECT count(*) FROM profile_relationship r WHERE r.profile_id = p.id)
         FROM profile p WHERE p.id NOT LIKE 'test-%' ORDER BY p.id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 33);
    for (id, sample_lines, reference_quotes, relationships) in &rows {
        assert!(
            sample_lines.len() >= 5,
            "{id}: {} sample lines",
            sample_lines.len()
        );
        assert!(
            reference_quotes.len() <= 10,
            "{id}: {} reference quotes",
            reference_quotes.len()
        );
        let min = if MINOR.contains(&id.as_str()) { 1 } else { 3 };
        assert!(*relationships >= min, "{id}: {relationships} relationships");
    }
    let self_links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM profile_relationship WHERE profile_id = other_profile_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(self_links, 0);
}

#[tokio::test]
async fn records_add_up() {
    let pool = test_pool().await;
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    });
    let me = human(&pool).await;
    let places = [1, 3, 4, 2, 1, 5, 2, 6, 3, 1, 4, 2];
    let now = Utc::now();
    for (i, place) in places.iter().enumerate() {
        sqlx::query(
            "INSERT INTO placement (account_id, place, players, net_worth, ended_by, game_hours, finished_at) \
             VALUES ($1, $2, 6, $3, 'time_limit', 5, $4)",
        )
        .bind(me.id)
        .bind(place)
        .bind((i as i64 + 1) * 1_000)
        .bind(now - Duration::minutes(12 - i as i64))
        .execute(&pool)
        .await
        .unwrap();
    }

    let (status, record) = call(
        &app,
        Method::GET,
        "/me/record",
        Some(&token(&pool, &me).await),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(record["games_played"], 12);
    assert_eq!(record["wins"], 3);
    assert_eq!(record["podiums"], 8);
    assert!((record["average_place"].as_f64().unwrap() - 34.0 / 12.0).abs() < 1e-9);
    assert_eq!(record["best_net_worth"], 12_000);
    let recent = record["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 10);
    assert_eq!(
        (recent[0]["place"].as_i64(), recent[0]["net_worth"].as_i64()),
        (Some(2), Some(12_000)),
        "newest first"
    );

    let fresh = human(&pool).await;
    let (_, empty) = call(
        &app,
        Method::GET,
        "/me/record",
        Some(&token(&pool, &fresh).await),
        None,
    )
    .await;
    assert_eq!(
        empty,
        json!({ "games_played": 0, "wins": 0, "podiums": 0, "average_place": null, "best_net_worth": null, "recent": [] })
    );
    let (status, _) = call(&app, Method::GET, "/me/record", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, profiles) = call(&app, Method::GET, "/profiles", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = profiles
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .filter(|id| !id.starts_with("test-")) // tests/admin.rs creates test-* characters
        .collect();
    assert_eq!(ids.len(), 33);
    for id in [
        "vito-spatafore",
        "ralph-cifaretto",
        "johnny-sack",
        "richie-aprile",
        "carmine-lupertazzi-sr",
        "sungyon-kim",
        "massive-genius",
        "noah-tannenbaum",
        "furio-giunta",
        "annalisa-zucca",
        "adriana-la-cerva",
        "artie-bucco",
        "livia-soprano",
        "carmela-soprano",
        "jackie-aprile-sr",
        "jackie-aprile-jr",
        "aj-soprano",
        "charmaine-bucco",
        "hesh-rabkin",
        "carmine-lupertazzi-jr",
        "meadow-soprano",
        "jennifer-melfi",
        "big-pussy-bonpensiero",
        "tony-blundetto",
        "patsy-parisi",
    ] {
        assert!(ids.contains(&id), "{id}");
    }
    // Tony Soprano is listed (and sorted) under his full name; the id stays tony-soprano.
    let tony = profiles
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "tony-soprano")
        .unwrap();
    assert_eq!(tony["display_name"], "Anthony Soprano");
    let (status, vito) = call(&app, Method::GET, "/profiles/vito-spatafore", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(vito["profile"]["display_name"], "Vito Spatafore");
    assert_eq!(vito["profile"]["avatar"], "players/vito-spatafore.jpg");
    assert!(vito["record"]["games_played"].is_number());
    let (status, _) = call(&app, Method::GET, "/profiles/nobody", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
