//! Games against the test database with the fake parcel API: joining, starting, the market
//! refresh, the property actions, the trade cooldown, and the money invariants.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::auth::{self, NewAccount};
use crate::game::market;
use crate::game::{self, Action, NewGame};
use crate::parcel_api::fake::{FakeParcels, MIN_MILES};
use crate::tests::{
    assert_ledger_matches, call, clear_cooldowns, human, listings, lobby, player_id, test_pool,
    unique_username,
};

#[tokio::test]
async fn join_gives_each_player_one_starting_property_far_from_the_others() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;

    let starts: Vec<(i64, Uuid, i64, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT bbl, owner_player_id, worth, listed_at FROM game_property WHERE game_id = $1 ORDER BY bbl",
    )
    .bind(game_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(starts.len(), 3, "one starting property each");
    let owners: std::collections::HashSet<Uuid> = starts.iter().map(|s| s.1).collect();
    assert_eq!(owners.len(), 3);
    for (bbl, _, worth, listed_at) in &starts {
        assert_eq!(
            *worth,
            fake.get(*bbl).worth(100),
            "worth = parcel price / price_scale"
        );
        assert!(
            listed_at.is_none(),
            "starting properties aren't market listings"
        );
    }
    for (i, a) in starts.iter().enumerate() {
        for b in &starts[i + 1..] {
            let miles = FakeParcels::miles(fake.get(a.0), fake.get(b.0));
            assert!(
                miles >= MIN_MILES,
                "starts {} and {} are {miles:.1} miles apart",
                a.0,
                b.0
            );
        }
    }
    // Each join kept away from (and excluded) every start before it.
    let calls = fake.starting_calls.lock().unwrap().clone();
    assert_eq!(
        calls.iter().map(|(_, away)| away.len()).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(calls[2].0.len(), 2);

    // Starting balance, as a ledger entry.
    assert_ledger_matches(&pool, game_id).await;
    let err = game::join_game(&pool, &fake, &accounts[1], game_id)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);

    // An agent plays as its profile's character.
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        NewAccount::Agent {
            profile_id: "silvio-dante",
        },
    )
    .await
    .unwrap();
    let joined = game::join_game(&pool, &fake, &agent, game_id)
        .await
        .unwrap();
    assert_eq!(joined.player.name, "Silvio Dante");
    assert_eq!(
        joined.player.avatar.as_deref(),
        Some("players/silvio-dante.jpg")
    );
    assert_eq!(joined.player.character.as_deref(), Some("silvio-dante"));

    // No joining once it runs.
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let late = human(&pool).await;
    assert_eq!(
        game::join_game(&pool, &fake, &late, game_id)
            .await
            .unwrap_err()
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn market_refresh_removes_1_to_2_unsold_and_adds_2_to_6_new() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap(); // first refresh
    let first = listings(&pool, game_id).await;
    assert!((5..=15).contains(&first.len()), "{}", first.len()); // an empty market: a restock
    market::refresh_game(&pool, &fake, game_id)
        .await
        .unwrap()
        .unwrap();

    // Someone buys a listing: sold properties are never taken off the market.
    let bought = listings(&pool, game_id).await[0];
    game::act(
        &pool,
        &fake,
        &accounts[1],
        game_id,
        bought,
        Action::Buy,
        Utc::now(),
    )
    .await
    .unwrap();

    let before: Vec<i64> = sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1")
        .bind(game_id)
        .fetch_all(&pool)
        .await
        .unwrap();
    let unsold = listings(&pool, game_id).await;
    let refresh = market::refresh_game(&pool, &fake, game_id)
        .await
        .unwrap()
        .unwrap();

    assert!(
        (1..=2).contains(&refresh.removed.len()),
        "removed {:?}",
        refresh.removed
    );
    assert!(
        refresh.removed.iter().all(|bbl| unsold.contains(bbl)),
        "only unsold listings are removed"
    );
    assert!(
        (2..=6).contains(&refresh.added.len()),
        "added {:?}",
        refresh.added
    );
    assert!(
        refresh.added.iter().all(|bbl| !before.contains(bbl)),
        "new listings weren't already in the game"
    );
    let after: Vec<i64> = sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1")
        .bind(game_id)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(refresh.removed.iter().all(|bbl| !after.contains(bbl)));
    assert!(after.contains(&bought));
    assert_eq!(
        after.len(),
        before.len() - refresh.removed.len() + refresh.added.len()
    );

    let next_in: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM next_market_refresh_at - now())::float8 FROM game WHERE id = $1",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        (15.0..=40.0).contains(&next_in),
        "next refresh in {next_in}s"
    );
    let news: String = sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 AND kind = 'market' ORDER BY id DESC LIMIT 1")
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        news,
        format!("{} new properties hit the market.", refresh.added.len())
    );
}

