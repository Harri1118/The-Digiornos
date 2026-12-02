//! The bots' loop (spawned in main, like the market and game-over loops). Every `TICK` it finds
//! the bots still in running games (one query; nothing more when there are none), and for each
//! game where a bot is due loads the game's state once (game, players, properties, live auctions,
//! and, when a bot is due to chat, what waits for the bots' answers). Then each due bot makes at
//! most one move and one chat move, through the same functions REST and MCP call (`game::act`,
//! `auctions::bid` / `pass`, `social::*`), so every rule applies; in-process calls don't pass the
//! HTTP rate limits (limits.rs). Paces live in memory: after a restart bots wait one pace and go on.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use super::policy::{self, Chat, Difficulty, LiveAuction, Move, Rng, Seen, Waiting};
use crate::entities::account::Account;
use crate::entities::game::player::Player;
use crate::entities::game::property::{Property, property_columns};
use crate::error::ApiResult;
use crate::game::auctions;
use crate::game::{self, Action, find_game, game_over, rules};
use crate::parcel_api::ParcelApi;
use crate::social::{MessageKind, Roster, crews, dms, sitdowns};

/// How often the loop looks for bots due to act.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(2);

/// When each bot (by player id) moves and chats next.
#[derive(Default)]
pub struct Clocks(HashMap<Uuid, Clock>);

#[derive(Debug, Clone, Copy)]
struct Clock {
    play_at: DateTime<Utc>,
    chat_at: DateTime<Utc>,
    greeted: bool, // had its one chance to say hello
}

impl Clocks {
    /// Makes every known bot due now (tests).
    #[cfg(test)]
    pub fn all_due(&mut self, now: DateTime<Utc>) {
        for clock in self.0.values_mut() {
            clock.play_at = now;
            clock.chat_at = now;
        }
    }
}

/// What a tick did (for tests and the debug line).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Bots in running games.
    pub bots: usize,
    /// Games whose state was loaded (a bot was due).
    pub games_loaded: usize,
    pub moves: usize,
    pub chats: usize,
    /// Moves or chats the game refused (a listing bought meanwhile, a pace…): logged at debug.
    pub refused: usize,
}

#[derive(sqlx::FromRow)]
struct BotRow {
    #[sqlx(flatten)]
    account: Account,
    game_id: Uuid,
    player_id: Uuid,
    difficulty: String,
}

/// The background task (spawned in main).
pub async fn run(pool: PgPool, parcels: Arc<dyn ParcelApi>) {
    let mut clocks = Clocks::default();
    let mut every = tokio::time::interval(TICK);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let mut rng = || rand::random::<f64>();
        let ticked = tick(
            &pool,
            parcels.as_ref(),
            Utc::now(),
            None,
            &mut clocks,
            &mut rng,
        );
        if let Err(err) = crate::logging::tick("bots", ticked).await {
            tracing::warn!(error = %err, "bot tick failed");
        }
    }
}

/// One pass of the loop at `now`, over every game (`only`: None) or just these. Tests call it with
/// their own games, clock and rolls (the test database holds other tests' games).
pub async fn tick(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    now: DateTime<Utc>,
    only: Option<&[Uuid]>,
    clocks: &mut Clocks,
    rng: Rng<'_>,
) -> ApiResult<Report> {
    let rows: Vec<BotRow> = sqlx::query_as(
        "SELECT a.id, a.kind, a.username, a.avatar, a.profile_id, a.wins, a.losses, a.created_at, a.guest, \
                gb.game_id, gb.player_id, gb.difficulty \
         FROM game_bot gb JOIN game g ON g.id = gb.game_id \
         JOIN game_player gp ON gp.id = gb.player_id JOIN account a ON a.id = gp.account_id \
         WHERE g.status = 'in_progress' AND gp.out_reason IS NULL \
           AND (g.duration_minutes IS NULL OR g.started_at + make_interval(mins => g.duration_minutes) > $1) \
           AND ($2::uuid[] IS NULL OR gb.game_id = ANY($2))",
    )
    .bind(now)
    .bind(only)
    .fetch_all(pool)
    .await?;
    let mut report = Report {
        bots: rows.len(),
        ..Report::default()
    };
    let live: HashSet<Uuid> = rows.iter().map(|r| r.player_id).collect();
    clocks.0.retain(|id, _| live.contains(id));

    let mut games: BTreeMap<Uuid, Vec<Turn>> = BTreeMap::new();
    for row in rows {
        let difficulty = Difficulty::parse(&row.difficulty).unwrap_or_default();
        let clock = *clocks.0.entry(row.player_id).or_insert_with(|| Clock {
            // First seen (a new game, or after a restart): start after one pace, not all at once.
            play_at: now + policy::pace(difficulty.style(), rng),
            chat_at: now + chat_pace(rng),
            greeted: false,
        });
        // Every bot still in goes in its game's list (they're who the others never answer).
        games.entry(row.game_id).or_default().push(Turn {
            play: clock.play_at <= now,
            chat: clock.chat_at <= now,
            row,
            difficulty,
        });
    }
    for (game_id, turns) in games {
        if !turns.iter().any(|t| t.play || t.chat) {
            continue; // nobody due: no queries for this game
        }
        report.games_loaded += 1;
        if let Err(err) =
            play_game(pool, parcels, game_id, turns, now, clocks, rng, &mut report).await
        {
            tracing::warn!(%game_id, error = %err, "bot turns failed");
        }
    }
    if report.games_loaded > 0 {
        tracing::debug!(?report, "bots ticked");
    }
    Ok(report)
}

