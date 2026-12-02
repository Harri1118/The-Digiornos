//! The game's rules, ported from webapp/src/game/rules.ts (the spec: same numbers, same messages).
//! Pure functions: each takes the acting player and the property and returns their next state
//! (plus the money moved and the news), or the reason it's refused. The caller does the I/O.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::entities::game::player::{JAILED, Player};
use crate::entities::game::property::{BURNT, ENHANCED, INTACT, Property};

// TODO: the 10% "close by" discount (NEARBY_DISCOUNT) needs player locations, which the server doesn't have yet.
pub const SELL_MARKUP: f64 = 1.3; // selling pays 30% over the property's worth (not over what investing added since the last burn)
pub const BURN_MARKUP: f64 = 1.2; // burning pays 20% over its insured worth (not what investing added since the last burn)
pub const BURNT_WORTH: f64 = 0.25; // a burnt property is worth 25% of what it was
pub const FORECLOSURE_FROM_BURN: i32 = 4; // from a property's 4th burn on...
pub const FORECLOSURE_CHANCE: f64 = 0.5; // ...each burn has a 50% chance of foreclosure (no payout)
pub const JAIL_FROM_FORECLOSURE: i32 = 5; // from a player's 5th foreclosure on...
pub const JAIL_BASE_CHANCE: f64 = 0.5; // ...each one has a 50% chance of jail,
pub const JAIL_CHANCE_STEP: f64 = 0.15; // +15% per foreclosure after that (65%, 80%, 95%, 100%)
pub const INVEST_STEP: i64 = 5000; // Invest spends this much at a time...
pub const INVEST_RETURN: f64 = 1.25; // ...and each $1 adds $1.25 to the property's worth
/// Insurance waiting period: an owner can't burn a property until they've held it this many
/// in-game hours (seconds_per_game_hour each: 4 real minutes at the default 120 s). Buying a listing
/// and burning it at once paid +~85% of the price every 3-minute buy cooldown.
pub const BURN_WAIT_GAME_HOURS: i32 = 2;

pub const JAIL_MESSAGE: &str = "You're in jail: you can only buy, invest and sell.";

// ---- economy: auctions, penalties, start rules (tasks/contracts/economy.md explains the numbers) ----

/// An auction runs this long from its start (as in the webapp's auction window).
pub const AUCTION_SECONDS: i64 = 60;
/// Property tax: this share of each property's worth, every in-game hour.
pub const TAX_RATE_PER_HOUR: f64 = 0.02;
/// Upkeep per property per in-game hour: a base, plus this much per burn the building has had...
pub const UPKEEP_BASE: i64 = 50;
pub const UPKEEP_PER_BURN: i64 = 150;
/// ...times this while it sits burnt (Disrepair).
pub const DISREPAIR_UPKEEP_MULTIPLIER: i64 = 2;
/// Income: every this-many REAL seconds after the start (not game hours), each player still in the game...
pub const INCOME_INTERVAL: Duration = Duration::seconds(30);
/// ...is paid this share of the worth of every property they own (burnt ones earn nothing until repaired).
pub const INCOME_RATE: f64 = 0.01;
/// After a restart, at most this many missed income ticks are paid; older ones are skipped.
pub const INCOME_MAX_CATCH_UP: i32 = 3;
/// A game can't start with fewer players than this (agents count).
pub const MIN_PLAYERS_TO_START: i64 = 2;
/// Dev games (no time limit): in debt for longer than this, in a row, and you're out.
pub const DEV_DEBT_LIMIT: Duration = Duration::minutes(10);

/// In debt (balance < $0) for longer than this, in a row, and you're out: a third of the game's
/// length (10 min → 3 min 20 s, 15 → 5 min, 20 → 6 min 40 s, 30 → 10 min), so debt can bite in
/// every game. Dev games have no length and get `DEV_DEBT_LIMIT`. The one place the limit comes from.
pub fn debt_limit(duration_minutes: Option<i32>) -> Duration {
    match duration_minutes {
        Some(minutes) => Duration::seconds(i64::from(minutes) * 60 / 3),
        None => DEV_DEBT_LIMIT,
    }
}

/// A limit as players read it: "10 minutes", "3 minutes 20 seconds".
pub fn duration_text(d: Duration) -> String {
    let unit = |n: i64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let (minutes, seconds) = (d.num_seconds() / 60, d.num_seconds() % 60);
    match (minutes, seconds) {
        (0, s) => unit(s, "second"),
        (m, 0) => unit(m, "minute"),
        (m, s) => format!("{} {}", unit(m, "minute"), unit(s, "second")),
    }
}

/// One hour of property tax on this property.
pub fn property_tax(p: &Property) -> i64 {
    js_round(p.worth as f64 * TAX_RATE_PER_HOUR)
}

