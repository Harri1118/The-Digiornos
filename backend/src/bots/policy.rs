//! What a bot does on its turn: pure functions of what it sees, with the randomness injected
//! (`Rng`, like `rules::Rng`), so tests script the rolls. The rules themselves aren't here: the
//! loop (`play.rs`) carries every move out through the same game functions humans call, which
//! refuse anything illegal. The policy only tries to pick moves the rules allow and that help.
//!
//! In order: in debt → raise cash (burn, else sell); answer live auctions (bid up to about the
//! worth while cash allows, else pass so they close early); burn once the insurance wait is over
//! (never into foreclosure risk); trade (sell when cash is low, buy an affordable listing, sell a
//! holding for its markup); invest spare cash (repair a burnt property first). Cash below a buffer
//! for the coming tax and upkeep is never spent. Bots never flip, transfer or start auctions.

use chrono::{DateTime, Duration, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::entities::game::player::Player;
use crate::entities::game::property::{BURNT, Property};
use crate::game::rules::{self, FORECLOSURE_FROM_BURN, INVEST_STEP};

/// A number in [0, 1), like `rand::random::<f64>()`.
pub type Rng<'a> = &'a mut (dyn FnMut() -> f64 + Send);

/// How well a bot plays: it tunes its pace and thresholds (`Style`), not the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "easy" => Some(Self::Easy),
            "normal" => Some(Self::Normal),
            "hard" => Some(Self::Hard),
            _ => None,
        }
    }

    pub fn style(self) -> &'static Style {
        match self {
            Self::Easy => &EASY,
            Self::Normal => &NORMAL,
            Self::Hard => &HARD,
        }
    }
}

/// A difficulty's numbers. Chances are per turn.
#[derive(Debug)]
pub struct Style {
    /// Seconds between two moves, picked at random in this range each time.
    pub pace_secs: (f64, f64),
    /// Cash kept back: this many in-game hours of tax + upkeep on what it owns, at least `min_buffer`.
    pub buffer_hours: f64,
    pub min_buffer: i64,
    /// Never buys more than this many properties.
    pub max_properties: usize,
    /// Which affordable listing it buys.
    pub buys: Buys,
    pub buy_chance: f64,
    /// Sells a property held at least `sell_after_hours` in-game hours, at this chance.
    pub sell_chance: f64,
    pub sell_after_hours: f64,
    pub burn_chance: f64,
    /// Invests when cash after the step is at least `invest_comfort` buffers.
    pub invest_chance: f64,
    pub invest_comfort: f64,
    /// Bids up to this times the property's worth, at this chance (else passes).
    pub bid_up_to: f64,
    pub bid_chance: f64,
}

pub const EASY: Style = Style {
    pace_secs: (11.0, 15.0),
    buffer_hours: 3.0,
    min_buffer: 15_000,
    max_properties: 3,
    buys: Buys::Cheapest,
    buy_chance: 0.35,
    sell_chance: 0.15,
    sell_after_hours: 3.0,
    burn_chance: 0.15,
    invest_chance: 0.1,
    invest_comfort: 4.0,
    bid_up_to: 0.8,
    bid_chance: 0.3,
};
pub const NORMAL: Style = Style {
    pace_secs: (7.0, 11.0),
    buffer_hours: 2.0,
    min_buffer: 8_000,
    max_properties: 5,
    buys: Buys::OneOfThreeCheapest,
    buy_chance: 0.6,
    sell_chance: 0.3,
    sell_after_hours: 2.0,
    burn_chance: 0.5,
    invest_chance: 0.25,
    invest_comfort: 3.0,
    bid_up_to: 1.0,
    bid_chance: 0.6,
};
pub const HARD: Style = Style {
    pace_secs: (5.0, 8.0),
    buffer_hours: 1.5,
    min_buffer: 5_000,
    max_properties: 8,
    buys: Buys::Dearest,
    buy_chance: 0.9,
    sell_chance: 0.5,
    sell_after_hours: 1.5,
    burn_chance: 0.9,
    invest_chance: 0.4,
    invest_comfort: 2.0,
    bid_up_to: 1.15,
    bid_chance: 0.9,
};