struct Turn {
    row: BotRow,
    difficulty: Difficulty,
    play: bool,
    chat: bool,
}

fn chat_pace(rng: Rng) -> Duration {
    let (lo, hi) = policy::CHAT_PACE_SECS;
    Duration::milliseconds(((lo + (hi - lo) * rng()) * 1000.0) as i64)
}

/// One game's bots (`turns`: all of them still in): the state once, then each due bot's turn.
#[allow(clippy::too_many_arguments)]
async fn play_game(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    game_id: Uuid,
    turns: Vec<Turn>,
    now: DateTime<Utc>,
    clocks: &mut Clocks,
    rng: Rng<'_>,
    report: &mut Report,
) -> ApiResult<()> {
    let game = find_game(pool, game_id).await?;
    if game_over::refuse_unless_running(&game, now).is_err() {
        return Ok(());
    }
    let bot_ids: Vec<Uuid> = turns.iter().map(|t| t.row.player_id).collect();
    let mut conn = pool.acquire().await?;
    let roster = Roster::load(&mut conn, game_id).await?;
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 ORDER BY bbl"
    );
    let properties: Vec<Property> = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_all(&mut *conn)
        .await?;
    let mut properties: Vec<Property> = properties
        .into_iter()
        .map(|p| rules::with_burnable_at(p, game.seconds_per_game_hour))
        .collect();
    let mut live_auctions: Vec<LiveAuction> = sqlx::query_as(
        "SELECT a.id, a.bbl, a.seller_player_id, a.opening_price, a.ends_at, \
                h.bidder_player_id AS high_bidder, h.amount AS high_amount, \
                ARRAY(SELECT player_id FROM auction_pass p WHERE p.auction_id = a.id) AS passed \
         FROM auction a LEFT JOIN LATERAL ( \
             SELECT bidder_player_id, amount FROM bid WHERE auction_id = a.id AND voided_at IS NULL \
             ORDER BY amount DESC, at DESC LIMIT 1) h ON true \
         WHERE a.game_id = $1 AND a.status = 'live'",
    )
    .bind(game_id)
    .fetch_all(&mut *conn)
    .await?;
    let waiting: Vec<Waiting> = if turns.iter().any(|t| t.chat) {
        inbox(&mut conn, game_id, &bot_ids).await?
    } else {
        Vec::new()
    };
    drop(conn); // the moves take their own connections

    // Who a bot may greet: players still in who aren't bots.
    let others: Vec<Uuid> = roster
        .0
        .iter()
        .filter(|p| !bot_ids.contains(&p.id) && p.out_reason.is_none())
        .map(|p| p.id)
        .collect();

    // A sitdown one bot answered this tick: the others leave it (the last word is a bot's now).
    let mut answered: HashSet<Uuid> = HashSet::new();
    for turn in turns.into_iter().filter(|t| t.play || t.chat) {
        let Some(me) = roster.get(turn.row.player_id).cloned() else {
            continue;
        };
        let account = &turn.row.account;
        let clock = clocks.0.get_mut(&me.id).expect("scheduled above");
        if turn.play {
            let seen = Seen {
                now,
                seconds_per_game_hour: game.seconds_per_game_hour,
                me: &me,
                properties: &properties,
                auctions: &live_auctions,
            };
            let style = turn.difficulty.style();
            let chosen = policy::decide(&seen, style, rng);
            clock.play_at = now + policy::pace(style, rng);
            if chosen != Move::Wait {
                let done = make_move(
                    pool,
                    parcels,
                    account,
                    &me,
                    chosen,
                    now,
                    &mut properties,
                    &mut live_auctions,
                )
                .await;
                report.moves += 1;
                outcome(game_id, &me, &format!("{chosen:?}"), done, report);
            }
        }
        if turn.chat {
            let mine: Vec<&Waiting> = waiting
                .iter()
                .filter(|w| w.bot_id == me.id)
                .filter(|w| {
                    w.kind != "sitdown_message"
                        || !w.ref_id.is_some_and(|id| answered.contains(&id))
                })
                .collect();
            let greet_to = (!clock.greeted).then_some(others.as_slice());
            let said = policy::chat(&mine, greet_to, now, rng);
            clock.chat_at = now + chat_pace(rng);
            if matches!(said, Chat::Greet { .. } | Chat::Nothing) {
                clock.greeted = true; // its one chance, taken or not
            }
            if let Chat::Sitdown { id, .. } = said {
                answered.insert(id);
            }
            if said != Chat::Nothing {
                let done = say(pool, account, game_id, &said, now).await;
                report.chats += 1;
                outcome(game_id, &me, &format!("{said:?}"), done, report);
            }
        }
    }
    Ok(())
}