/// One hour of upkeep on this property: grows with its burns, doubled while it's burnt.
pub fn upkeep(p: &Property) -> i64 {
    let base = UPKEEP_BASE + UPKEEP_PER_BURN * i64::from(p.burns);
    if p.health == BURNT {
        base * DISREPAIR_UPKEEP_MULTIPLIER
    } else {
        base
    }
}

/// Whether a property earns income: a burnt one doesn't, until it's repaired.
pub fn earns_income(p: &Property) -> bool {
    p.health != BURNT
}

/// One income payout for properties worth `worth` in total (only those that earn income).
pub fn income(worth: i64) -> i64 {
    js_round(worth as f64 * INCOME_RATE)
}

/// Putting your property up for auction (rules.ts startAuction): yours, not foreclosed, not already
/// on auction, and you're not in jail.
pub fn start_auction(me: &Player, p: &Property, address: &str) -> Result<(), String> {
    owned_by_me_not_auctioned(me, p, address)?;
    if is_jailed(me) {
        return Err(JAIL_MESSAGE.into());
    }
    Ok(())
}

/// A number in [0, 1), like Math.random. Tests pass scripted rolls to make the odds predictable.
pub type Rng<'a> = &'a mut dyn FnMut() -> f64;

pub struct News {
    pub kind: &'static str, // a news_item.kind
    pub text: String,
}

/// What an action did: the new player and property, the money moved, the news to post.
pub struct Outcome {
    pub player: Player,
    pub property: Property,
    pub cash: Option<(i64, &'static str)>, // signed amount + ledger_entry.reason
    pub news: Vec<News>,
    pub message: String,
}

pub type RuleResult = Result<Outcome, String>;

/// The markup isn't paid on the worth investments added since the last burn (`uninsured`): that's
/// paid back at 1.0x. Otherwise investing $5,000 (+$6,250 worth) and selling would pay $8,125.
pub fn sell_price(p: &Property) -> i64 {
    p.worth + js_round((SELL_MARKUP - 1.0) * (p.worth - p.uninsured).max(0) as f64)
}
/// Insurance pays on the worth investments haven't added since the last burn: otherwise investing
/// $5,000 (+$6,250 worth) and burning would pay $10,000, doubling your money every cycle.
pub fn burn_payout(p: &Property) -> i64 {
    js_round((p.worth - p.uninsured).max(0) as f64 * BURN_MARKUP)
}
/// When the current owner may burn it: `BURN_WAIT_GAME_HOURS` after they got it (None: no owner).
pub fn burnable_at(p: &Property, seconds_per_game_hour: i32) -> Option<DateTime<Utc>> {
    let wait = i64::from(seconds_per_game_hour) * i64::from(BURN_WAIT_GAME_HOURS);
    p.acquired_at.map(|at| at + Duration::seconds(wait))
}
/// The property as clients see it: with `burnable_at` filled in.
pub fn with_burnable_at(p: Property, seconds_per_game_hour: i32) -> Property {
    Property {
        burnable_at: burnable_at(&p, seconds_per_game_hour),
        ..p
    }
}
/// Why its owner can't burn it again: one insurance claim per ownership (the webapp's
/// insuranceClaimedError says the same).
pub fn claimed_message(address: &str) -> String {
    format!(
        "You already claimed the insurance on {address}: it can't be burnt again while you own it."
    )
}
/// Chance that burning this property (again) makes the bank foreclose on it.
pub fn foreclosure_chance(p: &Property) -> f64 {
    if p.burns + 1 >= FORECLOSURE_FROM_BURN {
        FORECLOSURE_CHANCE
    } else {
        0.0
    }
}
/// Chance of jail for a player who now has `foreclosures` foreclosures.
pub fn jail_chance(foreclosures: i32) -> f64 {
    if foreclosures < JAIL_FROM_FORECLOSURE {
        return 0.0;
    }
    (JAIL_BASE_CHANCE + JAIL_CHANCE_STEP * f64::from(foreclosures - JAIL_FROM_FORECLOSURE)).min(1.0)
}

pub fn is_jailed(player: &Player) -> bool {
    player.status == JAILED
}

/// Math.round for the positive amounts the game deals in (half rounds up), so the
/// results match the webapp's to the dollar.
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// $25,000 (en-US, no cents), as the webapp shows money.
pub fn usd(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if n < 0 { "-" } else { "" })
}

// ---- the checks shared by every action on a property you own ----

fn owned_by_me(me: &Player, p: &Property, address: &str) -> Result<(), String> {
    if p.foreclosed {
        return Err(format!(
            "{address} was foreclosed: it's off the market for good."
        ));
    }
    if p.owner_player_id != Some(me.id) {
        return Err(format!("You don't own {address}."));
    }
    Ok(())
}

// Same, for actions that would change hands or value under a running auction (sell, burn, transfer).
fn owned_by_me_not_auctioned(me: &Player, p: &Property, address: &str) -> Result<(), String> {
    owned_by_me(me, p, address)?;
    if p.on_auction {
        return Err(format!("{address} is up for auction until it closes."));
    }
    Ok(())
}

