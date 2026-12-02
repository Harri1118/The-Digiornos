//! Parcels: saved to the parcel store (local SQLite) when they enter a game (join, market refresh),
//! carried by the events that announce them, and served by POST /games/{id}/parcels (+ MCP
//! get_parcels) from the store, with a fetch from the parcel API only as a fallback. The store is
//! indexed per game: one game's start or end never evicts another's parcels.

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
use crate::parcel_api::fake::{FIRST_BBL, FakeParcels};
use crate::parcel_api::{Parcel, ParcelApi};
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
    let parcels = Arc::new(StoringParcelApi::new(store, fake.clone(), pool.clone()));
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: parcels.clone(),
        guard: crate::limits::Guard::off(),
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

/// A lobby of 2 started through the store; returns the game and all its BBLs.
async fn started(s: &Setup) -> (Uuid, BTreeSet<i64>) {
    let (game_id, players) = lobby(&s.pool, s.parcels.as_ref(), 2).await;
    game::start_game(&s.pool, s.parcels.as_ref(), &players[0], game_id)
        .await
        .unwrap();
    (game_id, game_bbls(&s.pool, game_id).await)
}

/// Games side by side: B's start doesn't evict A's parcels, and A is still served from SQLite.
#[tokio::test]
async fn games_started_back_to_back_keep_their_own_parcels() {
    let s = setup().await;
    let (a, a_bbls) = started(&s).await;
    assert!(a_bbls.len() > 2, "starting properties + the first listings");
    assert_eq!(all_stored(&s.db).await, a_bbls);

    let (b, b_bbls) = started(&s).await;
    let both: BTreeSet<i64> = a_bbls.union(&b_bbls).copied().collect();
    assert_eq!(
        all_stored(&s.db).await,
        both,
        "A's parcels survive B's start"
    );
    // A market refresh in each game: still nobody evicted.
    for game_id in [a, b] {
        game::market::refresh_game(&s.pool, s.parcels.as_ref(), game_id)
            .await
            .unwrap();
    }

    let calls = s.fake.lookup_calls.load(Ordering::SeqCst);
    for game_id in [a, b] {
        let bbls: Vec<i64> = game_bbls(&s.pool, game_id).await.into_iter().collect();
        let found = s.parcels.lookup(game_id, &bbls).await.unwrap();
        assert_eq!(found.len(), bbls.len(), "every parcel of the game");
    }
    assert_eq!(
        s.fake.lookup_calls.load(Ordering::SeqCst),
        calls,
        "no parcel API fallback for either game"
    );
}

/// A BBL in two games stays until the last of them is torn down.
#[tokio::test]
async fn a_shared_parcel_stays_until_its_last_game_ends() {
    let s = setup().await;
    let (a, a_bbls) = started(&s).await;
    let (b, b_bbls) = started(&s).await;
    // The fake deals starting properties in order: both games' first start is FIRST_BBL.
    let shared: BTreeSet<i64> = a_bbls.intersection(&b_bbls).copied().collect();
    assert!(shared.contains(&FIRST_BBL), "{shared:?}");

    // No keep list: what's tested is the index alone (the Postgres safety net is tested below).
    s.parcels.game_torn_down(a, &[]).await.unwrap();
    assert_eq!(
        all_stored(&s.db).await,
        b_bbls,
        "A's own parcels go, B's stay"
    );
    let shared_vec: Vec<i64> = shared.iter().copied().collect();
    let calls = s.fake.lookup_calls.load(Ordering::SeqCst);
    assert_eq!(
        s.parcels.lookup(b, &shared_vec).await.unwrap().len(),
        shared.len()
    );
    assert_eq!(s.fake.lookup_calls.load(Ordering::SeqCst), calls);

    s.parcels.game_torn_down(b, &[]).await.unwrap();
    assert_eq!(
        all_stored(&s.db).await,
        BTreeSet::new(),
        "B's, shared ones too"
    );
}

/// A lookup for one game doesn't serve another game's parcels (and says so in the log).
#[tokio::test]
async fn a_lookup_serves_only_its_games_parcels() {
    let s = setup().await;
    let (a, a_bbls) = started(&s).await;
    let (_b, b_bbls) = started(&s).await;
    let only_b: Vec<i64> = b_bbls.difference(&a_bbls).copied().collect();
    assert!(!only_b.is_empty());
    assert_eq!(stored(&s.db, &b_bbls).await, b_bbls, "stored, for B");

    let logs = crate::tests::logging::Captured::default();
    let guard = logs.start();
    let calls = s.fake.lookup_calls.load(Ordering::SeqCst);
    let found = s.parcels.lookup(a, &only_b).await.unwrap();
    drop(guard);
    assert_eq!(found, vec![], "B's parcels aren't A's");
    assert_eq!(s.fake.lookup_calls.load(Ordering::SeqCst), calls);
    let text = logs.text();
    assert!(
        text.contains("parcels asked for a game they aren't in") && text.contains(&a.to_string()),
        "{text}"
    );
    // A's own still are.
    let first_of_a: Vec<i64> = a_bbls.iter().take(1).copied().collect();
    assert_eq!(s.parcels.lookup(a, &first_of_a).await.unwrap().len(), 1);
}

/// /dev/properties deals parcels for no game: the store doesn't keep them.
#[tokio::test]
async fn dev_properties_are_not_stored() {
    let s = setup().await;
    let dealt = crate::game::dev::dev_properties(s.parcels.as_ref(), 20, None)
        .await
        .unwrap();
    assert_eq!(dealt.len(), 20);
    assert_eq!(all_stored(&s.db).await, BTreeSet::new());
}

