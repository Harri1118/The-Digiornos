//! Parcels: saved to the parcel store (local SQLite) when they enter a game (join, market refresh),
//! carried by the events that announce them, and served by POST /games/{id}/parcels (+ MCP
//! get_parcels) from the store, with a fetch from the parcel API only as a fallback.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::{Router, http::Method, http::StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::entities::account::Account;
use crate::game::{self, NewGame};
use crate::parcel_api::ParcelApi;
use crate::parcel_api::fake::{FIRST_BBL, FakeParcels};
use crate::parcel_store::ParcelStore;
use crate::parcel_store::storing::StoringParcelApi;
use crate::tests::mcp::{Client, mcp_on};
use crate::tests::{call, human, test_pool};

/// A fresh SQLite path in a directory that doesn't exist yet.
fn temp_db() -> PathBuf {
    std::env::temp_dir()
        .join(format!("digiornos-parcels-{}", Uuid::new_v4().simple()))
        .join("parcels.sqlite")
}

/// What main.rs builds: the parcel API (a fake here) behind a fresh parcel store.
struct Setup {
    pool: PgPool,
    fake: Arc<FakeParcels>,
    parcels: Arc<StoringParcelApi>,
    db: PathBuf,
    app: Router,
}

async fn setup() -> Setup {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let db = temp_db();
    let store = ParcelStore::open(&db).await.unwrap();
    let parcels = Arc::new(StoringParcelApi::new(store, fake.clone()));
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: parcels.clone(),
    });
    Setup {
        pool,
        fake,
        parcels,
        db,
        app,
    }
}

/// A lobby with `n` humans joined through `parcels` (the first hosts).
async fn lobby(pool: &PgPool, parcels: &dyn ParcelApi, n: usize) -> (Uuid, Vec<Account>) {
    let mut accounts = Vec::new();
    for _ in 0..n {
        accounts.push(human(pool).await);
    }
    let game = game::create_game(pool, &accounts[0], NewGame::default())
        .await
        .unwrap();
    for account in &accounts {
        game::join_game(pool, parcels, account, game.id)
            .await
            .unwrap();
    }
    (game.id, accounts)
}

async fn token(pool: &PgPool, account: &Account) -> String {
    crate::auth::login(pool, &account.username, "pw")
        .await
        .unwrap()
        .0
}

async fn game_bbls(pool: &PgPool, game_id: Uuid) -> BTreeSet<i64> {
    sqlx::query_scalar("SELECT bbl FROM game_property WHERE game_id = $1")
        .bind(game_id)
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

/// The payloads of this game's events of one type, oldest first.
async fn events(pool: &PgPool, game_id: Uuid, kind: &str) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT payload FROM game_event WHERE game_id = $1 AND type = $2 ORDER BY id",
    )
    .bind(game_id)
    .bind(kind)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// What's in the store's file, read through a second handle (as after a restart).
async fn stored(db: &Path, bbls: &BTreeSet<i64>) -> BTreeSet<i64> {
    let bbls: Vec<i64> = bbls.iter().copied().collect();
    let store = ParcelStore::open(db).await.unwrap();
    store
        .get_many(&bbls)
        .await
        .unwrap()
        .iter()
        .map(|p| p.BBL)
        .collect()
}

fn bbls_of(parcels: &Value) -> BTreeSet<i64> {
    parcels
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["BBL"].as_i64().unwrap())
        .collect()
}

/// A fake BBL that isn't in this game.
fn outside(in_game: &BTreeSet<i64>) -> i64 {
    (FIRST_BBL..).find(|b| !in_game.contains(b)).unwrap()
}

#[tokio::test]
async fn a_join_saves_the_starting_parcel_and_its_event_carries_it() {
    let s = setup().await;
    let (game_id, _) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    let in_game = game_bbls(&s.pool, game_id).await;
    assert_eq!(in_game.len(), 2, "one starting property each");
    assert_eq!(stored(&s.db, &in_game).await, in_game);

    let joins = events(&s.pool, game_id, "player").await;
    assert_eq!(joins.len(), 2);
    for join in &joins {
        let bbl = join["bbl"].as_i64().unwrap();
        let parcel = &join["parcels"][0];
        assert_eq!(join["parcels"].as_array().unwrap().len(), 1, "{join}");
        assert_eq!(parcel["BBL"], bbl);
        assert_eq!(parcel["Address"], s.fake.get(bbl).Address);
        assert!(parcel["Latitude"].is_f64() && parcel["Longitude"].is_f64());
        assert!(
            parcel["AssessTot"].is_number(),
            "untyped fields too: {parcel}"
        );
        assert_eq!(
            *parcel,
            serde_json::to_value(s.fake.get(bbl)).unwrap(),
            "the whole parcel"
        );
    }
}