// ---- actions (all by `me`) ----

pub fn buy(me: &Player, p: &Property, address: &str) -> RuleResult {
    if p.foreclosed {
        return Err(format!(
            "{address} was foreclosed: it's off the market for good."
        ));
    }
    if p.owner_player_id == Some(me.id) {
        return Err(format!("You already own {address}."));
    }
    if p.owner_player_id.is_some() {
        return Err(format!("{address} isn't on the market."));
    }
    let price = p.worth;
    if me.balance < price {
        return Err(format!("Not enough money: {address} costs {}.", usd(price)));
    }
    Ok(Outcome {
        player: Player {
            balance: me.balance - price,
            ..me.clone()
        },
        property: Property {
            owner_player_id: Some(me.id),
            ..p.clone()
        },
        cash: Some((-price, "buy")),
        news: vec![News {
            kind: "sale",
            text: format!("{} bought {address} for {}.", me.name, usd(price)),
        }],
        message: format!("Bought {address} for {}.", usd(price)),
    })
}

pub fn sell(me: &Player, p: &Property, address: &str) -> RuleResult {
    owned_by_me_not_auctioned(me, p, address)?;
    let price = sell_price(p);
    Ok(Outcome {
        player: Player {
            balance: me.balance + price,
            ..me.clone()
        },
        property: Property {
            owner_player_id: None,
            ..p.clone()
        },
        cash: Some((price, "sell")),
        news: vec![News {
            kind: "sale",
            text: format!("{} sold {address} for {}.", me.name, usd(price)),
        }],
        message: format!("Sold {address} for {}.", usd(price)),
    })
}

/// `seconds_per_game_hour` is the game's: the insurance waiting period is counted in game hours.
pub fn burn(
    me: &Player,
    p: &Property,
    address: &str,
    now: DateTime<Utc>,
    seconds_per_game_hour: i32,
    rng: Rng,
) -> RuleResult {
    owned_by_me_not_auctioned(me, p, address)?;
    if is_jailed(me) {
        return Err(JAIL_MESSAGE.into());
    }
    // Before "already burnt": that one says "invest to repair it first", which wouldn't help here.
    if p.insurance_claimed {
        return Err(claimed_message(address));
    }
    if p.health == BURNT {
        return Err(format!(
            "{address} is already burnt: invest to repair it first."
        ));
    }
    if let Some(at) = burnable_at(p, seconds_per_game_hour).filter(|at| *at > now) {
        // Real time left, rounded up, as m:ss (the webapp's burnWaitError says the same).
        let secs = ((at - now).num_microseconds().unwrap_or(i64::MAX) + 999_999) / 1_000_000;
        return Err(format!(
            "Insurance waiting period: you can burn {address} in {}:{:02} (owners must hold a property {BURN_WAIT_GAME_HOURS} in-game hours first).",
            secs / 60,
            secs % 60
        ));
    }
    let burns = p.burns + 1;

    if rng() < foreclosure_chance(p) {
        // The bank seizes it: no payout, no owner, and off the market for good.
        let foreclosures = me.foreclosures + 1;
        let mut player = Player {
            foreclosures,
            ..me.clone()
        };
        let mut news = vec![News {
            kind: "foreclosure",
            text: format!(
                "The bank foreclosed on {address} after {} burned it {burns} times.",
                me.name
            ),
        }];
        let mut message = format!(
            "The bank foreclosed on {address}: no insurance payout, and it's off the market for good."
        );
        if rng() < jail_chance(foreclosures) {
            player.status = JAILED.into();
            news.push(News {
                kind: "jail",
                text: format!(
                    "{} went to jail after {foreclosures} foreclosures.",
                    me.name
                ),
            });
            message += " You're going to jail.";
        }
        let property = Property {
            owner_player_id: None,
            foreclosed: true,
            burns,
            health: BURNT.into(),
            uninsured: 0,
            insurance_claimed: true, // no owner now: game::act clears it with the owner
            ..p.clone()
        };
        return Ok(Outcome {
            player,
            property,
            cash: None,
            news,
            message,
        });
    }

    let payout = burn_payout(p);
    Ok(Outcome {
        player: Player {
            balance: me.balance + payout,
            ..me.clone()
        },
        property: Property {
            burns,
            health: BURNT.into(),
            worth: js_round(p.worth as f64 * BURNT_WORTH),
            uninsured: 0,
            insurance_claimed: true,
            ..p.clone()
        },
        cash: Some((payout, "burn_payout")),
        news: vec![News {
            kind: "burn",
            text: format!(
                "{} burned {address} and collected {} in insurance.",
                me.name,
                usd(payout)
            ),
        }],
        message: format!(
            "Burned {address} and collected {} in insurance.",
            usd(payout)
        ),
    })
}

