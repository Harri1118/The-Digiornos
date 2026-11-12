//! Schema checks: what a game's deletion cascades to, and what outlives the game.

use uuid::Uuid;

use crate::auth;
use crate::tests::{test_pool, unique_username};

/// Deleting a GAME takes every row of that game with it (and leaves the accounts alone).
#[tokio::test]
async fn deleting_a_game_cascades() {
    let pool = test_pool().await;
    let host = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();
    let rival = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();

    // One of everything, all in one game.
    let game_id: Uuid = sqlx::query_scalar(
        "WITH g AS (INSERT INTO game (host_account_id, property_count) VALUES ($1, 10) RETURNING id),
         p1 AS (INSERT INTO game_player (game_id, account_id, character) SELECT id, $1, 'tony-soprano' FROM g RETURNING id, game_id),
         p2 AS (INSERT INTO game_player (game_id, account_id, character) SELECT id, $2, 'phil-leotardo' FROM g RETURNING id),
         prop AS (INSERT INTO game_property (game_id, bbl, owner_player_id, worth) SELECT p1.game_id, 1000010001, p1.id, 5000 FROM p1 RETURNING game_id, bbl),
         crew AS (INSERT INTO crew (game_id, capo_player_id, name) SELECT game_id, id, 'The Bada Bing' FROM p1 RETURNING id),
         ci AS (INSERT INTO crew_invite (crew_id, from_player_id, to_player_id) SELECT crew.id, p1.id, p2.id FROM crew, p1, p2),
         a AS (INSERT INTO auction (game_id, bbl, seller_player_id, visibility, opening_price, ends_at)
               SELECT prop.game_id, prop.bbl, p1.id, 'private', 100, now() + interval '1 minute' FROM prop, p1 RETURNING id),
         b AS (INSERT INTO bid (auction_id, bidder_player_id, amount) SELECT a.id, p2.id, 150 FROM a, p2),
         ai AS (INSERT INTO auction_invite (auction_id, player_id) SELECT a.id, p2.id FROM a, p2),
         s AS (INSERT INTO sitdown (game_id, caller_player_id) SELECT game_id, id FROM p1 RETURNING id, game_id),
         sm AS (INSERT INTO sitdown_member (sitdown_id, player_id) SELECT s.id, p2.id FROM s, p2),
         sc AS (INSERT INTO chat_message (game_id, sender_player_id, sitdown_id, kind, body) SELECT s.game_id, p1.id, s.id, 'text', 'hi' FROM s, p1),
         dm AS (INSERT INTO dm_thread (game_id, requester_player_id, recipient_player_id) SELECT p1.game_id, p1.id, p2.id FROM p1, p2 RETURNING id, game_id),
         dc AS (INSERT INTO chat_message (game_id, sender_player_id, dm_thread_id, kind, body) SELECT dm.game_id, p2.id, dm.id, 'sticker', '🍝' FROM dm, p2),
         n AS (INSERT INTO news_item (game_id, kind, text, actor_player_id) SELECT game_id, 'sale', 'sold', id FROM p1),
         l AS (INSERT INTO ledger_entry (game_id, player_id, amount, reason) SELECT game_id, id, 100000, 'start' FROM p1),
         e AS (INSERT INTO game_event (game_id, type, audience) SELECT p1.game_id, 'chat', ARRAY[p1.id] FROM p1)
         SELECT id FROM g",
    )
    .bind(host.id)
    .bind(rival.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Rows reachable from this game, per table (indirect tables are counted through their parent).
    let count_sql = "SELECT
        (SELECT count(*) FROM game WHERE id = $1)
      + (SELECT count(*) FROM game_player WHERE game_id = $1)
      + (SELECT count(*) FROM game_property WHERE game_id = $1)
      + (SELECT count(*) FROM crew WHERE game_id = $1)
      + (SELECT count(*) FROM crew_invite JOIN crew ON crew.id = crew_id WHERE crew.game_id = $1)
      + (SELECT count(*) FROM auction WHERE game_id = $1)
      + (SELECT count(*) FROM bid JOIN auction ON auction.id = auction_id WHERE auction.game_id = $1)
      + (SELECT count(*) FROM auction_invite JOIN auction ON auction.id = auction_id WHERE auction.game_id = $1)
      + (SELECT count(*) FROM sitdown WHERE game_id = $1)
      + (SELECT count(*) FROM sitdown_member JOIN sitdown ON sitdown.id = sitdown_id WHERE sitdown.game_id = $1)
      + (SELECT count(*) FROM dm_thread WHERE game_id = $1)
      + (SELECT count(*) FROM chat_message WHERE game_id = $1)
      + (SELECT count(*) FROM news_item WHERE game_id = $1)
      + (SELECT count(*) FROM ledger_entry WHERE game_id = $1)
      + (SELECT count(*) FROM game_event WHERE game_id = $1)";
    let before: i64 = sqlx::query_scalar(count_sql)
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        before, 17,
        "one game, 2 players, 2 chat messages, one of everything else"
    );

    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();

    let after: i64 = sqlx::query_scalar(count_sql)
        .bind(game_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, 0);
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM account WHERE id = ANY($1)")
        .bind(vec![host.id, rival.id])
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(accounts, 2, "accounts outlive the game");
}

