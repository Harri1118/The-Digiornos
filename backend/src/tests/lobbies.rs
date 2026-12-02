//! The public lobby list and invite cards (game/lobbies.rs): no login, only open lobbies in the
//! list, only public fields, their own per-IP limit; and joining from an invite link as a guest.

use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::bots::{self, Difficulty};
use crate::game::{self, NewGame};
use crate::limits;
use crate::parcel_api::fake::FakeParcels;
use crate::tests::abuse::{SCALE, assert_429, guarded, send, unique_ip, until_refused};
use crate::tests::{call, human, lobby, test_app, test_pool};

async fn public_list(app: &axum::Router) -> Vec<Value> {
    let (status, body) = call(app, Method::GET, "/games/public", None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array().unwrap().clone()
}

fn entry(list: &[Value], id: Uuid) -> Option<&Value> {
    list.iter().find(|g| g["id"] == id.to_string())
}

/// A lobby with 2 humans and 2 easy bots, and a started game.
async fn games(pool: &PgPool, fake: &FakeParcels) -> (Uuid, String, Uuid) {
    let (open, accounts) = lobby(pool, fake, 2).await;
    bots::add(pool, fake, &accounts[0], open, 2, Difficulty::Easy)
        .await
        .unwrap();
    let (started, starters) = lobby(pool, fake, 2).await;
    game::start_game(pool, fake, &starters[0], started)
        .await
        .unwrap();
    (open, accounts[0].username.clone(), started)
}

#[tokio::test]
async fn the_public_list_has_open_lobbies_newest_first_with_public_fields_only() {
    let pool = test_pool().await;
    let app = test_app().await;
    let fake = FakeParcels::new();
    let (open, host, started) = games(&pool, &fake).await;
    // a newer lobby, nobody in it yet (its host hasn't joined)
    let newer = game::create_game(&pool, &human(&pool).await, NewGame::default())
        .await
        .unwrap()
        .id;

    let list = public_list(&app).await;
    assert!(list.len() as i64 <= limits::PUBLIC_LOBBIES_SHOWN);
    assert!(list.iter().all(|g| g["status"] == "lobby"), "only lobbies");
    assert!(
        entry(&list, started).is_none(),
        "a started game isn't listed"
    );
    let g = entry(&list, open).expect("the open lobby is listed");
    let keys: BTreeSet<&str> = g.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        BTreeSet::from([
            "id",
            "status",
            "host_name",
            "players",
            "bots",
            "duration_minutes",
            "starting_balance",
            "created_at",
        ]),
        "no account ids, no player names, no balances"
    );
    assert_eq!(g["host_name"], host.as_str());
    assert_eq!(
        (g["players"].as_i64(), g["bots"].as_i64()),
        (Some(2), Some(2))
    );
    assert_eq!(g["duration_minutes"], 10);
    let n = entry(&list, newer).expect("the newer lobby is listed");
    assert_eq!(
        (n["players"].as_i64(), n["bots"].as_i64()),
        (Some(0), Some(0))
    );
    let created: Vec<&str> = list
        .iter()
        .map(|g| g["created_at"].as_str().unwrap())
        .collect();
    let at = |id: Uuid| list.iter().position(|g| g["id"] == id.to_string()).unwrap();
    assert!(at(newer) < at(open), "newest first");
    let parsed: Vec<chrono::DateTime<chrono::Utc>> =
        created.iter().map(|c| c.parse().unwrap()).collect();
    assert!(
        parsed.windows(2).all(|w| w[0] >= w[1]),
        "sorted newest first"
    );
}

#[tokio::test]
async fn an_invite_card_says_whether_the_game_has_started() {
    let pool = test_pool().await;
    let app = test_app().await;
    let fake = FakeParcels::new();
    let (open, host, started) = games(&pool, &fake).await;

    let (status, card) = call(
        &app,
        Method::GET,
        &format!("/games/{open}/public"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{card}");
    assert_eq!(
        (card["status"].as_str(), card["host_name"].as_str()),
        (Some("lobby"), Some(host.as_str()))
    );
    let (status, card) = call(
        &app,
        Method::GET,
        &format!("/games/{started}/public"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{card}");
    assert_eq!(card["status"], "in_progress");
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/games/{}/public", Uuid::new_v4()),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::GET, "/games/not-a-uuid/public", None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_public_list_has_its_own_per_ip_limit() {
    let pool = test_pool().await;
    let (app, _) = guarded(&pool, SCALE);
    let ip = unique_ip();
    let (passed, (status, headers, body)) = until_refused(limits::PUBLIC_LOBBIES, || {
        send(&app, Method::GET, "/games/public", None, Some(&ip), None)
    })
    .await;
    assert_429(
        status,
        &headers,
        &body,
        "Too many lobby list requests from your address",
    );
    // refused well before the general per-IP limit, which still lets other reads through
    assert!((passed as f64) < limits::IP.burst * SCALE, "{passed}");
    let (status, _, _) = send(&app, Method::GET, "/profiles", None, Some(&ip), None).await;
    assert_eq!(status, StatusCode::OK);
    // invite cards share the bucket
    let card = format!("/games/{}/public", Uuid::new_v4());
    let (status, _, _) = send(&app, Method::GET, &card, None, Some(&ip), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // another address has its own
    let (status, _, _) = send(
        &app,
        Method::GET,
        "/games/public",
        None,
        Some(&unique_ip()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_invite_link_joins_a_guest_into_the_lobby() {
    let pool = test_pool().await;
    let app = test_app().await;
    let fake = FakeParcels::new();
    let (open, _, started) = games(&pool, &fake).await;

    // what the webapp does on /lobby/<id> without a session: the card, a guest, the join
    let (status, guest) = call(&app, Method::POST, "/auth/guest", None, None).await;
    assert_eq!(status, StatusCode::CREATED, "{guest}");
    let token = guest["token"].as_str().unwrap();
    let join = format!("/games/{open}/join");
    let (status, joined) = call(&app, Method::POST, &join, Some(token), None).await;
    assert_eq!(status, StatusCode::CREATED, "{joined}");
    let (status, snap) = call(
        &app,
        Method::GET,
        &format!("/games/{open}"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{snap}");
    assert_eq!(snap["game"]["status"], "lobby");
    assert!(
        snap["players"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["account_id"] == guest["account"]["id"])
    );
    let list = public_list(&app).await;
    assert_eq!(
        entry(&list, open).unwrap()["players"],
        3,
        "the guest counts"
    );

    // a second link: refused by the guest's one-game cap, with the server's message
    let (other, _) = lobby(&pool, &fake, 1).await;
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/games/{other}/join"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("one game at a time"),
        "{body}"
    );

    // a started game's link: its card says so, and a join is refused
    let (status, second) = call(&app, Method::POST, "/auth/guest", None, None).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/games/{started}/join"),
        second["token"].as_str(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "This game has already started.");
}