/// Repairs a burnt property (back to Intact) and raises its worth; Enhanced once vested >= half its worth.
/// Like the webapp, investing posts no news (it's private bookkeeping).
pub fn invest(me: &Player, p: &Property, address: &str) -> RuleResult {
    owned_by_me_not_auctioned(me, p, address)?;
    if me.balance < INVEST_STEP {
        return Err(format!(
            "Not enough money: investing costs {}.",
            usd(INVEST_STEP)
        ));
    }
    let vested = p.vested + INVEST_STEP;
    let added = js_round(INVEST_STEP as f64 * INVEST_RETURN);
    let worth = p.worth + added;
    let health = if vested as f64 >= worth as f64 / 2.0 {
        ENHANCED
    } else {
        INTACT
    };
    let repaired = if p.health == BURNT {
        " and repaired it"
    } else {
        ""
    };
    Ok(Outcome {
        player: Player {
            balance: me.balance - INVEST_STEP,
            ..me.clone()
        },
        property: Property {
            vested,
            worth,
            uninsured: p.uninsured + added,
            health: health.into(),
            ..p.clone()
        },
        cash: Some((-INVEST_STEP, "invest")),
        news: vec![],
        message: format!(
            "Invested {} in {address}{repaired}: now worth {}.",
            usd(INVEST_STEP),
            usd(worth)
        ),
    })
}

/// `to` is the receiving player, if `to_id` names one in this game.
pub fn transfer(me: &Player, p: &Property, address: &str, to: Option<&Player>) -> RuleResult {
    owned_by_me_not_auctioned(me, p, address)?;
    if is_jailed(me) {
        return Err(JAIL_MESSAGE.into());
    }
    let to = match to {
        Some(to) if to.id != me.id => to,
        _ => return Err("Pick another player to transfer to.".into()),
    };
    Ok(Outcome {
        player: me.clone(),
        property: Property {
            owner_player_id: Some(to.id),
            ..p.clone()
        },
        cash: None,
        news: vec![News {
            kind: "transfer",
            text: format!("{} transferred {address} to {}.", me.name, to.name),
        }],
        message: format!("Transferred {address} to {}.", to.name),
    })
}

/// The player ids an outcome touched (for the realtime event).
pub fn touched_players(outcome: &Outcome) -> Vec<Uuid> {
    let mut ids = vec![outcome.player.id];
    if let Some(owner) = outcome
        .property
        .owner_player_id
        .filter(|o| *o != outcome.player.id)
    {
        ids.push(owner);
    }
    ids
}