/// Placements outlive the game (no FK to it), and a human's survive their account's deletion.
#[tokio::test]
async fn placements_survive_the_game_and_the_account() {
    let pool = test_pool().await;
    let human = auth::register(
        &pool,
        &unique_username(),
        "pw",
        auth::NewAccount::Human { avatar: None },
    )
    .await
    .unwrap();
    let game_id: Uuid = sqlx::query_scalar(
        "INSERT INTO game (host_account_id, property_count) VALUES ($1, 10) RETURNING id",
    )
    .bind(human.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO placement (account_id, profile_id, place, players, net_worth, ended_by, out_reason, game_hours)
         VALUES ($1, NULL, 1, 2, 150000, 'time_limit', NULL, 60),
                (NULL, 'phil-leotardo', 2, 2, 90000, 'time_limit', 'debt', 60)
         RETURNING id",
    )
    .bind(human.id)
    .fetch_all(&pool)
    .await
    .unwrap();

    // Both owners at once is refused.
    let both = sqlx::query(
        "INSERT INTO placement (account_id, profile_id, place, players, net_worth, ended_by, game_hours)
         VALUES ($1, 'tony-soprano', 1, 1, 0, 'last_standing', 1)",
    )
    .bind(human.id)
    .execute(&pool)
    .await;
    assert!(both.is_err());

    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM account WHERE id = $1")
        .bind(human.id)
        .execute(&pool)
        .await
        .unwrap();
    let left: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT account_id, profile_id FROM placement WHERE id = ANY($1) ORDER BY id",
    )
    .bind(&ids)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        left,
        [(None, None), (None, Some("phil-leotardo".to_owned()))]
    );
    sqlx::query("DELETE FROM placement WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&pool)
        .await
        .unwrap();
}

/// Every news kind, event type and ledger reason the code (and the contracts) write is allowed by
/// the shared CHECK lists, so a migration that rewrites a list and drops one fails here, loudly.
#[tokio::test]
async fn every_news_kind_event_type_and_ledger_reason_is_allowed() {
    let pool = crate::tests::test_pool().await;
    let fake = crate::parcel_api::fake::FakeParcels::new();
    let (game_id, accounts) = crate::tests::lobby(&pool, &fake, 1).await;
    let player = crate::tests::player_id(&pool, game_id, &accounts[0]).await;
    let news = [
        "sale",
        "auction",
        "burn",
        "transfer",
        "sitdown",
        "foreclosure",
        "jail",
        "market",
        "out",
        "game_over",
        "crew",
        "tax",
        "debt",
    ];
    let events = [
        "chat",
        "dm_request",
        "dm_answer",
        "news",
        "property",
        "player",
        "auction",
        "bid",
        "sitdown_ended",
        "crew",
        "game_over",
        "sitdown",
        "crew_invite",
        "penalty",
        "presence",
    ];
    let reasons = [
        "start",
        "buy",
        "sell",
        "burn_payout",
        "invest",
        "auction_sale",
        "auction_purchase",
        "tax",
        "upkeep",
        "income",
    ];
    for kind in news {
        let ok = sqlx::query("INSERT INTO news_item (game_id, kind, text) VALUES ($1, $2, 'x')")
            .bind(game_id)
            .bind(kind)
            .execute(&pool)
            .await;
        assert!(ok.is_ok(), "news kind {kind} isn't allowed");
    }
    for kind in events {
        let ok = sqlx::query("INSERT INTO game_event (game_id, type) VALUES ($1, $2)")
            .bind(game_id)
            .bind(kind)
            .execute(&pool)
            .await;
        assert!(ok.is_ok(), "event type {kind} isn't allowed");
    }
    for reason in reasons {
        let ok = sqlx::query(
            "INSERT INTO ledger_entry (game_id, player_id, amount, reason) VALUES ($1, $2, 0, $3)",
        )
        .bind(game_id)
        .bind(player)
        .bind(reason)
        .execute(&pool)
        .await;
        assert!(ok.is_ok(), "ledger reason {reason} isn't allowed");
    }
    for status in ["live", "sold", "no_bids", "fell_through", "cancelled"] {
        let ok = sqlx::query(
            "INSERT INTO auction (game_id, bbl, seller_player_id, visibility, status, opening_price, ends_at) \
             SELECT $1, bbl, $2, 'public', $3, 1, now() FROM game_property WHERE game_id = $1 LIMIT 1",
        )
        .bind(game_id)
        .bind(player)
        .bind(status)
        .execute(&pool)
        .await;
        assert!(ok.is_ok(), "auction status {status} isn't allowed");
    }
    sqlx::query("DELETE FROM game WHERE id = $1")
        .bind(game_id)
        .execute(&pool)
        .await
        .unwrap();
}
