//! Game over and teardown. Time is passed in (`now`), so nothing sleeps.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::{self, AppState};
use crate::auth::{self, NewAccount};
use crate::entities::account::Account;
use crate::game::game_over::{self, HUMANS_OUT, LAST_STANDING, TIME_LIMIT};
use crate::game::{self, Action, NewGame};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::{
    assert_ledger_matches, call, human, listings, lobby, player_id, test_pool, token,
    unique_username, wins,
};

const GRACE: Duration = Duration::seconds(120);

async fn started_at(pool: &PgPool, game_id: Uuid) -> DateTime<Utc> {
    sqlx::query_scalar("SELECT started_at FROM game WHERE id = $1")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn set_balance(pool: &PgPool, game_id: Uuid, account: &Account, balance: i64) {
    sqlx::query("UPDATE game_player SET balance = $3 WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(account.id)
        .bind(balance)
        .execute(pool)
        .await
        .unwrap();
}

/// (place, players, net_worth, ended_by, out_reason, game_hours) of an account's placements, newest first.
async fn placements(
    pool: &PgPool,
    account: &Account,
) -> Vec<(i32, i32, i64, String, Option<String>, i32)> {
    sqlx::query_as(
        "SELECT place, players, net_worth, ended_by, out_reason, game_hours FROM placement \
         WHERE account_id = $1 ORDER BY finished_at DESC",
    )
    .bind(account.id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn time_limit_ends_the_game_with_standings_placements_and_a_win() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let bbl = listings(&pool, game_id).await[0];
    game::act(
        &pool,
        &fake,
        &accounts[1],
        game_id,
        bbl,
        Action::Buy,
        Utc::now(),
    )
    .await
    .unwrap();
    let start = started_at(&pool, game_id).await;
    let end = start + Duration::minutes(10);

    assert!(
        !game_over::check_game(&pool, game_id, start + Duration::minutes(9))
            .await
            .unwrap()
    );
    // Time's up even before the loop ends it: no more actions.
    let late = listings(&pool, game_id).await[0];
    let err = game::act(&pool, &fake, &accounts[2], game_id, late, Action::Buy, end)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (StatusCode::CONFLICT, "The game is over.")
    );

    let now = end + Duration::seconds(1);
    assert!(game_over::check_game(&pool, game_id, now).await.unwrap());
    assert!(
        !game_over::check_game(&pool, game_id, now).await.unwrap(),
        "ending is idempotent"
    );

    let snap = game::snapshot(&pool, &accounts[0], game_id, now)
        .await
        .unwrap();
    assert_eq!(
        (snap.game.status.as_str(), snap.game.ended_by.as_deref()),
        ("ended", Some(TIME_LIMIT))
    );
    assert_eq!(snap.game.ends_at, Some(end));
    let standings = snap.standings.expect("standings once ended");
    assert_eq!(
        standings.iter().map(|s| s.place).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    for pair in standings.windows(2) {
        assert!(pair[0].net_worth >= pair[1].net_worth, "by net worth");
    }
    // Net worth = cash + the worth of what they own, checked against the tables directly.
    for s in &standings {
        let expected: i64 = sqlx::query_scalar(
            "SELECT gp.balance + COALESCE((SELECT sum(worth) FROM game_property WHERE owner_player_id = gp.id), 0)::bigint \
             FROM game_player gp WHERE gp.id = $1",
        )
        .bind(s.player_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(s.net_worth, expected);
    }

    // A placement per player (5 in-game hours: 600 s / 120 s), and the 1st place's win.
    for account in &accounts {
        let id = player_id(&pool, game_id, account).await;
        let s = standings.iter().find(|s| s.player_id == id).unwrap();
        assert_eq!(
            placements(&pool, account).await,
            [(s.place, 3, s.net_worth, TIME_LIMIT.into(), None, 5)]
        );
        assert_eq!(wins(&pool, account).await, i32::from(s.place == 1));
    }
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM game_player gp WHERE game_id = $1 ORDER BY (SELECT 0)",
    )
    .bind(game_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(statuses.iter().filter(|s| *s == "won").count(), 1);
    assert_eq!(statuses.iter().filter(|s| *s == "defeated").count(), 2);
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM game_event WHERE game_id = $1 AND type = 'game_over'",
    )
    .bind(game_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(payload["ended_by"], TIME_LIMIT);
    assert_eq!(payload["standings"].as_array().unwrap().len(), 3);
    let news: String =
        sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 AND kind = 'game_over'")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(news.starts_with("Time's up! "), "{news}");

    let err = game_over::flip(&pool, &accounts[1], game_id, now)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (StatusCode::CONFLICT, "The game is over.")
    );
    assert_ledger_matches(&pool, game_id).await;
}

#[tokio::test]
async fn a_dev_game_never_ends_by_time() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let host = human(&pool).await;
    let other = human(&pool).await;
    let game = game::create_game(
        &pool,
        &host,
        NewGame {
            dev: true,
            ..NewGame::default()
        },
    )
    .await
    .unwrap();
    for account in [&host, &other] {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();
    let much_later = Utc::now() + Duration::days(365);
    assert!(
        !game_over::check_game(&pool, game.id, much_later)
            .await
            .unwrap()
    );
    let snap = game::snapshot(&pool, &host, game.id, much_later)
        .await
        .unwrap();
    assert_eq!(
        (snap.game.status.as_str(), snap.game.ends_at),
        ("in_progress", None)
    );
    assert!(snap.standings.is_none());
    let bbl = listings(&pool, game.id).await[0];
    game::act(&pool, &fake, &other, game.id, bbl, Action::Buy, much_later)
        .await
        .unwrap();
}

#[tokio::test]
async fn flip_puts_you_out_and_the_last_one_standing_wins() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    let [a, b, c] = [&accounts[0], &accounts[1], &accounts[2]];
    game::start_game(&pool, fake.as_ref(), a, game_id)
        .await
        .unwrap();
    // C will be last standing despite the lowest net worth.
    set_balance(&pool, game_id, c, 1).await;

    // A flips over REST.
    let (status, flipped) = call(
        &app,
        Method::POST,
        &format!("/games/{game_id}/flip"),
        Some(&token(&pool, a).await),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{flipped}");
    assert_eq!(flipped["message"], "You flipped: you're out of the game.");
    assert_eq!(
        (
            flipped["player"]["out_reason"].as_str(),
            flipped["player"]["status"].as_str()
        ),
        (Some("flipped"), Some("defeated"))
    );
    assert_eq!(
        flipped["game"]["status"], "in_progress",
        "two still standing"
    );

    let bbl = listings(&pool, game_id).await[0];
    let err = game::act(
        &pool,
        fake.as_ref(),
        a,
        game_id,
        bbl,
        Action::Buy,
        Utc::now(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        (err.status, err.message.as_str()),
        (StatusCode::CONFLICT, "You're out of this game.")
    );
    let err = game_over::flip(&pool, a, game_id, Utc::now())
        .await
        .unwrap_err();
    assert_eq!(err.message, "You're already out of this game.");

    let last = game_over::flip(&pool, b, game_id, Utc::now())
        .await
        .unwrap();
    assert_eq!(
        (last.game.status.as_str(), last.game.ended_by.as_deref()),
        ("ended", Some(LAST_STANDING))
    );
    let standings = game::snapshot(&pool, c, game_id, Utc::now())
        .await
        .unwrap()
        .standings
        .unwrap();
    assert_eq!(
        standings[0].player_id,
        player_id(&pool, game_id, c).await,
        "last one standing is 1st"
    );
    assert!(standings[0].net_worth < standings[1].net_worth);
    assert!(standings[1].net_worth >= standings[2].net_worth);
    assert_eq!(wins(&pool, c).await, 1);
    assert_eq!(placements(&pool, c).await[0].4, None);
    assert_eq!(placements(&pool, a).await[0].4.as_deref(), Some("flipped"));
    assert_eq!(placements(&pool, b).await[0].3, LAST_STANDING);
}

#[tokio::test]
async fn a_third_of_the_game_in_debt_puts_you_out() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let (game_id, accounts) = lobby(&pool, &fake, 3).await;
    let [a, b, c] = [&accounts[0], &accounts[1], &accounts[2]];
    game::start_game(&pool, &fake, a, game_id).await.unwrap();
    let now = Utc::now();

    // A climbs out of debt by selling: the clock clears.
    sqlx::query("UPDATE game_player SET balance = -100, in_debt_since = $3 WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(a.id)
        .bind(now - Duration::minutes(5))
        .execute(&pool)
        .await
        .unwrap();
    let start_bbl: i64 =
        sqlx::query_scalar("SELECT bbl FROM game_property WHERE owner_player_id = $1")
            .bind(player_id(&pool, game_id, a).await)
            .fetch_one(&pool)
            .await
            .unwrap();
    let sold = game::act(&pool, &fake, a, game_id, start_bbl, Action::Sell, now)
        .await
        .unwrap();
    assert!(sold.player.balance > 0);
    assert_eq!(sold.player.in_debt_since, None);

    // A 10-minute game: the limit is 3 min 20 s. B has been in debt for 3:19: still in. At 3:20, out.
    let snap = game::snapshot(&pool, b, game_id, now).await.unwrap();
    assert_eq!(snap.penalties.debt_limit_seconds, 200);
    sqlx::query("UPDATE game_player SET balance = -500, in_debt_since = $3 WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(b.id)
        .bind(now - Duration::seconds(199))
        .execute(&pool)
        .await
        .unwrap();
    assert!(!game_over::check_game(&pool, game_id, now).await.unwrap());
    let snap = game::snapshot(&pool, b, game_id, now).await.unwrap();
    assert!(snap.players.iter().all(|p| p.out_reason.is_none()));

    let later = now + Duration::seconds(1);
    assert!(
        !game_over::check_game(&pool, game_id, later).await.unwrap(),
        "A and C still standing"
    );
    let snap = game::snapshot(&pool, b, game_id, later).await.unwrap();
    let out: Vec<_> = snap
        .players
        .iter()
        .filter_map(|p| p.out_reason.as_deref().map(|r| (p.account_id, r)))
        .collect();
    assert_eq!(out, [(b.id, "debt")]);
    let news: String =
        sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 AND kind = 'out'")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        news.ends_with("was in debt for 3 minutes 20 seconds and is out of the game."),
        "{news}"
    );

    // C flips: A is the last one standing.
    let flipped = game_over::flip(&pool, c, game_id, later).await.unwrap();
    assert_eq!(flipped.game.ended_by.as_deref(), Some(LAST_STANDING));
    assert_eq!(placements(&pool, a).await[0].0, 1);
    assert_eq!(placements(&pool, b).await[0].4.as_deref(), Some("debt"));
}

#[tokio::test]
async fn dev_games_keep_a_10_minute_debt_limit() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let accounts = [human(&pool).await, human(&pool).await, human(&pool).await];
    let dev = NewGame {
        dev: true,
        ..NewGame::default()
    };
    let game_id = game::create_game(&pool, &accounts[0], dev)
        .await
        .unwrap()
        .id;
    for account in &accounts {
        game::join_game(&pool, &fake, account, game_id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &accounts[0], game_id)
        .await
        .unwrap();
    let b = &accounts[1];
    let now = crate::tests::db_now();
    let snap = game::snapshot(&pool, b, game_id, now).await.unwrap();
    assert_eq!(snap.penalties.debt_limit_seconds, 600);

    sqlx::query("UPDATE game_player SET balance = -500, in_debt_since = $3 WHERE game_id = $1 AND account_id = $2")
        .bind(game_id)
        .bind(b.id)
        .bind(now - Duration::seconds(599))
        .execute(&pool)
        .await
        .unwrap();
    game_over::check_game(&pool, game_id, now).await.unwrap();
    let snap = game::snapshot(&pool, b, game_id, now).await.unwrap();
    assert!(
        snap.players.iter().all(|p| p.out_reason.is_none()),
        "9:59 in debt: still in"
    );
    assert_eq!(
        snap.penalties.my_out_at,
        Some(now - Duration::seconds(599) + Duration::minutes(10))
    );

    let later = now + Duration::seconds(1);
    game_over::check_game(&pool, game_id, later).await.unwrap();
    let out: Option<String> = sqlx::query_scalar(
        "SELECT out_reason FROM game_player WHERE game_id = $1 AND account_id = $2",
    )
    .bind(game_id)
    .bind(b.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(out.as_deref(), Some("debt"));
    let news: String =
        sqlx::query_scalar("SELECT text FROM news_item WHERE game_id = $1 AND kind = 'out'")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        news.ends_with("was in debt for 10 minutes and is out of the game."),
        "{news}"
    );
}

/// An agent's result goes on its profile (and its win); teardown deletes the game, every row in it
/// and the agent's account, but keeps placements and human accounts.
#[tokio::test]
async fn agents_placements_wins_and_teardown() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let host = human(&pool).await;
    let agent = auth::register(
        &pool,
        &unique_username(),
        "pw",
        NewAccount::Agent {
            profile_id: "bobby-baccalieri",
        },
    )
    .await
    .unwrap();
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    for account in [&host, &agent] {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();
    set_balance(&pool, game.id, &host, 0).await; // the agent wins on net worth
    let profile_wins = || async {
        sqlx::query_scalar::<_, i32>("SELECT wins FROM profile WHERE id = 'bobby-baccalieri'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let wins_before = profile_wins().await;

    let ended_at = started_at(&pool, game.id).await + Duration::minutes(10);
    assert!(
        game_over::check_game(&pool, game.id, ended_at)
            .await
            .unwrap()
    );
    assert_eq!(profile_wins().await, wins_before + 1);
    assert_eq!(wins(&pool, &host).await, 0);
    let agent_placement: (Option<Uuid>, i32) = sqlx::query_as(
        "SELECT account_id, place FROM placement WHERE profile_id = 'bobby-baccalieri' AND finished_at = $1",
    )
    .bind(ended_at)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(agent_placement, (None, 1));
    assert_eq!(placements(&pool, &host).await[0].0, 2);

    // Not before the grace period is over; then everything goes.
    assert!(
        !game_over::teardown_if_due(
            &pool,
            game.id,
            ended_at + GRACE - Duration::seconds(1),
            GRACE
        )
        .await
        .unwrap()
    );
    assert!(
        game::snapshot(&pool, &host, game.id, ended_at)
            .await
            .is_ok()
    );
    assert!(
        game_over::teardown_if_due(&pool, game.id, ended_at + GRACE, GRACE)
            .await
            .unwrap()
    );
    assert!(
        !game_over::teardown_if_due(&pool, game.id, ended_at + GRACE, GRACE)
            .await
            .unwrap(),
        "idempotent"
    );

    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM game WHERE id = $1) + (SELECT count(*) FROM game_player WHERE game_id = $1) \
              + (SELECT count(*) FROM game_property WHERE game_id = $1) + (SELECT count(*) FROM ledger_entry WHERE game_id = $1) \
              + (SELECT count(*) FROM news_item WHERE game_id = $1) + (SELECT count(*) FROM game_event WHERE game_id = $1)",
    )
    .bind(game.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    let accounts: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM account WHERE id = ANY($1)")
        .bind(vec![host.id, agent.id])
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        accounts,
        [host.id],
        "the agent's account is gone, the human's stays"
    );
    assert_eq!(
        placements(&pool, &host).await.len(),
        1,
        "placements survive"
    );
    let err = game::snapshot(&pool, &host, game.id, ended_at + GRACE)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::NOT_FOUND);
}

/// The human flips and two agents are left: the game ends (`humans_out`) instead of the agents
/// playing on alone, ranked by net worth; agents are told it's over. A game nobody human ever joined
/// plays on when one agent flips.
#[tokio::test]
async fn the_game_ends_once_every_human_is_out() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let agent = |profile_id: &'static str| {
        let pool = pool.clone();
        async move {
            auth::register(
                &pool,
                &unique_username(),
                "pw",
                NewAccount::Agent { profile_id },
            )
            .await
            .unwrap()
        }
    };
    let host = human(&pool).await;
    let (paulie, silvio) = (agent("paulie-walnuts").await, agent("silvio-dante").await);
    let game = game::create_game(
        &pool,
        &host,
        NewGame {
            dev: true,
            ..NewGame::default()
        },
    )
    .await
    .unwrap();
    for account in [&host, &paulie, &silvio] {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();
    let reminder = || async {
        crate::mcp::character::reminder(&pool, &paulie, game.id)
            .await
            .unwrap()
            .unwrap()
    };
    assert!(reminder().await.starts_with("You are Paulie"));

    let flipped = game_over::flip(&pool, &host, game.id, Utc::now())
        .await
        .unwrap();
    assert_eq!(
        (
            flipped.game.status.as_str(),
            flipped.game.ended_by.as_deref()
        ),
        ("ended", Some(HUMANS_OUT))
    );
    assert_eq!(placements(&pool, &host).await[0].3, HUMANS_OUT);
    assert_eq!(reminder().await, crate::mcp::character::GAME_OVER_NOTE);

    // Agents only: one flipping leaves two standing, so it plays on; that agent is told it's out.
    let (christopher, bobby, furio) = (
        agent("christopher-moltisanti").await,
        agent("bobby-baccalieri").await,
        agent("furio-giunta").await,
    );
    let game = game::create_game(&pool, &christopher, NewGame::default())
        .await
        .unwrap();
    for account in [&christopher, &bobby, &furio] {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &christopher, game.id)
        .await
        .unwrap();
    let flipped = game_over::flip(&pool, &christopher, game.id, Utc::now())
        .await
        .unwrap();
    assert_eq!(flipped.game.status, "in_progress");
    assert_eq!(
        crate::mcp::character::reminder(&pool, &christopher, game.id)
            .await
            .unwrap()
            .unwrap(),
        crate::mcp::character::OUT_NOTE
    );
}

/// A game whose humans were all out before the rule existed is ended by the next check (the
/// game-over loop's tick checks games whose humans are all out).
#[tokio::test]
async fn the_check_ends_a_game_whose_humans_are_all_out() {
    let pool = test_pool().await;
    let fake = FakeParcels::new();
    let host = human(&pool).await;
    let mut agents = Vec::new();
    for profile_id in ["paulie-walnuts", "silvio-dante"] {
        agents.push(
            auth::register(
                &pool,
                &unique_username(),
                "pw",
                NewAccount::Agent { profile_id },
            )
            .await
            .unwrap(),
        );
    }
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    for account in std::iter::once(&host).chain(&agents) {
        game::join_game(&pool, &fake, account, game.id)
            .await
            .unwrap();
    }
    game::start_game(&pool, &fake, &host, game.id)
        .await
        .unwrap();
    // Out without going through flip (as before this rule): nothing ended the game.
    sqlx::query("UPDATE game_player SET out_reason = 'flipped', status = 'defeated' WHERE game_id = $1 AND account_id = $2")
        .bind(game.id)
        .bind(host.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        game_over::check_game(&pool, game.id, Utc::now())
            .await
            .unwrap()
    );
    let ended_by: Option<String> = sqlx::query_scalar("SELECT ended_by FROM game WHERE id = $1")
        .bind(game.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(ended_by.as_deref(), Some(HUMANS_OUT));
}