/// Which affordable listing a bot buys: easy the cheapest, normal one of the three cheapest, hard
/// the dearest it can afford (more worth: more income, and more markup when it sells).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buys {
    Cheapest,
    OneOfThreeCheapest,
    Dearest,
}

/// Bids go up in steps of this much (the first one above the current high bid).
pub const BID_STEP: i64 = 500;
/// A holding is worth selling for its markup when the sale pays at least this share over its worth
/// (investments are paid back at 1x, so a heavily invested one isn't).
pub const MIN_SALE_GAIN: f64 = 0.15;

/// A live auction, as the loop loads it (one query per game).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LiveAuction {
    pub id: Uuid,
    pub bbl: i64,
    pub seller_player_id: Uuid,
    pub opening_price: i64,
    pub ends_at: DateTime<Utc>,
    pub high_bidder: Option<Uuid>,
    pub high_amount: Option<i64>,
    pub passed: Vec<Uuid>,
}

/// What a bot sees on its turn.
pub struct Seen<'a> {
    pub now: DateTime<Utc>,
    pub seconds_per_game_hour: i32,
    pub me: &'a Player,
    /// Every property in the game (with `burnable_at`).
    pub properties: &'a [Property],
    pub auctions: &'a [LiveAuction],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Buy(i64),
    Sell(i64),
    Burn(i64),
    Invest(i64),
    Bid { auction_id: Uuid, amount: i64 },
    Pass(Uuid),
    Wait,
}

/// Seconds until this bot's next move.
pub fn pace(style: &Style, rng: Rng) -> Duration {
    let (lo, hi) = style.pace_secs;
    Duration::milliseconds(((lo + (hi - lo) * rng()) * 1000.0) as i64)
}

/// Cash the bot keeps back for the coming tax and upkeep on `mine`.
pub fn buffer(style: &Style, mine: &[&Property]) -> i64 {
    let bill: i64 = mine
        .iter()
        .map(|p| rules::property_tax(p) + rules::upkeep(p))
        .sum();
    style
        .min_buffer
        .max((bill as f64 * style.buffer_hours) as i64)
}

/// Whether its owner may burn it now without risking foreclosure: the rules' checks (not burnt,
/// no claim yet this ownership, not on auction, the waiting period over) plus that one.
pub fn can_burn(p: &Property, now: DateTime<Utc>, seconds_per_game_hour: i32) -> bool {
    p.health != BURNT
        && !p.insurance_claimed
        && !p.on_auction
        && !p.foreclosed
        && p.burns + 1 < FORECLOSURE_FROM_BURN
        && rules::burnable_at(p, seconds_per_game_hour).is_some_and(|at| at <= now)
}