// Ported from webapp/src/game/rules.test.ts (the buy/sell/burn/jail/invest/transfer cases;
// auctions, sitdowns and crews come with phase 2b).
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    const ADDRESS: &str = "1 Test St";

    #[test]
    fn debt_limit_is_a_third_of_the_game() {
        let secs = |m| debt_limit(m).num_seconds();
        assert_eq!(secs(Some(10)), 200); // 3 min 20 s
        assert_eq!(secs(Some(15)), 300);
        assert_eq!(secs(Some(20)), 400); // 6 min 40 s
        assert_eq!(secs(Some(30)), 600);
        assert_eq!(secs(None), 600, "dev games keep 10 minutes");
        assert_eq!(duration_text(debt_limit(Some(10))), "3 minutes 20 seconds");
        assert_eq!(duration_text(debt_limit(Some(30))), "10 minutes");
        assert_eq!(duration_text(Duration::seconds(61)), "1 minute 1 second");
    }

    fn player(name: &str) -> Player {
        Player {
            id: Uuid::new_v4(),
            game_id: Uuid::nil(),
            account_id: Uuid::nil(),
            name: name.into(),
            avatar: None,
            character: None,
            role: "made_man".into(),
            status: "active".into(),
            balance: 100_000,
            foreclosures: 0,
            trade_cooldown_until: None,
            in_debt_since: None,
            out_reason: None,
            crew_id: None,
            joined_at: Utc::now(),
        }
    }

    fn property(owner: Option<&Player>) -> Property {
        Property {
            game_id: Uuid::nil(),
            bbl: 1,
            owner_player_id: owner.map(|p| p.id),
            worth: 20_000,
            health: INTACT.into(),
            listed_at: None,
            vested: 0,
            uninsured: 0,
            apy: 0.0,
            burns: 0,
            foreclosed: false,
            on_auction: false,
            acquired_at: None,
            insurance_claimed: false,
            burnable_at: None,
        }
    }

    /// A scripted Rng: returns the given rolls in order, then 0.99.
    fn rolls(values: &[f64]) -> impl FnMut() -> f64 + '_ {
        let mut values = values.iter().copied();
        move || values.next().unwrap_or(0.99)
    }

    fn ok(r: RuleResult) -> Outcome {
        r.unwrap_or_else(|e| panic!("expected ok, got: {e}"))
    }
    fn err(r: RuleResult) -> String {
        match r {
            Ok(o) => panic!("expected an error, got: {}", o.message),
            Err(e) => e,
        }
    }

    #[test]
    fn buy_pays_the_worth_and_posts_a_sale() {
        let me = player("Antonio Alto");
        let a = ok(buy(&me, &property(None), ADDRESS));
        assert_eq!(a.property.owner_player_id, Some(me.id));
        assert_eq!(a.player.balance, 80_000);
        assert_eq!(a.cash, Some((-20_000, "buy")));
        assert_eq!(a.news[0].kind, "sale");
        assert_eq!(a.news[0].text, "Antonio Alto bought 1 Test St for $20,000.");
    }

    #[test]
    fn buy_refuses_owned_foreclosed_or_unaffordable() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        assert!(err(buy(&me, &property(Some(&tony)), ADDRESS)).contains("isn't on the market"));
        assert!(err(buy(&me, &property(Some(&me)), ADDRESS)).contains("already own"));
        let foreclosed = Property {
            foreclosed: true,
            ..property(None)
        };
        assert!(err(buy(&me, &foreclosed, ADDRESS)).contains("foreclosed"));
        let pricey = Property {
            worth: 500_000,
            ..property(None)
        };
        assert!(err(buy(&me, &pricey, ADDRESS)).contains("Not enough money"));
    }

    #[test]
    fn buy_works_in_jail() {
        let me = Player {
            status: JAILED.into(),
            ..player("Antonio Alto")
        };
        assert_eq!(
            ok(buy(&me, &property(None), ADDRESS))
                .property
                .owner_player_id,
            Some(me.id)
        );
    }

    #[test]
    fn sell_pays_worth_times_1_3_and_puts_it_back_on_the_market() {
        let me = player("Antonio Alto");
        let a = ok(sell(&me, &property(Some(&me)), ADDRESS));
        assert_eq!(a.player.balance, 126_000);
        assert_eq!(a.property.owner_player_id, None);
        assert_eq!(a.cash, Some((26_000, "sell")));
    }

    #[test]
    fn sell_only_your_own() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        assert!(err(sell(&me, &property(Some(&tony)), ADDRESS)).contains("don't own"));
    }

    /// The exploit: invest everything into one property and sell it turned $100k into ~$162k.
    /// The markup isn't paid on the worth investments added since the last burn.
    #[test]
    fn the_sale_markup_skips_investment_since_the_last_burn() {
        let me = player("Antonio Alto");
        let lot = Property {
            worth: 10_000,
            ..property(Some(&me))
        };
        assert_eq!(sell_price(&lot), 13_000, "never invested: 1.3x");
        let once = ok(invest(&me, &lot, ADDRESS));
        let twice = ok(invest(&once.player, &once.property, ADDRESS));
        assert_eq!(
            (twice.property.worth, twice.property.uninsured),
            (22_500, 12_500)
        );
        assert_eq!(sell_price(&twice.property), 25_500); // 22,500 + 0.3 x 10,000
        let sold = ok(sell(&twice.player, &twice.property, ADDRESS));
        assert_eq!(sold.cash, Some((25_500, "sell")));
        assert_eq!(sold.player.balance, 100_000 - 10_000 + 25_500);

        // A burn resets uninsured, so the markup applies to all of the burnt worth again.
        let burnt = ok(burn(
            &twice.player,
            &twice.property,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.99]),
        ))
        .property;
        assert_eq!((burnt.worth, burnt.uninsured), (5_625, 0));
        assert_eq!(sell_price(&burnt), 7_313); // 5,625 + round(1,687.5)
    }

    #[test]
    fn the_sale_markup_is_never_negative() {
        let me = player("Antonio Alto");
        let p = Property {
            worth: 5_000,
            uninsured: 6_250,
            ..property(Some(&me))
        };
        assert_eq!(sell_price(&p), 5_000);
    }

    #[test]
    fn burn_pays_1_2_keeps_it_burnt_at_25_percent_and_counts_the_burn() {
        let me = player("Antonio Alto");
        let a = ok(burn(
            &me,
            &property(Some(&me)),
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.0]),
        ));
        assert_eq!(a.player.balance, 124_000); // 1.2 x 20,000
        assert!(a.property.insurance_claimed);
        assert_eq!(a.property.owner_player_id, Some(me.id));
        assert_eq!(
            (
                a.property.health.as_str(),
                a.property.worth,
                a.property.burns
            ),
            (BURNT, 5_000, 1)
        );
        assert_eq!(a.news[0].kind, "burn");
    }

    #[test]
    fn cant_burn_a_burnt_property_until_its_repaired() {
        let me = player("Antonio Alto");
        let burnt = Property {
            health: BURNT.into(),
            ..property(Some(&me))
        };
        assert!(
            err(burn(
                &me,
                &burnt,
                ADDRESS,
                Utc::now(),
                120,
                &mut rolls(&[0.0])
            ))
            .contains("already burnt")
        );
    }

    #[test]
    fn no_foreclosure_risk_before_the_4th_burn_even_on_a_0_roll() {
        let me = player("Antonio Alto");
        let p = Property {
            burns: 2,
            ..property(Some(&me))
        };
        assert!(
            !ok(burn(&me, &p, ADDRESS, Utc::now(), 120, &mut rolls(&[0.0])))
                .property
                .foreclosed
        );
    }

    #[test]
    fn from_the_4th_burn_50_percent_foreclosure_with_no_payout() {
        let me = player("Antonio Alto");
        let p = Property {
            burns: 3,
            ..property(Some(&me))
        };
        assert!(
            !ok(burn(&me, &p, ADDRESS, Utc::now(), 120, &mut rolls(&[0.5])))
                .property
                .foreclosed
        );
        let seized = ok(burn(
            &me,
            &p,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.49, 0.99]),
        ));
        assert_eq!(seized.property.owner_player_id, None);
        assert!(seized.property.foreclosed);
        assert_eq!(seized.property.burns, 4);
        assert_eq!(
            (seized.player.balance, seized.player.foreclosures),
            (100_000, 1)
        );
        assert_eq!(seized.cash, None);
        assert_eq!(seized.news.last().unwrap().kind, "foreclosure");
    }

    #[test]
    fn burn_refused_in_jail() {
        let me = Player {
            status: JAILED.into(),
            ..player("Antonio Alto")
        };
        assert_eq!(
            err(burn(
                &me,
                &property(Some(&me)),
                ADDRESS,
                Utc::now(),
                120,
                &mut rolls(&[0.0])
            )),
            JAIL_MESSAGE
        );
    }

    #[test]
    fn jail_chance_0_before_the_5th_foreclosure_then_50_plus_15_each_capped() {
        let chances: Vec<f64> = [4, 5, 6, 7, 8, 9, 12]
            .into_iter()
            .map(jail_chance)
            .collect();
        let expected = [0.0, 0.5, 0.65, 0.8, 0.95, 1.0, 1.0];
        for (got, want) in chances.iter().zip(expected) {
            assert!((got - want).abs() < 1e-9, "{chances:?}");
        }
    }

    #[test]
    fn a_5th_foreclosure_sends_you_to_jail_on_a_roll_under_50_percent() {
        let me = Player {
            foreclosures: 4,
            ..player("Antonio Alto")
        };
        let p = Property {
            burns: 3,
            ..property(Some(&me))
        };
        let free = ok(burn(
            &me,
            &p,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.0, 0.5]),
        ));
        assert_eq!(
            (free.player.foreclosures, free.player.status.as_str()),
            (5, "active")
        );
        let jailed = ok(burn(
            &me,
            &p,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.0, 0.49]),
        ));
        assert_eq!(jailed.player.status, JAILED);
        assert_eq!(jailed.news.last().unwrap().kind, "jail");
        assert!(jailed.message.ends_with("You're going to jail."));
    }

    #[test]
    fn jail_blocks_transfers_but_not_buy_invest_sell() {
        let me = Player {
            status: JAILED.into(),
            ..player("Antonio Alto")
        };
        let tony = player("Tony Soprano");
        assert_eq!(
            err(transfer(&me, &property(Some(&me)), ADDRESS, Some(&tony))),
            JAIL_MESSAGE
        );
        ok(invest(&me, &property(Some(&me)), ADDRESS));
        ok(sell(&me, &property(Some(&me)), ADDRESS));
        ok(buy(&me, &property(None), ADDRESS));
    }

    #[test]
    fn invest_spends_5000_adds_6250_and_repairs_a_burnt_property() {
        let me = player("Antonio Alto");
        let p = Property {
            health: BURNT.into(),
            worth: 5_000,
            ..property(Some(&me))
        };
        let a = ok(invest(&me, &p, ADDRESS));
        assert_eq!(a.player.balance, 95_000);
        assert_eq!(
            (
                a.property.worth,
                a.property.vested,
                a.property.health.as_str()
            ),
            (11_250, 5_000, INTACT)
        );
        assert!(a.message.contains("and repaired it"));
    }

    #[test]
    fn enhanced_once_vested_reaches_half_the_worth() {
        let me = player("Antonio Alto");
        let p = Property {
            vested: 10_000,
            worth: 25_000,
            ..property(Some(&me))
        };
        assert_eq!(ok(invest(&me, &p, ADDRESS)).property.health, INTACT); // vested 15,000 < 31,250 / 2
        let p = Property {
            vested: 12_000,
            worth: 25_000,
            ..property(Some(&me))
        };
        assert_eq!(ok(invest(&me, &p, ADDRESS)).property.health, ENHANCED); // vested 17,000 >= 31,250 / 2
    }

    #[test]
    fn invest_needs_5000() {
        let me = Player {
            balance: 4_999,
            ..player("Antonio Alto")
        };
        assert!(err(invest(&me, &property(Some(&me)), ADDRESS)).contains("Not enough money"));
    }

    /// The exploit: invest everything, burn, repeat doubled your money. Investment since the last burn
    /// isn't insured. A $10,000 lot, $5k invested twice: worth $22,500 of which $12,500 is uninsured.
    #[test]
    fn investment_since_the_last_burn_isnt_insured() {
        let me = Player {
            balance: 1_000_000,
            ..player("Antonio Alto")
        };
        let lot = Property {
            worth: 10_000,
            ..property(Some(&me))
        };
        assert_eq!(burn_payout(&lot), 12_000);
        let once = ok(invest(&me, &lot, ADDRESS));
        let twice = ok(invest(&once.player, &once.property, ADDRESS));
        assert_eq!(
            (twice.property.worth, twice.property.uninsured),
            (22_500, 12_500)
        );
        assert_eq!(burn_payout(&twice.property), 12_000);

        let burnt = ok(burn(
            &twice.player,
            &twice.property,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.99]),
        ));
        assert_eq!(burnt.cash, Some((12_000, "burn_payout")));
        assert_eq!(burnt.player.balance, 1_000_000 - 10_000 + 12_000);
        assert_eq!((burnt.property.worth, burnt.property.uninsured), (5_625, 0));

        // Repairing it is an investment too: a later owner's burn only insures the burnt worth.
        let repaired = ok(invest(&burnt.player, &burnt.property, ADDRESS));
        assert_eq!(
            (repaired.property.worth, repaired.property.uninsured),
            (11_875, 6_250)
        );
        assert_eq!(burn_payout(&repaired.property), 6_750); // 1.2 x 5,625
    }

    /// One insurance claim per ownership: after a burn, its owner can't burn it again, even once
    /// it's repaired (repair-then-reburn paid 1.6x the burnt worth for $5k, at once).
    #[test]
    fn an_owner_claims_the_insurance_once() {
        let me = player("Antonio Alto");
        let burnt = ok(burn(
            &me,
            &property(Some(&me)),
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.99]),
        ));
        assert!(burnt.property.insurance_claimed);
        let refused = "You already claimed the insurance on 1 Test St: it can't be burnt again while you own it.";
        // Burnt: the claim's message, not "invest to repair it first" (repairing wouldn't help).
        assert_eq!(
            err(burn(
                &burnt.player,
                &burnt.property,
                ADDRESS,
                Utc::now(),
                120,
                &mut rolls(&[0.99])
            )),
            refused
        );
        let repaired = ok(invest(&burnt.player, &burnt.property, ADDRESS));
        assert!(
            repaired.property.insurance_claimed,
            "a repair keeps the claim"
        );
        assert_eq!(
            err(burn(
                &repaired.player,
                &repaired.property,
                ADDRESS,
                Utc::now(),
                120,
                &mut rolls(&[0.99])
            )),
            refused
        );
        // Jail still comes first.
        let jailed = Player {
            status: JAILED.into(),
            ..repaired.player.clone()
        };
        assert_eq!(
            err(burn(
                &jailed,
                &repaired.property,
                ADDRESS,
                Utc::now(),
                120,
                &mut rolls(&[0.99])
            )),
            JAIL_MESSAGE
        );
    }

    /// The insurance waiting period: the owner must hold it BURN_WAIT_GAME_HOURS in-game hours
    /// (2 x 120 s = 4 real minutes) before burning; the message counts down in m:ss of real time.
    #[test]
    fn burn_waits_two_game_hours_after_the_owner_got_it() {
        let me = player("Antonio Alto");
        let bought = Utc::now();
        let p = Property {
            acquired_at: Some(bought),
            ..property(Some(&me))
        };
        assert_eq!(burnable_at(&p, 120), Some(bought + Duration::seconds(240)));
        assert_eq!(burnable_at(&property(None), 120), None);
        let at = |secs| bought + Duration::seconds(secs);
        assert_eq!(
            err(burn(&me, &p, ADDRESS, at(156), 120, &mut rolls(&[0.0]))),
            "Insurance waiting period: you can burn 1 Test St in 1:24 (owners must hold a property 2 in-game hours first)."
        );
        // Rounded up to the second: 0.5 s left still reads 0:01.
        let almost = bought + Duration::milliseconds(239_500);
        assert!(err(burn(&me, &p, ADDRESS, almost, 120, &mut rolls(&[0.0]))).contains("in 0:01 "));
        // The wait follows the game's hour length: 60 s hours wait 2 minutes.
        assert!(
            ok(burn(&me, &p, ADDRESS, at(120), 60, &mut rolls(&[0.0])))
                .cash
                .is_some()
        );
        let burnt = ok(burn(&me, &p, ADDRESS, at(240), 120, &mut rolls(&[0.0])));
        assert_eq!(burnt.cash, Some((24_000, "burn_payout")));
    }

    #[test]
    fn a_foreclosure_resets_uninsured_too() {
        let me = player("Antonio Alto");
        let p = Property {
            burns: 3,
            uninsured: 6_250,
            ..property(Some(&me))
        };
        let seized = ok(burn(
            &me,
            &p,
            ADDRESS,
            Utc::now(),
            120,
            &mut rolls(&[0.0, 0.99]),
        ));
        assert!(seized.property.foreclosed);
        assert_eq!(seized.property.uninsured, 0);
        assert!(seized.property.insurance_claimed); // game::act clears it with the owner
    }

    #[test]
    fn uninsured_stays_with_the_property_when_it_changes_hands() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        let p = Property {
            worth: 22_500,
            uninsured: 12_500,
            ..property(Some(&me))
        };
        let given = ok(transfer(&me, &p, ADDRESS, Some(&tony))).property;
        assert_eq!(given.uninsured, 12_500);
        assert_eq!(burn_payout(&given), 12_000);
        let listed = ok(sell(&me, &p, ADDRESS)).property;
        let bought = ok(buy(&tony, &listed, ADDRESS)).property;
        assert_eq!(
            (bought.owner_player_id, bought.uninsured),
            (Some(tony.id), 12_500)
        );
        assert_eq!(burn_payout(&bought), 12_000);
    }

    #[test]
    fn the_burn_payout_is_never_negative() {
        let me = player("Antonio Alto");
        let p = Property {
            worth: 5_000,
            uninsured: 6_250,
            ..property(Some(&me))
        };
        assert_eq!(burn_payout(&p), 0);
        assert_eq!(
            ok(burn(&me, &p, ADDRESS, Utc::now(), 120, &mut rolls(&[0.99]))).cash,
            Some((0, "burn_payout"))
        );
    }

    #[test]
    fn transfer_gives_the_property_away_and_posts_it() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        let a = ok(transfer(&me, &property(Some(&me)), ADDRESS, Some(&tony)));
        assert_eq!(a.property.owner_player_id, Some(tony.id));
        assert!(a.news[0].text.contains("transferred"));
        assert_eq!(
            err(transfer(&me, &property(Some(&me)), ADDRESS, Some(&me))),
            "Pick another player to transfer to."
        );
        assert_eq!(
            err(transfer(&me, &property(Some(&me)), ADDRESS, None)),
            "Pick another player to transfer to."
        );
    }

    #[test]
    fn an_auction_locks_sell_burn_transfer_and_invest() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        let p = Property {
            on_auction: true,
            ..property(Some(&me))
        };
        assert!(err(sell(&me, &p, ADDRESS)).contains("up for auction"));
        assert!(
            err(burn(&me, &p, ADDRESS, Utc::now(), 120, &mut rolls(&[0.0])))
                .contains("up for auction")
        );
        assert!(err(transfer(&me, &p, ADDRESS, Some(&tony))).contains("up for auction"));
        assert!(err(invest(&me, &p, ADDRESS)).contains("up for auction"));
    }

    #[test]
    fn tax_and_upkeep_follow_worth_burns_and_disrepair() {
        let me = player("Antonio Alto");
        let p = Property {
            worth: 9_780,
            ..property(Some(&me))
        };
        assert_eq!(property_tax(&p), 196); // 2% of $9,780 = 195.6
        assert_eq!(upkeep(&p), 50);
        let thrice_burnt = Property {
            burns: 3,
            ..p.clone()
        };
        assert_eq!(upkeep(&thrice_burnt), 500);
        let sitting_burnt = Property {
            health: BURNT.into(),
            ..thrice_burnt
        };
        assert_eq!(upkeep(&sitting_burnt), 1_000);
    }

    #[test]
    fn start_auction_needs_your_own_unauctioned_property_and_no_jail() {
        let me = player("Antonio Alto");
        let tony = player("Tony Soprano");
        assert!(start_auction(&me, &property(Some(&me)), ADDRESS).is_ok());
        assert_eq!(
            start_auction(&me, &property(Some(&tony)), ADDRESS).unwrap_err(),
            format!("You don't own {ADDRESS}.")
        );
        let on_auction = Property {
            on_auction: true,
            ..property(Some(&me))
        };
        assert_eq!(
            start_auction(&me, &on_auction, ADDRESS).unwrap_err(),
            format!("{ADDRESS} is up for auction until it closes.")
        );
        let jailed = Player {
            status: JAILED.into(),
            ..me.clone()
        };
        assert_eq!(
            start_auction(&jailed, &property(Some(&jailed)), ADDRESS).unwrap_err(),
            JAIL_MESSAGE
        );
    }

    #[test]
    fn usd_formats_like_the_webapp() {
        assert_eq!(usd(25_000), "$25,000");
        assert_eq!(usd(1_234_567), "$1,234,567");
        assert_eq!(usd(999), "$999");
        assert_eq!(usd(-5_000), "-$5,000");
    }
}