/// One log line per bot action: debug when it went through or the game refused it (a race with
/// another player, a pace), warn when it failed.
fn outcome(game_id: Uuid, me: &Player, what: &str, done: ApiResult<()>, report: &mut Report) {
    match done {
        Ok(()) => {
            tracing::debug!(%game_id, player_id = %me.id, bot = %me.name, action = what, "bot acted")
        }
        Err(err) if err.status.is_client_error() => {
            report.refused += 1;
            tracing::debug!(%game_id, player_id = %me.id, bot = %me.name, action = what, refused = %err.message, "bot action refused");
        }
        Err(err) => {
            tracing::warn!(%game_id, player_id = %me.id, bot = %me.name, action = what, error = %err, "bot action failed")
        }
    }
}

/// Carries a move out and keeps this tick's view of the game current for the bots after it.
#[allow(clippy::too_many_arguments)]
async fn make_move(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    me: &Player,
    chosen: Move,
    now: DateTime<Utc>,
    properties: &mut [Property],
    live_auctions: &mut Vec<LiveAuction>,
) -> ApiResult<()> {
    let game_id = me.game_id;
    let (bbl, action) = match chosen {
        Move::Buy(bbl) => (bbl, Action::Buy),
        Move::Sell(bbl) => (bbl, Action::Sell),
        Move::Burn(bbl) => (bbl, Action::Burn),
        Move::Invest(bbl) => (bbl, Action::Invest),
        Move::Bid { auction_id, amount } => {
            let result = auctions::bid(pool, account, game_id, auction_id, amount, now).await?;
            update_auction(live_auctions, result.auction);
            return Ok(());
        }
        Move::Pass(auction_id) => {
            let result = auctions::pass(pool, account, game_id, auction_id, now).await?;
            update_auction(live_auctions, result.auction);
            return Ok(());
        }
        Move::Wait => return Ok(()),
    };
    let result = game::act(pool, parcels, account, game_id, bbl, action, now).await?;
    if let Some(p) = properties.iter_mut().find(|p| p.bbl == bbl) {
        *p = result.property;
    }
    Ok(())
}

fn update_auction(live_auctions: &mut Vec<LiveAuction>, seen: auctions::Auction) {
    if seen.status != auctions::LIVE {
        live_auctions.retain(|a| a.id != seen.id);
    } else if let Some(a) = live_auctions.iter_mut().find(|a| a.id == seen.id) {
        a.high_bidder = seen.high_bid.as_ref().map(|b| b.player_id);
        a.high_amount = seen.high_bid.as_ref().map(|b| b.amount);
        a.passed = seen.passed_player_ids;
    }
}