/// The bot's move this turn.
pub fn decide(seen: &Seen, style: &Style, rng: Rng) -> Move {
    let me = seen.me;
    let now = seen.now;
    if me.out_reason.is_some() {
        return Move::Wait;
    }
    let mine: Vec<&Property> = seen
        .properties
        .iter()
        .filter(|p| p.owner_player_id == Some(me.id) && !p.foreclosed)
        .collect();
    let buffer = buffer(style, &mine);
    let jailed = rules::is_jailed(me);
    let can_trade = me.trade_cooldown_until.is_none_or(|until| until <= now);
    let burnable = mine
        .iter()
        .filter(|p| !jailed && can_burn(p, now, seen.seconds_per_game_hour))
        .max_by_key(|p| (rules::burn_payout(p), p.bbl));
    let sellable: Vec<&Property> = mine.iter().copied().filter(|p| !p.on_auction).collect();

    // In debt: get out before the debt limit puts it out of the game.
    if me.balance < 0 {
        if let Some(p) = burnable {
            return Move::Burn(p.bbl);
        }
        if can_trade && let Some(p) = to_raise(&sellable, -me.balance) {
            return Move::Sell(p.bbl);
        }
        return Move::Wait;
    }

    // Auctions don't wait: answer the one closing first.
    if !jailed && let Some(m) = auction_move(seen, style, buffer, rng) {
        return m;
    }

    if let Some(p) = burnable
        && rng() < style.burn_chance
    {
        return Move::Burn(p.bbl);
    }

    if can_trade {
        // Short of the buffer: sell something (never the last one).
        if me.balance < buffer
            && sellable.len() >= 2
            && let Some(p) = to_raise(&sellable, buffer - me.balance)
        {
            return Move::Sell(p.bbl);
        }
        let spare = me.balance - buffer;
        let mut affordable: Vec<&Property> = seen
            .properties
            .iter()
            .filter(|p| {
                p.owner_player_id.is_none() && !p.foreclosed && !p.on_auction && p.worth <= spare
            })
            .collect();
        affordable.sort_by_key(|p| (p.worth, p.bbl));
        if mine.len() < style.max_properties && !affordable.is_empty() && rng() < style.buy_chance {
            return Move::Buy(pick_listing(&affordable, style, rng).bbl);
        }
        // Cash in a holding's markup.
        let hold = Duration::milliseconds(
            (style.sell_after_hours * f64::from(seen.seconds_per_game_hour) * 1000.0) as i64,
        );
        let ripe = sellable
            .iter()
            .filter(|p| p.acquired_at.is_some_and(|at| at + hold <= now))
            .filter(|p| sale_gain(p) as f64 >= p.worth as f64 * MIN_SALE_GAIN)
            .max_by_key(|p| (sale_gain(p), p.bbl));
        if mine.len() >= 2
            && let Some(p) = ripe
            && rng() < style.sell_chance
        {
            return Move::Sell(p.bbl);
        }
    }

    // Spare cash: repair a burnt property (it earns nothing while burnt), else add to the best one.
    if me.balance - INVEST_STEP >= (buffer as f64 * style.invest_comfort) as i64 {
        let target = sellable
            .iter()
            .filter(|p| p.health == BURNT)
            .min_by_key(|p| p.bbl)
            .or_else(|| sellable.iter().max_by_key(|p| (p.worth, p.bbl)));
        if let Some(p) = target
            && rng() < style.invest_chance
        {
            return Move::Invest(p.bbl);
        }
    }
    Move::Wait
}

/// What a sale pays over the property's worth.
fn sale_gain(p: &Property) -> i64 {
    rules::sell_price(p) - p.worth
}

/// The sale that raises `need`: the cheapest that covers it, else the one paying the most.
fn to_raise<'a>(sellable: &[&'a Property], need: i64) -> Option<&'a Property> {
    let price = |p: &&Property| (rules::sell_price(p), p.bbl);
    sellable
        .iter()
        .copied()
        .filter(|p| rules::sell_price(p) >= need)
        .min_by_key(price)
        .or_else(|| sellable.iter().copied().max_by_key(price))
}

/// Which affordable listing (sorted cheapest first, not empty) to buy.
fn pick_listing<'a>(affordable: &[&'a Property], style: &Style, rng: Rng) -> &'a Property {
    match style.buys {
        Buys::Cheapest => affordable[0],
        Buys::OneOfThreeCheapest => affordable[super::lines::index(affordable.len().min(3), rng)],
        Buys::Dearest => affordable[affordable.len() - 1],
    }
}