/// A store file from before the per-game index (parcels, no `game_parcel`): at startup, the games
/// in Postgres are indexed from `game_property`, their lookups are served from the file, and the
/// parcels no game has are dropped.
#[tokio::test]
async fn startup_indexes_an_old_store_from_postgres() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    // Games joined straight through the parcel API: the store doesn't know them.
    let (game_a, _) = lobby(&pool, fake.as_ref(), 2).await;
    let (game_b, _) = lobby(&pool, fake.as_ref(), 3).await;
    let a_bbls: Vec<i64> = game_bbls(&pool, game_a).await.into_iter().collect();
    let b_bbls: Vec<i64> = game_bbls(&pool, game_b).await.into_iter().collect();

    // The old file: the parcel table only, with both games' parcels and a stray (in no game).
    let db = temp_db();
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    {
        let old = sqlx::SqlitePool::connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE parcel (bbl INTEGER PRIMARY KEY, latitude REAL, longitude REAL, json TEXT NOT NULL)",
        )
        .execute(&old)
        .await
        .unwrap();
        let mut old_bbls = a_bbls.clone();
        old_bbls.extend(&b_bbls);
        let stray = Parcel {
            BBL: 42,
            ..fake.get(FIRST_BBL).clone()
        };
        let mut parcels = fake.lookup(game_a, &old_bbls).await.unwrap();
        parcels.push(stray);
        for p in parcels {
            sqlx::query("INSERT OR IGNORE INTO parcel (bbl, json) VALUES (?, ?)")
                .bind(p.BBL)
                .bind(serde_json::to_string(&p).unwrap())
                .execute(&old)
                .await
                .unwrap();
        }
        old.close().await;
    }

    let fake = Arc::new(FakeParcels::new());
    let store = ParcelStore::open(&db).await.unwrap();
    let parcels = StoringParcelApi::new(store, fake.clone(), pool.clone());
    let synced = parcels.sync_games().await.unwrap();
    // Tests share the database: other games are indexed too, so only lower bounds hold.
    assert!(
        synced.added as usize >= a_bbls.len() + b_bbls.len(),
        "{synced:?}"
    );
    assert!(synced.games >= 2, "{synced:?}");
    assert!(synced.purged >= 1, "the stray: {synced:?}");
    assert!(!all_stored(&db).await.contains(&42), "the stray is gone");

    for (game_id, bbls) in [(game_a, &a_bbls), (game_b, &b_bbls)] {
        assert_eq!(
            parcels.lookup(game_id, bbls).await.unwrap().len(),
            bbls.len()
        );
    }
    assert_eq!(
        fake.lookup_calls.load(Ordering::SeqCst),
        0,
        "served from the file"
    );

    // Again (the next restart): nothing new for these games.
    let again = parcels.sync_games().await.unwrap();
    assert_eq!(again.purged, 0, "{again:?}");
}

/// A store lost with its volume: the index comes back from Postgres at startup, and each game's
/// parcels are fetched once, by the first lookup that needs them.
#[tokio::test]
async fn startup_indexes_an_empty_store_and_lookups_fill_it() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let (game_id, _) = lobby(&pool, fake.as_ref(), 3).await;
    let bbls: Vec<i64> = game_bbls(&pool, game_id).await.into_iter().collect();

    let db = temp_db();
    let parcels = StoringParcelApi::new(ParcelStore::open(&db).await.unwrap(), fake.clone(), pool);
    parcels.sync_games().await.unwrap();
    let before = fake.lookup_calls.load(Ordering::SeqCst);
    assert_eq!(
        parcels.lookup(game_id, &bbls).await.unwrap().len(),
        bbls.len()
    );
    assert_eq!(
        parcels.lookup(game_id, &bbls).await.unwrap().len(),
        bbls.len()
    );
    assert_eq!(
        fake.lookup_calls.load(Ordering::SeqCst),
        before + 1,
        "fetched once"
    );
    assert_eq!(
        stored(&db, &bbls.iter().copied().collect()).await.len(),
        bbls.len()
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
    let game_id = Uuid::new_v4();
    let parcels = fake
        .lookup(game_id, &[FIRST_BBL, FIRST_BBL + 7])
        .await
        .unwrap();
    {
        let store = ParcelStore::open(&path).await.unwrap();
        store.put_many(game_id, &parcels).await.unwrap();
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
    let parcels_api = StoringParcelApi::new(store, fake.clone(), test_pool().await);
    let found = parcels_api
        .lookup(game_id, &[FIRST_BBL, FIRST_BBL + 7])
        .await
        .unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(fake.lookup_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn concurrent_misses_ask_the_parcel_api_once() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    // Joined straight through the parcel API: the store has none of the game's parcels.
    let (game_id, players) = lobby(&pool, fake.as_ref(), 3).await;
    game::start_game(&pool, fake.as_ref(), &players[0], game_id)
        .await
        .unwrap();
    let bbls: Vec<i64> = game_bbls(&pool, game_id).await.into_iter().collect();
    let store = ParcelStore::open(&temp_db()).await.unwrap();
    let parcels = StoringParcelApi::new(store, fake.clone(), pool);
    let before = fake.lookup_calls.load(Ordering::SeqCst);
    // Three clients loading the same game at once.
    let (a, b, c) = tokio::join!(
        parcels.lookup(game_id, &bbls),
        parcels.lookup(game_id, &bbls),
        parcels.lookup(game_id, &bbls),
    );
    let n = bbls.len();
    assert_eq!(
        (a.unwrap().len(), b.unwrap().len(), c.unwrap().len()),
        (n, n, n)
    );
    assert_eq!(fake.lookup_calls.load(Ordering::SeqCst), before + 1);
}

/// When an ended game is torn down, the parcel store drops its parcels, keeping those of the games
/// still in the database (a lobby being joined meanwhile keeps its starting properties).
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