#[tokio::test]
async fn a_market_refresh_saves_its_parcels_and_its_event_carries_them() {
    let s = setup().await;
    let (game_id, players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    // Starting the game runs the first refresh.
    game::start_game(&s.pool, s.parcels.as_ref(), &players[0], game_id)
        .await
        .unwrap();
    let refresh = game::market::refresh_game(&s.pool, s.parcels.as_ref(), game_id)
        .await
        .unwrap()
        .unwrap();
    let added: BTreeSet<i64> = refresh.added.iter().copied().collect();
    assert!(!added.is_empty());
    assert_eq!(stored(&s.db, &added).await, added);

    let markets = events(&s.pool, game_id, "property").await;
    assert_eq!(markets.len(), 2, "the start's refresh and this one");
    let last = markets.last().unwrap();
    assert_eq!(bbls_of(&last["parcels"]), added);
    let added_json: BTreeSet<i64> = last["market"]["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_i64().unwrap())
        .collect();
    assert_eq!(added_json, added);
    for parcel in last["parcels"].as_array().unwrap() {
        assert!(parcel["Address"].as_str().unwrap().ends_with("Fake Street"));
        assert!(parcel["Latitude"].is_f64());
        assert!(parcel["points"].is_array(), "small outlines ride along");
    }
    // Every BBL in the game is in the store: the parcel API is never asked again for them.
    let in_game = game_bbls(&s.pool, game_id).await;
    assert_eq!(stored(&s.db, &in_game).await, in_game);
}

/// Every BBL in the store's file.
async fn all_stored(db: &Path) -> BTreeSet<i64> {
    let file =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(db))
            .await
            .unwrap();
    sqlx::query_scalar("SELECT bbl FROM parcel")
        .fetch_all(&file)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

/// One game at a time: starting a game leaves only its parcels in the store.
#[tokio::test]
async fn a_start_leaves_only_the_new_games_parcels() {
    let s = setup().await;
    let (a, a_players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    game::start_game(&s.pool, s.parcels.as_ref(), &a_players[0], a)
        .await
        .unwrap();
    let a_bbls = game_bbls(&s.pool, a).await;
    assert!(a_bbls.len() > 2, "starting properties + the first listings");
    assert_eq!(all_stored(&s.db).await, a_bbls);
    // A parcel looked up by some other path (e.g. a status card), not in any game.
    s.parcels.lookup(&[outside(&a_bbls)]).await.unwrap();

    let (b, b_players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    game::start_game(&s.pool, s.parcels.as_ref(), &b_players[0], b)
        .await
        .unwrap();
    let b_bbls = game_bbls(&s.pool, b).await;
    assert_eq!(
        all_stored(&s.db).await,
        b_bbls,
        "A's and the stray parcel are gone"
    );
}

#[tokio::test]
async fn a_player_gets_their_games_parcels_from_the_store() {
    let s = setup().await;
    let (game_id, players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    let in_game = game_bbls(&s.pool, game_id).await;
    let t = token(&s.pool, &players[1]).await;

    let mut asked: Vec<i64> = in_game.iter().copied().collect();
    asked.push(outside(&in_game)); // a real parcel, but not dealt in this game
    asked.push(42); // not a parcel at all
    let uri = format!("/games/{game_id}/parcels");
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(asked))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(bbls_of(&body), in_game);
    // The whole parcel, as the parcel API sent it (same names, the outline too).
    let first = &body[0];
    for field in [
        "Address",
        "Borough",
        "ZipCode",
        "Latitude",
        "Longitude",
        "curtaxclass",
        "AssessTot",
        "points",
    ] {
        assert!(!first[field].is_null(), "{field} missing: {first}");
    }
    assert_eq!(
        s.fake.lookup_calls.load(Ordering::SeqCst),
        0,
        "served from SQLite"
    );

    // Nothing of this game asked for: an empty list.
    let none = json!([outside(&in_game)]);
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(none)).await;
    assert_eq!((status, body), (StatusCode::OK, json!([])));

    // At most 1000 per call.
    let many: Vec<i64> = (0..1001).collect();
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(many))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(s.fake.lookup_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn parcels_need_a_session_and_a_seat_in_the_game() {
    let s = setup().await;
    let (game_id, _) = lobby(&s.pool, s.parcels.as_ref(), 1).await;
    let bbls: Vec<i64> = game_bbls(&s.pool, game_id).await.into_iter().collect();
    let uri = format!("/games/{game_id}/parcels");

    let (status, _) = call(&s.app, Method::POST, &uri, None, Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let stranger = human(&s.pool).await;
    let t = token(&s.pool, &stranger).await;
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"], "You're not in this game.");

    let uri = format!("/games/{}/parcels", Uuid::new_v4());
    let (status, _) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// The fallback: a store that lost its rows (a redeploy without a volume) fetches them once.
#[tokio::test]
async fn an_empty_store_fetches_once_then_serves_from_sqlite() {
    let s = setup().await;
    // Joined straight through the parcel API, so the store never saw these parcels.
    let (game_id, players) = lobby(&s.pool, s.fake.as_ref(), 3).await;
    let bbls: Vec<i64> = game_bbls(&s.pool, game_id).await.into_iter().collect();
    let t = token(&s.pool, &players[1]).await;
    let uri = format!("/games/{game_id}/parcels");

    let before = s.fake.lookup_calls.load(Ordering::SeqCst);
    let (status, first) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s.fake.lookup_calls.load(Ordering::SeqCst), before + 1);

    // Stored now: served even with the parcel API down, unchanged.
    s.fake.down.store(true, Ordering::SeqCst);
    let (status, second) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(
        s.fake.lookup_calls.load(Ordering::SeqCst),
        before + 1,
        "no parcel API call"
    );
    let by_bbl = |v: &Value| -> Vec<Value> {
        let mut all = v.as_array().unwrap().clone();
        all.sort_by_key(|p| p["BBL"].as_i64());
        all
    };
    assert_eq!(by_bbl(&first), by_bbl(&second));
}

#[tokio::test]
async fn the_parcel_api_being_down_is_a_502() {
    let s = setup().await;
    let (game_id, players) = lobby(&s.pool, s.fake.as_ref(), 1).await; // not in the store
    let bbls: Vec<i64> = game_bbls(&s.pool, game_id).await.into_iter().collect();
    let t = token(&s.pool, &players[0]).await;

    s.fake.down.store(true, Ordering::SeqCst);
    let uri = format!("/games/{game_id}/parcels");
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, json!({ "error": "Can't reach the parcel API." }));

    // Back up: served (and stored) as usual.
    s.fake.down.store(false, Ordering::SeqCst);
    let (status, body) = call(&s.app, Method::POST, &uri, Some(&t), Some(json!(bbls))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bbls_of(&body).len(), bbls.len());
}

#[tokio::test]
async fn get_parcels_over_mcp() {
    let s = setup().await;
    let _mcp = mcp_on(&s.pool).await;
    let (game_id, players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    let in_game = game_bbls(&s.pool, game_id).await;
    let mut asked: Vec<i64> = in_game.iter().copied().collect();
    asked.push(outside(&in_game));

    let t = token(&s.pool, &players[0]).await;
    let (mut client, _) = Client::connect(&s.app, Some(&t)).await;
    let parcels = client
        .call("get_parcels", json!({ "game_id": game_id, "bbls": asked }))
        .await
        .unwrap();
    assert_eq!(bbls_of(&parcels), in_game);
    assert!(
        parcels[0]["Address"]
            .as_str()
            .unwrap()
            .ends_with("Fake Street")
    );
    assert!(parcels[0]["Latitude"].is_f64());

    let stranger = human(&s.pool).await;
    let t = token(&s.pool, &stranger).await;
    let (mut client, _) = Client::connect(&s.app, Some(&t)).await;
    let err = client
        .call("get_parcels", json!({ "game_id": game_id, "bbls": asked }))
        .await
        .unwrap_err();
    assert_eq!(err, "You're not in this game.");
}

// ---- the store itself (no Postgres) ----

#[tokio::test]
async fn opening_creates_a_missing_file_and_directory() {
    let path = temp_db();
    assert!(!path.parent().unwrap().exists());
    let store = ParcelStore::open(&path).await.unwrap();
    assert!(path.exists());
    assert_eq!(store.count().await.unwrap(), 0);
}

#[tokio::test]
async fn stored_parcels_survive_a_restart() {
    let path = temp_db();
    let fake = FakeParcels::new();
    let parcels = fake.lookup(&[FIRST_BBL, FIRST_BBL + 7]).await.unwrap();
    {
        let store = ParcelStore::open(&path).await.unwrap();
        store.put_many(&parcels).await.unwrap();
    } // dropped: the "backend" stops

    let store = ParcelStore::open(&path).await.unwrap();
    let mut read = store
        .get_many(&[FIRST_BBL + 7, FIRST_BBL, FIRST_BBL + 8])
        .await
        .unwrap();
    read.sort_by_key(|p| p.BBL);
    assert_eq!(read, parcels, "every field, read back from the file");
    let columns =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
    let (lat, lon): (Option<f64>, Option<f64>) =
        sqlx::query_as("SELECT latitude, longitude FROM parcel WHERE bbl = ?")
            .bind(FIRST_BBL + 7)
            .fetch_one(&columns)
            .await
            .unwrap();
    assert_eq!((lat, lon), (parcels[1].Latitude, parcels[1].Longitude));

    // Through the backend after the "restart": no parcel API call for what's stored.
    let fake = Arc::new(FakeParcels::new());
    let parcels_api = StoringParcelApi::new(store, fake.clone());
    let found = parcels_api
        .lookup(&[FIRST_BBL, FIRST_BBL + 7])
        .await
        .unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(fake.lookup_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn concurrent_misses_ask_the_parcel_api_once() {
    let fake = Arc::new(FakeParcels::new());
    let store = ParcelStore::open(&temp_db()).await.unwrap();
    let parcels = StoringParcelApi::new(store, fake.clone());
    let bbls: Vec<i64> = (FIRST_BBL..FIRST_BBL + 50).collect();
    // Three clients loading the same game at once.
    let (a, b, c) = tokio::join!(
        parcels.lookup(&bbls),
        parcels.lookup(&bbls),
        parcels.lookup(&bbls),
    );
    assert_eq!(
        (a.unwrap().len(), b.unwrap().len(), c.unwrap().len()),
        (50, 50, 50)
    );
    assert_eq!(fake.lookup_calls.load(Ordering::SeqCst), 1);
}

/// When an ended game is torn down, the parcel store drops its parcels, keeping only those of the
/// games still in the database (a lobby being joined meanwhile keeps its starting properties), so
/// the next game starts from scratch.
#[tokio::test]
async fn tearing_down_a_game_purges_its_parcels_from_the_store() {
    let s = setup().await;
    let (ended, accounts) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    game::start_game(&s.pool, s.parcels.as_ref(), &accounts[0], ended)
        .await
        .unwrap();
    let ended_bbls = game_bbls(&s.pool, ended).await;
    assert_eq!(stored(&s.db, &ended_bbls).await, ended_bbls);
    // Another game's lobby fills meanwhile.
    let (waiting, _) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    let waiting_bbls = game_bbls(&s.pool, waiting).await;
    assert_eq!(stored(&s.db, &waiting_bbls).await, waiting_bbls);

    for account in &accounts {
        crate::game::game_over::flip(&s.pool, account, ended, chrono::Utc::now())
            .await
            .ok();
    }
    let ended_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT ended_at FROM game WHERE id = $1")
            .bind(ended)
            .fetch_one(&s.pool)
            .await
            .unwrap();
    let grace = chrono::Duration::seconds(120);
    assert!(
        crate::game::game_over::teardown_if_due(&s.pool, ended, ended_at + grace, grace)
            .await
            .unwrap()
    );
    let dropped = crate::game::game_over::purge_parcels(&s.pool, s.parcels.as_ref(), ended)
        .await
        .unwrap();

    // Tests share the database, and other tests' games may use the same (fake) BBLs: what must
    // hold is that nothing stays stored that no remaining game uses.
    let in_use: BTreeSet<i64> = sqlx::query_scalar("SELECT DISTINCT bbl FROM game_property")
        .fetch_all(&s.pool)
        .await
        .unwrap()
        .into_iter()
        .collect();
    let all: BTreeSet<i64> = ended_bbls.union(&waiting_bbls).copied().collect();
    let left = stored(&s.db, &all).await;
    assert!(
        left.is_subset(&in_use),
        "stored but unused: {:?}",
        left.difference(&in_use)
    );
    assert_eq!(
        stored(&s.db, &waiting_bbls).await,
        waiting_bbls,
        "the lobby keeps its own"
    );
    assert_eq!(dropped as usize, all.len() - left.len());
}