/// A bid or a pass on the first auction (closing soonest) this bot may still take part in.
fn auction_move(seen: &Seen, style: &Style, buffer: i64, rng: Rng) -> Option<Move> {
    let me = seen.me.id;
    let auction = seen
        .auctions
        .iter()
        .filter(|a| {
            a.ends_at > seen.now
                && a.seller_player_id != me
                && a.high_bidder != Some(me)
                && !a.passed.contains(&me)
        })
        .min_by_key(|a| (a.ends_at, a.id))?;
    let worth = seen
        .properties
        .iter()
        .find(|p| p.bbl == auction.bbl)
        .map_or(0, |p| p.worth);
    let floor = auction.high_amount.unwrap_or(auction.opening_price);
    let amount = (floor / BID_STEP + 1) * BID_STEP; // the next step above the floor
    let limit = (worth as f64 * style.bid_up_to) as i64;
    if amount <= limit && amount <= seen.me.balance - buffer && rng() < style.bid_chance {
        Some(Move::Bid {
            auction_id: auction.id,
            amount,
        })
    } else {
        // Not bidding: say so, so the auction can close once everyone has passed.
        Some(Move::Pass(auction.id))
    }
}

// ---- chat ----

/// Something waiting for a bot's answer (the loop loads them in one query per game).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Waiting {
    pub kind: String, // dm_request | dm_message | sitdown_invite | sitdown_message | crew_invite
    pub bot_id: Uuid,
    /// The other player (DMs, crew invites; None for sitdowns).
    pub other_id: Option<Uuid>,
    /// The sitdown or crew invite (None for DMs).
    pub ref_id: Option<Uuid>,
    /// When it arrived: answers wait at least `REPLY_DELAY` after it.
    pub at: DateTime<Utc>,
}