#[tokio::test]
async fn two_concurrent_buys_of_one_property_exactly_one_wins() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 2).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();

    for bbl in listings(&pool, game_id).await.into_iter().take(3) {
        clear_cooldowns(&pool, game_id).await;
        let (a, b) = tokio::join!(
            game::act(
                &pool,
                &fake,
                &accounts[0],
                game_id,
                bbl,
                Action::Buy,
                Utc::now()
            ),
            game::act(
                &pool,
                &fake,
                &accounts[1],
                game_id,
                bbl,
                Action::Buy,
                Utc::now()
            ),
        );
        let (winner, loser) = match (a, b) {
            (Ok(_), Err(e)) => (&accounts[0], e),
            (Err(e), Ok(_)) => (&accounts[1], e),
            (a, b) => panic!(
                "expected exactly one winner: {:?} / {:?}",
                a.is_ok(),
                b.is_ok()
            ),
        };
        assert_eq!(loser.status, StatusCode::CONFLICT);
        assert!(
            loser.message.contains("isn't on the market"),
            "{}",
            loser.message
        );
        let owner: Option<Uuid> = sqlx::query_scalar(
            "SELECT owner_player_id FROM game_property WHERE game_id = $1 AND bbl = $2",
        )
        .bind(game_id)
        .bind(bbl)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(owner, Some(player_id(&pool, game_id, winner).await));
    }
    assert_ledger_matches(&pool, game_id).await;
}