async fn say(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    said: &Chat,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let text = MessageKind::Text;
    match *said {
        Chat::AnswerDm { from, accept } => {
            dms::answer(pool, account, game_id, from, accept, now).await?;
        }
        Chat::Dm { to, text: line } => {
            dms::send(pool, account, game_id, to, text, line, now).await?;
        }
        Chat::AnswerSitdown { id, accept } => {
            sitdowns::answer(pool, account, game_id, id, accept, now).await?;
        }
        Chat::Sitdown { id, text: line } => {
            sitdowns::send(pool, account, game_id, id, text, line, now).await?;
        }
        Chat::AnswerCrew { id, accept: true } => {
            crews::accept(pool, account, game_id, id, now).await?;
        }
        Chat::AnswerCrew { id, accept: false } => {
            crews::decline(pool, account, game_id, id, now).await?;
        }
        Chat::Greet { to, pitch } => {
            dms::request(pool, account, game_id, to, pitch, now).await?;
        }
        Chat::Nothing => {}
    }
    Ok(())
}

/// Everything in this game waiting for one of `bots` to answer, in one query: DM requests to
/// them; accepted DM threads whose last word (a message, else the requester's pitch) is the other
/// player's; sitdown invites; joined sitdowns whose last message (not a system line) isn't a
/// bot's; pending crew invites. Bots never answer bots, so they can't talk in circles.
async fn inbox(
    conn: &mut sqlx::PgConnection,
    game_id: Uuid,
    bots: &[Uuid],
) -> ApiResult<Vec<Waiting>> {
    Ok(sqlx::query_as(
        "SELECT 'dm_request' AS kind, t.recipient_player_id AS bot_id, t.requester_player_id AS other_id, \
                NULL::uuid AS ref_id, t.requested_at AS at \
         FROM dm_thread t \
         WHERE t.game_id = $1 AND t.status = 'requested' AND t.recipient_player_id = ANY($2) \
           AND t.requester_player_id <> ALL($2) \
         UNION ALL \
         SELECT 'dm_message', b.id, \
                CASE WHEN t.requester_player_id = b.id THEN t.recipient_player_id ELSE t.requester_player_id END, \
                NULL::uuid, COALESCE(m.sent_at, t.answered_at, t.requested_at) \
         FROM dm_thread t JOIN unnest($2::uuid[]) AS b(id) ON b.id IN (t.requester_player_id, t.recipient_player_id) \
         LEFT JOIN LATERAL (SELECT sender_player_id, sent_at FROM chat_message WHERE dm_thread_id = t.id \
                            ORDER BY sent_at DESC, id DESC LIMIT 1) m ON true \
         WHERE t.game_id = $1 AND t.status = 'accepted' \
           AND NOT (t.requester_player_id = ANY($2) AND t.recipient_player_id = ANY($2)) \
           AND COALESCE(m.sender_player_id, t.requester_player_id) <> b.id \
         UNION ALL \
         SELECT 'sitdown_invite', sm.player_id, NULL::uuid, s.id, s.started_at \
         FROM sitdown s JOIN sitdown_member sm ON sm.sitdown_id = s.id \
         WHERE s.game_id = $1 AND s.ended_at IS NULL AND sm.status = 'invited' AND sm.player_id = ANY($2) \
         UNION ALL \
         SELECT 'sitdown_message', sm.player_id, NULL::uuid, s.id, m.sent_at \
         FROM sitdown s JOIN sitdown_member sm ON sm.sitdown_id = s.id \
         JOIN LATERAL (SELECT sender_player_id, sent_at FROM chat_message WHERE sitdown_id = s.id \
                       AND kind <> 'system' ORDER BY sent_at DESC, id DESC LIMIT 1) m ON true \
         WHERE s.game_id = $1 AND s.ended_at IS NULL AND sm.status = 'joined' AND sm.player_id = ANY($2) \
           AND m.sender_player_id <> ALL($2) \
         UNION ALL \
         SELECT 'crew_invite', ci.to_player_id, ci.from_player_id, ci.id, ci.at \
         FROM crew_invite ci JOIN crew c ON c.id = ci.crew_id \
         WHERE c.game_id = $1 AND ci.status = 'pending' AND ci.to_player_id = ANY($2)",
    )
    .bind(game_id)
    .bind(bots)
    .fetch_all(conn)
    .await?)
}