/// A bot answers nothing younger than this (it reads like a person typing).
pub const REPLY_DELAY: Duration = Duration::seconds(3);
/// Seconds between two chat moves (more than the 5 s message pace).
pub const CHAT_PACE_SECS: (f64, f64) = (6.0, 12.0);
pub const ACCEPT_DM: f64 = 0.6;
pub const ACCEPT_SITDOWN: f64 = 0.5;
pub const ACCEPT_CREW: f64 = 0.5;
/// The chance a bot says hello once (a DM request to a player who isn't a bot).
pub const GREET: f64 = 0.35;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chat {
    AnswerDm { from: Uuid, accept: bool },
    Dm { to: Uuid, text: &'static str },
    AnswerSitdown { id: Uuid, accept: bool },
    Sitdown { id: Uuid, text: &'static str },
    AnswerCrew { id: Uuid, accept: bool },
    Greet { to: Uuid, pitch: &'static str },
    Nothing,
}

/// The bot's chat move: an answer to the oldest thing waiting (at least `REPLY_DELAY` old), else,
/// if it hasn't yet (`greet_to` is Some: the players it could greet), maybe one hello.
pub fn chat(waiting: &[&Waiting], greet_to: Option<&[Uuid]>, now: DateTime<Utc>, rng: Rng) -> Chat {
    use super::lines::{DM_REPLIES, PITCHES, SITDOWN_REPLIES, index, pick};
    let due = waiting
        .iter()
        .filter(|w| w.at + REPLY_DELAY <= now)
        .min_by_key(|w| w.at);
    if let Some(w) = due {
        let roll = rng();
        return match (w.kind.as_str(), w.other_id, w.ref_id) {
            ("dm_request", Some(from), _) => Chat::AnswerDm {
                from,
                accept: roll < ACCEPT_DM,
            },
            ("dm_message", Some(to), _) => Chat::Dm {
                to,
                text: pick(&DM_REPLIES, rng),
            },
            ("sitdown_invite", _, Some(id)) => Chat::AnswerSitdown {
                id,
                accept: roll < ACCEPT_SITDOWN,
            },
            ("sitdown_message", _, Some(id)) => Chat::Sitdown {
                id,
                text: pick(&SITDOWN_REPLIES, rng),
            },
            ("crew_invite", _, Some(id)) => Chat::AnswerCrew {
                id,
                accept: roll < ACCEPT_CREW,
            },
            _ => Chat::Nothing,
        };
    }
    match greet_to {
        Some(players) if !players.is_empty() && rng() < GREET => Chat::Greet {
            to: players[index(players.len(), rng)],
            pitch: pick(&PITCHES, rng),
        },
        _ => Chat::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::game::property::{ENHANCED, INTACT};

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + secs, 0).unwrap()
    }

    /// Rolls from a script, in order (panics if the policy rolls more than expected).
    fn script(rolls: &[f64]) -> impl FnMut() -> f64 + Send + '_ {
        let mut rolls = rolls.iter().copied();
        move || rolls.next().expect("an unexpected roll")
    }

    const ALWAYS: f64 = 0.0; // passes every chance
    const NEVER: f64 = 0.999; // fails every chance

    fn me(balance: i64) -> Player {
        Player {
            id: Uuid::from_u128(1),
            game_id: Uuid::nil(),
            account_id: Uuid::from_u128(100),
            name: "Joey Meatballs".into(),
            avatar: Some("pizza".into()),
            character: None,
            role: "made_man".into(),
            status: "active".into(),
            balance,
            foreclosures: 0,
            trade_cooldown_until: None,
            in_debt_since: None,
            out_reason: None,
            crew_id: None,
            joined_at: at(0),
        }
    }

    fn prop(bbl: i64, owner: Option<u128>, worth: i64) -> Property {
        Property {
            game_id: Uuid::nil(),
            bbl,
            owner_player_id: owner.map(Uuid::from_u128),
            worth,
            health: INTACT.into(),
            listed_at: None,
            vested: 0,
            uninsured: 0,
            apy: 0.0,
            burns: 0,
            foreclosed: false,
            on_auction: false,
            acquired_at: owner.map(|_| at(0)),
            insurance_claimed: false,
            burnable_at: None,
        }
    }

    fn decide_at(
        now: i64,
        me: &Player,
        props: &[Property],
        auctions: &[LiveAuction],
        style: &Style,
        rolls: &[f64],
    ) -> Move {
        let seen = Seen {
            now: at(now),
            seconds_per_game_hour: 120,
            me,
            properties: props,
            auctions,
        };
        decide(&seen, style, &mut script(rolls))
    }

    #[test]
    fn it_never_burns_before_the_insurance_wait() {
        // Held since 0; the wait is 2 game hours = 240 s. A 10k house, nothing else to do.
        let props = [prop(1, Some(1), 10_000)];
        let me = me(0);
        // At 239 s: nothing to burn; cash 0 < buffer and one property → nothing to sell or buy.
        assert_eq!(decide_at(239, &me, &props, &[], &HARD, &[]), Move::Wait);
        assert_eq!(
            decide_at(240, &me, &props, &[], &HARD, &[ALWAYS]),
            Move::Burn(1)
        );
    }

    #[test]
    fn it_never_burns_twice_per_ownership_nor_into_foreclosure_risk() {
        let me = me(0);
        let claimed = Property {
            insurance_claimed: true,
            ..prop(1, Some(1), 10_000)
        };
        assert_eq!(
            decide_at(1000, &me, &[claimed], &[], &HARD, &[]),
            Move::Wait
        );
        let risky = Property {
            burns: FORECLOSURE_FROM_BURN - 1,
            ..prop(1, Some(1), 10_000)
        };
        assert_eq!(decide_at(1000, &me, &[risky], &[], &HARD, &[]), Move::Wait);
        let burnt = Property {
            health: BURNT.into(),
            ..prop(1, Some(1), 10_000)
        };
        assert_eq!(decide_at(1000, &me, &[burnt], &[], &HARD, &[]), Move::Wait);
        // In jail: no burning at all.
        let jailed = Player {
            status: "jailed".into(),
            ..me.clone()
        };
        let p = [prop(1, Some(1), 10_000)];
        assert_eq!(decide_at(1000, &jailed, &p, &[], &HARD, &[]), Move::Wait);
    }

    #[test]
    fn in_debt_it_burns_first_then_sells_and_respects_the_cooldown() {
        let props = [prop(1, Some(1), 10_000), prop(2, Some(1), 30_000)];
        // Burnable: the biggest payout, no roll needed.
        assert_eq!(
            decide_at(300, &me(-5_000), &props, &[], &EASY, &[]),
            Move::Burn(2)
        );
        // Not burnable yet: sells the cheapest sale that covers the debt (10k sells for 13k).
        assert_eq!(
            decide_at(100, &me(-5_000), &props, &[], &EASY, &[]),
            Move::Sell(1)
        );
        // A debt nothing covers: the biggest sale.
        assert_eq!(
            decide_at(100, &me(-50_000), &props, &[], &EASY, &[]),
            Move::Sell(2)
        );
        // Under the trade cooldown: it waits (no buy, no sell).
        let cooling = Player {
            trade_cooldown_until: Some(at(150)),
            ..me(-5_000)
        };
        assert_eq!(
            decide_at(100, &cooling, &props, &[], &EASY, &[]),
            Move::Wait
        );
    }

    #[test]
    fn it_buys_what_it_can_afford_above_its_buffer() {
        let props = [
            prop(1, Some(1), 10_000),
            prop(5, None, 50_000),
            prop(6, None, 20_000),
            prop(7, None, 30_000),
            prop(8, None, 96_000), // too dear: cash − buffer is below it
            Property {
                foreclosed: true,
                ..prop(9, None, 1_000)
            },
        ];
        let rich = me(100_000);
        assert_eq!(
            decide_at(10, &rich, &props, &[], &EASY, &[ALWAYS]),
            Move::Buy(6)
        );
        assert_eq!(
            decide_at(10, &rich, &props, &[], &HARD, &[ALWAYS]),
            Move::Buy(5)
        );
        // Normal: one of the three cheapest (the roll picks the third).
        assert_eq!(
            decide_at(10, &rich, &props, &[], &NORMAL, &[ALWAYS, 0.9]),
            Move::Buy(5)
        );
        // Under the cooldown: no buy (the invest roll fails).
        let cooling = Player {
            trade_cooldown_until: Some(at(11)),
            ..rich.clone()
        };
        assert_eq!(
            decide_at(10, &cooling, &props, &[], &EASY, &[NEVER]),
            Move::Wait
        );
        // Full (easy holds at most 3): no buy; nothing ripe to sell; invest roll fails.
        let full = [
            prop(1, Some(1), 10_000),
            prop(2, Some(1), 10_000),
            prop(3, Some(1), 10_000),
            prop(6, None, 20_000),
        ];
        assert_eq!(
            decide_at(10, &rich, &full, &[], &EASY, &[NEVER]),
            Move::Wait
        );
    }

    #[test]
    fn low_on_cash_it_sells_but_keeps_its_last_property() {
        let two = [prop(1, Some(1), 10_000), prop(2, Some(1), 4_000)];
        // Buffer 8k (normal): cash 5k → sells the cheapest sale covering 3k (4k sells for 5.2k).
        assert_eq!(
            decide_at(10, &me(5_000), &two, &[], &NORMAL, &[]),
            Move::Sell(2)
        );
        let one = [prop(1, Some(1), 10_000)];
        assert_eq!(
            decide_at(10, &me(5_000), &one, &[], &NORMAL, &[]),
            Move::Wait
        );
    }

    #[test]
    fn it_sells_a_ripe_holding_for_its_markup() {
        let props = [prop(1, Some(1), 10_000), prop(2, Some(1), 40_000)];
        // Normal sells after 2 game hours (240 s): not at 200, yes at 240 (buy roll fails first).
        assert_eq!(
            decide_at(200, &me(20_000), &props, &[], &NORMAL, &[NEVER, NEVER]),
            Move::Wait
        );
        assert_eq!(
            // (burnable now: the burn roll fails, then the sell roll passes)
            decide_at(240, &me(20_000), &props, &[], &NORMAL, &[NEVER, ALWAYS]),
            Move::Sell(2)
        );
        // Mostly invested: its sale gain is too small to bother.
        let invested = [
            prop(1, Some(1), 10_000),
            Property {
                uninsured: 38_000,
                health: ENHANCED.into(),
                ..prop(2, Some(1), 40_000)
            },
        ];
        assert_eq!(
            decide_at(240, &me(20_000), &invested, &[], &NORMAL, &[NEVER, ALWAYS]),
            Move::Sell(1)
        );
    }

    #[test]
    fn it_invests_spare_cash_and_repairs_burnt_first() {
        let props = [
            prop(1, Some(1), 40_000),
            Property {
                health: BURNT.into(),
                insurance_claimed: true,
                ..prop(2, Some(1), 2_500)
            },
        ];
        let rich = Player {
            trade_cooldown_until: Some(at(100)),
            ..me(100_000)
        };
        assert_eq!(
            decide_at(10, &rich, &props, &[], &NORMAL, &[ALWAYS]),
            Move::Invest(2)
        );
        let props = [prop(1, Some(1), 40_000), prop(2, Some(1), 2_500)];
        assert_eq!(
            decide_at(10, &rich, &props, &[], &NORMAL, &[ALWAYS]),
            Move::Invest(1)
        );
        // Not comfortable: 20k − 5k is under 3 × the 8k buffer.
        let poor = Player {
            trade_cooldown_until: Some(at(100)),
            ..me(20_000)
        };
        assert_eq!(decide_at(10, &poor, &props, &[], &NORMAL, &[]), Move::Wait);
    }

    fn auction(id: u128, bbl: i64, high: Option<(u128, i64)>) -> LiveAuction {
        LiveAuction {
            id: Uuid::from_u128(id),
            bbl,
            seller_player_id: Uuid::from_u128(2),
            opening_price: 10_000,
            ends_at: at(60),
            high_bidder: high.map(|(p, _)| Uuid::from_u128(p)),
            high_amount: high.map(|(_, a)| a),
            passed: vec![],
        }
    }

    #[test]
    fn it_bids_up_to_about_the_worth_else_passes() {
        let props = [prop(1, Some(1), 10_000), prop(7, Some(2), 20_000)];
        let rich = me(100_000);
        // Opening 10k: the next step is 10.5k.
        assert_eq!(
            decide_at(
                10,
                &rich,
                &props,
                &[auction(50, 7, None)],
                &NORMAL,
                &[ALWAYS]
            ),
            Move::Bid {
                auction_id: Uuid::from_u128(50),
                amount: 10_500
            }
        );
        // Outbid at 19.9k: 20k is the worth, normal goes up to 1.0x.
        let a = auction(50, 7, Some((3, 19_900)));
        assert_eq!(
            decide_at(10, &rich, &props, &[a], &NORMAL, &[ALWAYS]),
            Move::Bid {
                auction_id: Uuid::from_u128(50),
                amount: 20_000
            }
        );
        // At 20k, normal passes; hard (1.15x) bids on.
        let a = auction(50, 7, Some((3, 20_000)));
        assert_eq!(
            decide_at(10, &rich, &props, std::slice::from_ref(&a), &NORMAL, &[]),
            Move::Pass(Uuid::from_u128(50))
        );
        assert_eq!(
            decide_at(10, &rich, &props, &[a], &HARD, &[ALWAYS]),
            Move::Bid {
                auction_id: Uuid::from_u128(50),
                amount: 20_500
            }
        );
        // A failed bid roll is a pass; so is a bid its cash (above the buffer) can't cover.
        assert_eq!(
            decide_at(
                10,
                &rich,
                &props,
                &[auction(50, 7, None)],
                &NORMAL,
                &[NEVER]
            ),
            Move::Pass(Uuid::from_u128(50))
        );
        assert_eq!(
            decide_at(
                10,
                &me(12_000),
                &props,
                &[auction(50, 7, None)],
                &NORMAL,
                &[]
            ),
            Move::Pass(Uuid::from_u128(50))
        );
    }

    #[test]
    fn it_leaves_alone_auctions_it_cant_take_part_in() {
        let props = [prop(1, Some(1), 10_000), prop(7, Some(1), 20_000)];
        let cooling = Player {
            trade_cooldown_until: Some(at(100)),
            ..me(10_000)
        };
        let mine = LiveAuction {
            seller_player_id: Uuid::from_u128(1),
            ..auction(50, 7, None)
        };
        let leading = auction(51, 7, Some((1, 12_000)));
        let passed = LiveAuction {
            passed: vec![Uuid::from_u128(1)],
            ..auction(52, 7, None)
        };
        let over = LiveAuction {
            ends_at: at(5),
            ..auction(53, 7, None)
        };
        assert_eq!(
            decide_at(
                10,
                &cooling,
                &props,
                &[mine, leading, passed, over],
                &NORMAL,
                &[]
            ),
            Move::Wait
        );
    }

    #[test]
    fn it_never_acts_once_out() {
        let out = Player {
            out_reason: Some("debt".into()),
            ..me(-1)
        };
        assert_eq!(
            decide_at(1000, &out, &[prop(1, Some(1), 10_000)], &[], &HARD, &[]),
            Move::Wait
        );
    }

    #[test]
    fn the_pace_is_jittered_inside_the_difficulty_range() {
        assert_eq!(pace(&EASY, &mut || 0.0), Duration::seconds(11));
        assert_eq!(pace(&HARD, &mut || 0.5), Duration::milliseconds(6_500));
        assert!(pace(&NORMAL, &mut || 0.999) < Duration::seconds(11));
    }

    fn waiting(kind: &str, other: Option<u128>, r: Option<u128>, secs: i64) -> Waiting {
        Waiting {
            kind: kind.into(),
            bot_id: Uuid::from_u128(1),
            other_id: other.map(Uuid::from_u128),
            ref_id: r.map(Uuid::from_u128),
            at: at(secs),
        }
    }

    #[test]
    fn chat_answers_the_oldest_after_a_delay() {
        let request = waiting("dm_request", Some(5), None, 10);
        let message = waiting("dm_message", Some(6), None, 11);
        let items = [&request, &message];
        // Too fresh: nothing (and no greeting offered).
        assert_eq!(chat(&items, None, at(12), &mut script(&[])), Chat::Nothing);
        assert_eq!(
            chat(&items, None, at(13), &mut script(&[ALWAYS])),
            Chat::AnswerDm {
                from: Uuid::from_u128(5),
                accept: true
            }
        );
        assert_eq!(
            chat(&items, None, at(13), &mut script(&[NEVER])),
            Chat::AnswerDm {
                from: Uuid::from_u128(5),
                accept: false
            }
        );
        assert_eq!(
            chat(&[&message], None, at(20), &mut script(&[ALWAYS, 0.0])),
            Chat::Dm {
                to: Uuid::from_u128(6),
                text: super::super::lines::DM_REPLIES[0]
            }
        );
        let invite = waiting("sitdown_invite", None, Some(9), 0);
        assert_eq!(
            chat(&[&invite], None, at(20), &mut script(&[NEVER])),
            Chat::AnswerSitdown {
                id: Uuid::from_u128(9),
                accept: false
            }
        );
        let crew = waiting("crew_invite", Some(4), Some(8), 0);
        assert_eq!(
            chat(&[&crew], None, at(20), &mut script(&[ALWAYS])),
            Chat::AnswerCrew {
                id: Uuid::from_u128(8),
                accept: true
            }
        );
    }

    #[test]
    fn chat_greets_at_most_when_offered() {
        let to = [Uuid::from_u128(7)];
        assert_eq!(
            chat(&[], Some(&to), at(0), &mut script(&[ALWAYS, 0.0, 0.0])),
            Chat::Greet {
                to: to[0],
                pitch: super::super::lines::PITCHES[0]
            }
        );
        assert_eq!(
            chat(&[], Some(&to), at(0), &mut script(&[NEVER])),
            Chat::Nothing
        );
        assert_eq!(chat(&[], Some(&[]), at(0), &mut script(&[])), Chat::Nothing);
        assert_eq!(chat(&[], None, at(0), &mut script(&[])), Chat::Nothing);
    }
}