/// The whole REST flow: create, join, start, snapshot, buy (with the per-player cooldown), sell,
/// burn, invest, transfer; plus the access rules.
#[tokio::test]
async fn rest_game_flow_with_per_player_cooldown() {
    let pool = test_pool().await;
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    });

    let mut tokens = Vec::new();
    for _ in 0..3 {
        let creds = json!({ "username": unique_username(), "password": "pw" });
        call(
            &app,
            Method::POST,
            "/auth/register",
            None,
            Some(creds.clone()),
        )
        .await;
        let (_, login) = call(&app, Method::POST, "/auth/login", None, Some(creds)).await;
        tokens.push(login["token"].as_str().unwrap().to_owned());
    }
    let (a, b, outsider) = (tokens[0].as_str(), tokens[1].as_str(), tokens[2].as_str());

    let (status, game) = call(
        &app,
        Method::POST,
        "/games",
        Some(a),
        Some(json!({ "price_scale": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        (
            game["status"].as_str(),
            game["seconds_per_game_hour"].as_i64()
        ),
        (Some("lobby"), Some(120))
    );
    let id = game["id"].as_str().unwrap().to_owned();
    let (status, _) = call(
        &app,
        Method::POST,
        "/games",
        Some(a),
        Some(json!({ "price_scale": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    for token in [a, b] {
        let (status, joined) = call(
            &app,
            Method::POST,
            &format!("/games/{id}/join"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(
            joined["parcel"]["Address"]
                .as_str()
                .unwrap()
                .ends_with("Fake Street")
        );
    }
    let (_, list) = call(&app, Method::GET, "/games", Some(outsider), None).await;
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|g| g["id"] == id.as_str() && g["players"] == 2 && g["joined"] == false)
    );

    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/games/{id}/start"),
        Some(b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "only the host starts");
    let (status, started) = call(
        &app,
        Method::POST,
        &format!("/games/{id}/start"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(
        (status, started["status"].as_str()),
        (StatusCode::OK, Some("in_progress"))
    );

    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/games/{id}"),
        Some(outsider),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "members only");
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/games/{}", Uuid::new_v4()),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::GET, "/games/not-a-uuid", Some(a), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Two in-game hours ago (120 real seconds per game hour).
    sqlx::query("UPDATE game SET started_at = now() - interval '240 seconds' WHERE id = $1::uuid")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, snap) = call(&app, Method::GET, &format!("/games/{id}"), Some(a), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        (snap["game_hours"].as_f64().unwrap() - 2.0).abs() < 0.05,
        "{}",
        snap["game_hours"]
    );
    assert_eq!(snap["players"].as_array().unwrap().len(), 2);
    let market: Vec<i64> = snap["properties"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["owner_player_id"].is_null() && !p["listed_at"].is_null())
        .map(|p| p["bbl"].as_i64().unwrap())
        .collect();
    assert!(market.len() >= 5, "the start dealt a market");

    let action = |bbl: i64, what: &str| format!("/games/{id}/properties/{bbl}/{what}");
    // A buys; A's next trade waits; B is unaffected.
    let (status, bought) = call(&app, Method::POST, &action(market[0], "buy"), Some(a), None).await;
    assert_eq!(status, StatusCode::OK, "{bought}");
    assert!(bought["message"].as_str().unwrap().starts_with("Bought "));
    let (status, refused) =
        call(&app, Method::POST, &action(market[1], "buy"), Some(a), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        refused["error"].as_str().unwrap().contains("again in 1"),
        "{refused}"
    ); // ~180 seconds
    let (status, _) = call(&app, Method::POST, &action(market[1], "buy"), Some(b), None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "another player's cooldown doesn't block B"
    );
    let (status, taken) = call(&app, Method::POST, &action(market[2], "buy"), Some(b), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{taken}");

    // The insurance waiting period: A can't burn what they just bought (409, the rule's message);
    // the response says when they can. Two in-game hours later, they can.
    assert!(bought["property"]["burnable_at"].is_string(), "{bought}");
    let (status, early) = call(
        &app,
        Method::POST,
        &action(market[0], "burn"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        early["error"]
            .as_str()
            .unwrap()
            .starts_with("Insurance waiting period: you can burn "),
        "{early}"
    );
    sqlx::query(
        "UPDATE game_property SET acquired_at = acquired_at - interval '240 seconds' \
         WHERE game_id = $1::uuid AND bbl = $2",
    )
    .bind(&id)
    .bind(market[0])
    .execute(&pool)
    .await
    .unwrap();

    // Burn and invest aren't trades: no cooldown. Sell waits for it.
    let (status, burnt) = call(
        &app,
        Method::POST,
        &action(market[0], "burn"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{burnt}");
    let (status, invested) = call(
        &app,
        Method::POST,
        &action(market[0], "invest"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invested}");
    assert!(
        invested["message"]
            .as_str()
            .unwrap()
            .contains("and repaired it")
    );
    let (status, _) = call(
        &app,
        Method::POST,
        &action(market[0], "sell"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    clear_cooldowns(&pool, id.parse().unwrap()).await;
    let (status, sold) = call(
        &app,
        Method::POST,
        &action(market[0], "sell"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sold}");

    // Rule refusals are 409 with the rule's message (burn: A's cooldown doesn't apply); unknown properties 404.
    let (status, err) = call(
        &app,
        Method::POST,
        &action(market[1], "burn"),
        Some(a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(err["error"].as_str().unwrap().starts_with("You don't own"));
    let (status, _) = call(&app, Method::POST, &action(1, "buy"), Some(a), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // B transfers to A.
    let a_player = snap["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == snap["me"])
        .unwrap()["id"]
        .clone();
    let (status, moved) = call(
        &app,
        Method::POST,
        &action(market[1], "transfer"),
        Some(b),
        Some(json!({ "to_player_id": a_player })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["property"]["owner_player_id"], a_player);

    // The money adds up, and every action left news and events behind.
    let game_id: Uuid = id.parse().unwrap();
    assert_ledger_matches(&pool, game_id).await;
    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM news_item WHERE game_id = $1 ORDER BY id")
            .bind(game_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        kinds,
        ["market", "sale", "sale", "burn", "sale", "transfer"]
    );
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM game_event WHERE game_id = $1 AND type = 'property'",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(events, 7, "market + buy, buy, burn, invest, sell, transfer");
}

#[tokio::test]
async fn games_default_to_10_minutes_and_dev_games_have_no_limit() {
    let pool = test_pool().await;
    // one open lobby per host: each game gets its own
    let normal = game::create_game(&pool, &human(&pool).await, NewGame::default())
        .await
        .unwrap();
    assert_eq!(normal.duration_minutes, Some(10));
    let longer = game::create_game(
        &pool,
        &human(&pool).await,
        NewGame {
            duration_minutes: Some(30),
            ..NewGame::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(longer.duration_minutes, Some(30));
    // dev wins over any duration: no time limit
    let dev = game::create_game(
        &pool,
        &human(&pool).await,
        NewGame {
            duration_minutes: Some(30),
            dev: true,
            ..NewGame::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(dev.duration_minutes, None);
    let bad = game::create_game(
        &pool,
        &human(&pool).await,
        NewGame {
            duration_minutes: Some(0),
            ..NewGame::default()
        },
    )
    .await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn a_game_needs_at_least_2_players_to_start() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    let err = game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (
            StatusCode::CONFLICT,
            "A game needs at least 2 players to start; nobody has joined yet."
        )
    );
    game::join_game(&pool, &fake, &host, game.id).await.unwrap();
    let err = game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap_err();
    assert_eq!(
        err.message,
        "A game needs at least 2 players to start; only 1 has joined."
    );
    // Agents count.
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        NewAccount::Agent {
            profile_id: "paulie-walnuts",
        },
    )
    .await
    .unwrap();
    game::join_game(&pool, &fake, &agent, game.id)
        .await
        .unwrap();
    assert!(game::start_game(&pool, &fake, &host, game.id).await.is_ok());
}

#[tokio::test]
async fn the_same_character_never_plays_twice_in_one_game() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    let agent = || async {
        auth::register(
            &pool,
            &unique_username(),
            "pw",
            NewAccount::Agent {
                profile_id: "silvio-dante",
            },
        )
        .await
        .unwrap()
    };
    game::join_game(&pool, &fake, &agent().await, game.id)
        .await
        .unwrap();
    let err = game::join_game(&pool, &fake, &agent().await, game.id)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (
            StatusCode::CONFLICT,
            "Silvio Dante is already in this game: register as another character to join."
        )
    );
    // Humans have no character: any number of them.
    for _ in 0..2 {
        game::join_game(&pool, &fake, &human(&pool).await, game.id)
            .await
            .unwrap();
    }
    // The database refuses it too, whatever the code does.
    let dup = sqlx::query(
        "INSERT INTO game_player (game_id, account_id, character) \
         SELECT game_id, account_id, character FROM game_player WHERE game_id = $1 AND character = 'silvio-dante'",
    )
    .bind(game.id)
    .execute(&pool)
    .await;
    assert!(dup.is_err());
}
