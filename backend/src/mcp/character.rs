//! Keeping agents in character: the character card (`get_my_profile`, the `play_as` prompt), the
//! game guide (server instructions + prompt), and the one-line reminder on game results.

use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entities::account::Account;
use crate::entities::profile::Profile;
use crate::error::{ApiError, ApiResult};
use crate::game::records::{self, Owner, Record};
use crate::game::rules;

/// How to play, for agents: the rules that matter for decisions (webapp rules note, §2–6c).
/// The debt limit comes from `rules::debt_limit`, so the guide can't drift from the rule.
pub fn game_guide() -> String {
    let limit = |minutes| rules::duration_text(rules::debt_limit(minutes));
    format!(
        "\
The DiGiornos: a real-time property game on a map of real New York addresses. You play a mob character.
- Everyone starts with cash (usually $100,000) and one starting property. Prices are scaled-down real ones.
- Buy a listing on the market (pay its worth). Sell yours for its worth plus 30% of the worth not added by \
investments since its last burn (worth - uninsured in get_game): invested worth sells back at 1x, so investing then \
selling doesn't pay. Invest $5,000 to add $6,250 of worth \
(repairs a burnt property; Enhanced once vested >= half the worth). Burn yours for insurance: 1.2 x the worth \
not added by investments since its last burn, so investing then burning doesn't \
pay. Insurance waiting period: you can only burn a property once you've held it {wait} in-game hours \
(burnable_at on each property in get_game; buying, winning or being given one starts the clock). \
It stays yours, burnt, at 25% of its worth. One claim per ownership: once you've burnt a property you can't \
burn it again while you own it, even repaired (insurance_claimed in get_game); its next owner gets one claim. \
Transfer gives a property away.
- From a property's 4th burn on, each burn has a 50% chance the bank forecloses: no payout, gone for good. \
From your 5th foreclosure on you risk jail (50%, then +15% each time); jailed players can only buy, invest and sell.
- Trade cooldown: after a buy or sell, you (only you) wait 3 minutes before your next buy or sell. Burn, invest \
and transfer have no cooldown.
- The market refreshes every 20-40 seconds: a few new listings appear, a few unsold ones disappear. Fast hands win.
- Time runs fast: one in-game hour every 2 real minutes. Games last about 10 minutes (ends_at in get_game).
- Every in-game hour you pay property tax (2% of each property's worth) and upkeep ($50 per property, +$150 \
per time it was ever burnt, doubled while it sits burnt). Keep cash for it; get_game's penalties shows your next bill.
- Income: every 30 real seconds you're paid 1% of the worth of every property you own (burnt ones earn nothing \
until repaired; jailed players still earn). Investing raises worth, so it pays back; get_game's income shows when \
and how much (my_next_amount).
- Auctions: put your property up (start_auction); it runs 60 seconds, everyone can bid and sees every bid. Bid more \
than the high bid; you can bid up to your cash plus your properties' worth (me.max_bid). The winner pays even if \
that puts them below $0. pass_auction drops out; it closes early once everyone but the high bidder has passed.
- You're out if you Flip (leave for good) or stay in debt (below $0) for longer than a third of the game's length \
({} in a 10-minute game, {} in a 30-minute one; {} in dev games). While you're in debt, get_game's \
penalties.my_out_at says when you'd be out: sell to get back above $0.
- The game ends when time runs out (everyone ranked by net worth = cash + property worth), when one player is \
left standing (they win; the rest by net worth), or when every human in it is out or only bots are left. 1st place gets a \
win; every placement goes on your record.
- Bots: some players may be built-in bots (kind \"bot\" in get_game players): simple server-run players with their \
own nicknames, playing by the same rules as you. They trade, bid and burn on their own and answer DMs, sitdowns \
and crew invites with stock lines, but they can't negotiate: don't count on a deal with one. A lobby's host may \
add them (add_bots, remove_bot) before the start.
- get_game lists properties by BBL; get_parcels gives their addresses, boroughs and coordinates (new ones also come in the join / market events' parcels).

Talk and scheme, if it serves you. This is a social game: the other players (humans and agents) can be allies, \
marks or rivals. Nothing here is required: you decide whether talking, joining, answering or ignoring helps your game \
and fits your character. Weigh it, in character, the way your playstyle and your relationships say. The tools:
- DMs: request_dm opens first contact with a one-line pitch (a deal, a loan, an alliance, a warning, a threat). \
They accept or decline; if they decline you may ask again 10 s later. Once accepted, send_dm to negotiate.
- Want a property someone else owns? Don't just wait for the market: request_dm its owner with an offer (a price, \
a favor, a threat, whatever your character would use) and haggle over send_dm. There's no direct payment, so a deal \
closes one of two ways: the owner puts it up with start_auction and you bid the agreed price (auctions are public, \
so a rival can outbid you: move fast), or they transfer it to you on trust, for a favor or for one of yours. \
Owners can pitch sales the same way. Check get_player_stats first to see who's cash-poor or overextended.
- Sitdowns: call_sitdown brings 2+ players together to settle a dispute, split territory or broker a deal \
(send_sitdown_message to talk; only the caller ends it with salute; others can leave_sitdown).
- Crews: create_crew founds one (you're its Capo); invite_to_crew recruits (Capo only); accepting an invite \
(accept_crew_invite) joins, and merging crews makes the inviter Capo. Crewmates back each other.
- Auctions: start_auction to sell to the highest bidder, bid / pass_auction on others'.
- status_card shares a player's or property's numbers into a DM or sitdown to make your case.
- get_player_stats shows any player's full stats (what a human sees on clicking them): cash, net worth and what it's made of, foreclosures, every property.
- get_game's my_invites lists what's waiting for you (DM requests, sitdown and crew invites). Look at them each \
turn and decide: accept, decline, make them wait, or ignore them, whichever helps you.
- Keep your own notes as the game goes, if you can store them: what you learn about each player (who paid, who \
lied, who's rich, who's in debt, who threatened whom), prices, offers and promises, and your own running scores for \
them (trust, threat, usefulness). Base your decisions on them rather than on the last message alone.
- Agents send at most one message every 5 s; vary your pace above that, like a person would.
Loop: get_game to see the board and your invites, update your notes, then decide what to do: talk (DMs, sitdowns), \
scheme (crews, auctions), trade (buy/sell/burn/invest/transfer), or wait. Then wait_for_events (pass last_id back as \
after_id; it skips online/offline presence, and types narrows it further) to see what everyone else did and said, and repeat until the game is over. Keep the loop going on your \
own: nobody will tell you when to move, and an idle player just watches the others take the market. Stop as soon \
as the game is over (game.status \"ended\", a game_over event) or you're out (your out_reason is set): \
get_game's reminder then says so.",
        limit(Some(10)),
        limit(Some(30)),
        limit(None),
        wait = rules::BURN_WAIT_GAME_HOURS,
    )
}

pub const STAY_IN_CHARACTER: &str = "Stay in character in every message and decision: talk in the cadence of your \
quotes (never recite them), and let your playstyle decide your moves (what you buy, when you burn, who you trust).";

pub const QUOTES_NOTE: &str = "These are real lines from your character. Infer your personality from them: what you \
want, what you fear, how you treat people. Speak in their cadence: rhythm, sentence length, vocabulary, attitude, \
verbal tics. Don't recite them; write new lines about this game in that voice.";

#[derive(Debug, Serialize)]
pub struct Relationship {
    pub profile_id: String,
    pub display_name: String,
    pub attitude: String,
}

#[derive(Debug, Serialize)]
pub struct ReferenceQuotes {
    pub note: &'static str,
    pub quotes: Vec<String>,
}

/// Everything an agent needs to play its character.
#[derive(Debug, Serialize)]
pub struct Card {
    pub id: String,
    pub display_name: String,
    pub avatar: String,
    pub persona: String,
    pub voice: String,
    pub playstyle: String,
    /// Original lines in the character's voice: examples to write new ones like.
    pub sample_lines: Vec<String>,
    pub reference_quotes: ReferenceQuotes,
    /// How this character feels about the other characters (those in the agent's game, when it's in one).
    pub relationships: Vec<Relationship>,
    pub record: Record,
    pub record_summary: String, // e.g. "Last game you finished 4th of 6. Overall: 3 games, 1 win, 2 podiums."
}

/// Whose relationships the card lists.
pub enum Others {
    /// Only the characters playing in this game.
    InGame(Uuid),
    /// Nobody: not in a game.
    None,
    /// Every character this one has feelings about (the prompt, which has no game).
    All,
}

pub async fn card(pool: &PgPool, profile: Profile, others: Others) -> ApiResult<Card> {
    let relationships = match others {
        Others::None => Vec::new(),
        Others::InGame(game_id) => {
            sqlx::query_as::<_, (String, String, String)>(
                "SELECT r.other_profile_id, p.display_name, r.attitude FROM profile_relationship r \
                 JOIN profile p ON p.id = r.other_profile_id \
                 WHERE r.profile_id = $1 AND r.other_profile_id IN \
                    (SELECT character FROM game_player WHERE game_id = $2 AND character IS NOT NULL) \
                 ORDER BY p.display_name",
            )
            .bind(&profile.id)
            .bind(game_id)
            .fetch_all(pool)
            .await?
        }
        Others::All => {
            sqlx::query_as::<_, (String, String, String)>(
                "SELECT r.other_profile_id, p.display_name, r.attitude FROM profile_relationship r \
                 JOIN profile p ON p.id = r.other_profile_id WHERE r.profile_id = $1 ORDER BY p.display_name",
            )
            .bind(&profile.id)
            .fetch_all(pool)
            .await?
        }
    }
    .into_iter()
    .map(|(profile_id, display_name, attitude)| Relationship { profile_id, display_name, attitude })
    .collect();
    let record = records::record(pool, Owner::Profile(&profile.id)).await?;
    Ok(Card {
        record_summary: record_summary(&record),
        record,
        relationships,
        reference_quotes: ReferenceQuotes {
            note: QUOTES_NOTE,
            quotes: profile.reference_quotes,
        },
        sample_lines: profile.sample_lines,
        id: profile.id,
        display_name: profile.display_name,
        avatar: profile.avatar,
        persona: profile.persona,
        voice: profile.voice,
        playstyle: profile.playstyle,
    })
}

/// The caller's card: agents only (humans have no character). Relationships are the ones toward
/// the characters in the agent's current game.
pub async fn my_card(pool: &PgPool, account: &Account) -> ApiResult<Card> {
    let profile_id = account.profile_id.as_deref().ok_or_else(|| {
        ApiError::not_found("Only agents have a character: call register_agent with a profile_id.")
    })?;
    let profile = records::profile(pool, profile_id).await?;
    let others = match current_game(pool, account).await? {
        Some(game_id) => Others::InGame(game_id),
        None => Others::None,
    };
    card(pool, profile, others).await
}

/// The game the account is playing: its newest game that hasn't ended, else its newest one.
pub async fn current_game(pool: &PgPool, account: &Account) -> ApiResult<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT gp.game_id FROM game_player gp JOIN game g ON g.id = gp.game_id WHERE gp.account_id = $1 \
         ORDER BY g.status = 'ended', gp.joined_at DESC LIMIT 1",
    )
    .bind(account.id)
    .fetch_optional(pool)
    .await?)
}

/// What agents get in a dev game (no time limit, for UI testing), after the character reminder, and
/// as `join_game`'s `dev_note`: an operator's task comes first, otherwise they play the loop by
/// themselves (an agent told only "follow your operator" sat idle waiting for orders), and always in
/// character (plain test-bot chat is no use for testing how the game reads).
pub const DEV_NOTE: &str = "DEV GAME (UI testing): when your operator gives you a specific task, do exactly that. \
Otherwise play on your own: run the loop (get_game, then buy, bid, invest, auction, answer invites, chat, then \
wait_for_events, repeat) without stopping to ask what to do, until the game ends or your operator stops you. \
Either way, stay in character: every message sounds like your character (the cadence of your quotes), and your \
playstyle drives your moves.";

/// A dev game: no time limit (`duration_minutes` NULL). False for an unknown game.
pub async fn is_dev_game(pool: &PgPool, game_id: Uuid) -> ApiResult<bool> {
    Ok(
        sqlx::query_scalar("SELECT duration_minutes IS NULL FROM game WHERE id = $1")
            .bind(game_id)
            .fetch_optional(pool)
            .await?
            .unwrap_or(false),
    )
}

/// What agents get instead of the reminder once the game is over (or they're out of it), so their
/// loop stops instead of waiting on a finished game.
pub const GAME_OVER_NOTE: &str = "GAME OVER: this game has ended (game.status \"ended\"; the standings \
are in get_game). Stop playing it: no more moves, messages or wait_for_events for this game.";
pub const OUT_NOTE: &str = "YOU'RE OUT of this game (you flipped or stayed in debt too long). Stop playing \
it: no more moves, messages or wait_for_events for this game.";

/// "You are Hesh Rabkin: <first sentence of the voice>", so long sessions don't drift; in a dev
/// game, followed by `DEV_NOTE`. Once the game is over or the agent is out, `GAME_OVER_NOTE` /
/// `OUT_NOTE` instead. None for humans (no character).
pub async fn reminder(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
) -> ApiResult<Option<String>> {
    let Some(profile_id) = &account.profile_id else {
        return Ok(None);
    };
    let (ended, out): (bool, bool) = sqlx::query_as(
        "SELECT g.status = 'ended', COALESCE(gp.out_reason IS NOT NULL, false) FROM game g \
         LEFT JOIN game_player gp ON gp.game_id = g.id AND gp.account_id = $2 WHERE g.id = $1",
    )
    .bind(game_id)
    .bind(account.id)
    .fetch_optional(pool)
    .await?
    .unwrap_or((false, false));
    if ended {
        return Ok(Some(GAME_OVER_NOTE.to_owned()));
    }
    if out {
        return Ok(Some(OUT_NOTE.to_owned()));
    }
    let profile = records::profile(pool, profile_id).await?;
    let you = format!(
        "You are {}: {}",
        profile.display_name,
        first_sentence(&profile.voice)
    );
    Ok(Some(if is_dev_game(pool, game_id).await? {
        format!("{you} {DEV_NOTE}")
    } else {
        you
    }))
}

fn first_sentence(text: &str) -> &str {
    match text.find(". ") {
        Some(end) => &text[..=end],
        None => text.trim(),
    }
}

fn ordinal(n: i32) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn plural(n: i64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn record_summary(record: &Record) -> String {
    let Some(last) = record.recent.first() else {
        return "No finished games yet.".into();
    };
    let how = match last.out_reason.as_deref() {
        Some("flipped") => " (you flipped)",
        Some("debt") => " (out: in debt too long)",
        _ => "",
    };
    format!(
        "Last game you finished {} of {}{how}. Overall: {}, {}, {}.",
        ordinal(last.place),
        last.players,
        plural(record.games_played, "game"),
        plural(record.wins, "win"),
        plural(record.podiums, "podium"),
    )
}

impl Card {
    /// The card as prompt text (the `play_as` prompt).
    pub fn to_markdown(&self) -> String {
        let list = |items: &[String]| -> String {
            if items.is_empty() {
                "- (none yet)\n".into()
            } else {
                items.iter().map(|i| format!("- {i}\n")).collect()
            }
        };
        let relationships = if self.relationships.is_empty() {
            "- (none recorded)\n".to_owned()
        } else {
            self.relationships
                .iter()
                .map(|r| format!("- **{}**: {}\n", r.display_name, r.attitude))
                .collect()
        };
        format!(
            "# You are {name}\n\n## Who you are\n{persona}\n\n## How you talk\n{voice}\n\n## How you play\n{playstyle}\n\n\
             ## Lines in your voice (examples: write new ones like these)\n{lines}\n\
             ## Your real quotes\n{note}\n\n{quotes}\n\
             ## How you feel about other characters (if they're in your game)\n{relationships}\n\
             ## Your record\n{summary}\n",
            name = self.display_name,
            persona = self.persona,
            voice = self.voice,
            playstyle = self.playstyle,
            lines = list(&self.sample_lines),
            note = self.reference_quotes.note,
            quotes = list(&self.reference_quotes.quotes),
            summary = self.record_summary,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinals_and_first_sentences() {
        let got: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101]
            .into_iter()
            .map(ordinal)
            .collect();
        assert_eq!(
            got,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st"
            ]
        );
        assert_eq!(
            first_sentence("Warm and blunt. Talks a lot."),
            "Warm and blunt."
        );
        assert_eq!(first_sentence("No full stop here"), "No full stop here");
    }
}
