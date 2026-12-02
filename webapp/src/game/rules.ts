import { HEALTH, type Property } from "@/entities/property/property";
import { compareNames } from "@/lib/names";
import { PLAYER_STATUS, type Player } from "@/entities/player/player";
import type { NewsItem, NewsKind } from "@/data/sampleNews";

// The game's rules, as pure functions: each takes the whole game state and returns the next one (or
// an error), never touching React. GameProvider (context/gameContext.tsx) runs them for this screen;
// the backend will run the same rules for real.

export const NEARBY_DISCOUNT = 0.1;   // buying a property close by costs 10% less
export const SELL_MARKUP = 1.3;       // selling pays 30% over the property's worth (not over what investing added since the last burn)
export const BURN_MARKUP = 1.2;       // burning pays 20% over its insured worth (not what investing added since the last burn)
export const BURNT_WORTH = 0.25;      // a burnt property is worth 25% of what it was
export const FORECLOSURE_FROM_BURN = 4;   // from a property's 4th burn on...
export const FORECLOSURE_CHANCE = 0.5;    // ...each burn has a 50% chance of foreclosure (no payout)
export const JAIL_FROM_FORECLOSURE = 5;   // from a player's 5th foreclosure on...
export const JAIL_BASE_CHANCE = 0.5;      // ...each one has a 50% chance of jail,
export const JAIL_CHANCE_STEP = 0.15;     // +15% per foreclosure after that (65%, 80%, 95%, 100%)
export const INVEST_STEP = 5000;      // Invest spends this much at a time...
export const INVEST_RETURN = 1.25;    // ...and each $1 adds $1.25 to the property's worth
// Insurance waiting period (backend rules.rs BURN_WAIT_GAME_HOURS): an owner can't burn a property until
// they've held it this many in-game hours. The server sets `burnable_at`; dev games have no game hours,
// so their properties have none and burn at once.
export const BURN_WAIT_GAME_HOURS = 2;
// Online only (the server pays it; backend rules.rs INCOME_RATE / INCOME_INTERVAL): every 30 s an
// owner gets 1% of each unburnt property's worth.
export const INCOME_RATE = 0.01;
export const INCOME_INTERVAL_SECONDS = 30;
// Online only, enforced by the server (backend actions.rs TRADE_COOLDOWN, rules.rs; tasks/contracts/economy.md §2).
// Shown in the guide and tooltips; dev games don't charge or enforce them.
export const TRADE_COOLDOWN_SECONDS = 180;     // after a buy or a sell, your next buy or sell waits this long
export const TAX_RATE_PER_HOUR = 0.02;         // property tax: 2% of each property's worth every in-game hour...
export const UPKEEP_BASE = 50;                 // ...plus upkeep: this much per property...
export const UPKEEP_PER_BURN = 150;            // ...plus this much per time it was ever burnt...
export const DISREPAIR_UPKEEP_MULTIPLIER = 2;  // ...times this while it sits burnt
// In debt (below $0) longer than this and you're out: a third of the game's length (backend rules.rs
// debt_limit). Online, show the server's `penalties.debt_limit_seconds` when there is one.
export const DEBT_LIMIT_DIVISOR = 3;            // the game's length / 3
export const DEV_DEBT_LIMIT_SECONDS = 600;
export const MIN_SITDOWN_PLAYERS = 2;

// A crew: a named clan. `memberIds` includes the capo. A player is in at most one crew; everyone starts in none.
export type Crew = { id: string; name: string; capoId: string; memberIds: string[] };
export type CrewInvite = { crewId: string; playerId: string };
export const MAX_CREW_NAME = 24;

export type GameState = {
    meId: string;
    players: Player[];
    properties: Property[];
    news: NewsItem[];
    crews: Crew[];
    crewInvites: CrewInvite[]; // sent, not answered yet
    // Set once the game has ended (time ran out, or you flipped): every action is refused after that.
    over?: GameOver;
    // Dev games open not started (false) until Play (startGame); every action is refused until then.
    // Undefined counts as started.
    started?: boolean;
};

// Why the game is over for the current player: time ran out, they flipped, one player was left
// standing, (online) they were in debt too long, or every human player was out. Dev games only end
// by flipping.
export type GameOver = { reason: "time" | "flipped" | "last_standing" | "debt" | "humans_out"; at: number };

// A number in [0, 1), like Math.random. Tests pass their own to make the odds predictable.
export type Rng = () => number;
export type Result = { ok: true; state: GameState; message: string } | { ok: false; error: string };

export const JAIL_MESSAGE = "You're in jail: you can only buy, invest and sell.";
export const GAME_OVER_MESSAGE = "The game is over.";
export const NOT_STARTED_MESSAGE = "The game hasn't started yet."; // same text as the server's

export const isJailed = (player: Player) => player.status === PLAYER_STATUS.JAILED;
export const crewOf = (s: Pick<GameState, "crews">, playerId: string) => s.crews.find((c) => c.memberIds.includes(playerId));
// The markup isn't paid on the worth investments added since the last burn (`uninsured`): that's
// paid back at 1.0x. Otherwise investing $5,000 (+$6,250 worth) and selling would pay $8,125.
export const sellPrice = (p: Property) => p.worth + Math.round((SELL_MARKUP - 1) * Math.max(0, p.worth - p.uninsured));
// Insurance pays on the worth investments haven't added since the last burn: otherwise investing
// $5,000 (+$6,250 worth) and burning would pay $10,000, doubling your money every cycle.
export const burnPayout = (p: Property) => Math.round(Math.max(0, p.worth - p.uninsured) * BURN_MARKUP);
// One insurance claim per ownership (backend rules.rs claimed_message): after burning a property, its
// owner can't burn it again while they own it, even repaired. Any change of owner clears the claim.
export const insuranceClaimedError = (p: Property) =>
    `You already claimed the insurance on ${p.address}: it can't be burnt again while you own it.`;
// Why it can't be burnt yet (the server's message, with the real time left as m:ss, rounded up), or null.
export function burnWaitError(p: Property, now: number): string | null {
    const left = p.burnable_at ? Math.ceil((Date.parse(p.burnable_at) - now) / 1000) : 0;
    if (left <= 0) return null;
    const time = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
    return `Insurance waiting period: you can burn ${p.address} in ${time} (owners must hold a property ${BURN_WAIT_GAME_HOURS} in-game hours first).`;
}
export const buyPrice = (p: Property, nearby: boolean) => Math.round(nearby ? p.worth * (1 - NEARBY_DISCOUNT) : p.worth);
// Chance that burning this property (again) makes the bank foreclose on it.
export const foreclosureChance = (p: Property) => (p.burns + 1 >= FORECLOSURE_FROM_BURN ? FORECLOSURE_CHANCE : 0);
// Chance of jail for a player who now has `foreclosures` foreclosures.
export const jailChance = (foreclosures: number) =>
    foreclosures < JAIL_FROM_FORECLOSURE ? 0 : Math.min(1, JAIL_BASE_CHANCE + JAIL_CHANCE_STEP * (foreclosures - JAIL_FROM_FORECLOSURE));

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const fail = (error: string): Result => ({ ok: false, error });

// ---- helpers: look things up and build the next state ----

const me = (s: GameState) => s.players.find((p) => p.id === s.meId)!;
const playerById = (s: GameState, id: string) => s.players.find((p) => p.id === id);
const propertyById = (s: GameState, id: number) => s.properties.find((p) => p.id === id);
const setProperty = (s: GameState, id: number, changes: Partial<Property>): GameState => ({
    ...s,
    properties: s.properties.map((p) => (p.id === id ? { ...p, ...changes } : p)),
});
const setPlayer = (s: GameState, id: string, changes: Partial<Player> | ((p: Player) => Partial<Player>)): GameState => ({
    ...s,
    players: s.players.map((p) => (p.id === id ? { ...p, ...(typeof changes === "function" ? changes(p) : changes) } : p)),
});
export const addNews = (s: GameState, kind: NewsKind, text: string): GameState => ({
    ...s,
    news: [...s.news, { id: (s.news.at(-1)?.id ?? 0) + 1, kind, text, at: Date.now() }],
});

// The checks shared by every action on a property you own.
function ownedByMe(s: GameState, id: number): Property | string {
    const p = propertyById(s, id);
    if (!p) return "That property doesn't exist.";
    if (p.foreclosed) return `${p.address} was foreclosed: it's off the market for good.`;
    if (p.owned_by !== s.meId) return `You don't own ${p.address}.`;
    return p;
}

// Same, for actions that would change hands or value under a running auction (sell, burn, transfer, a second auction).
function ownedByMeNotAuctioned(s: GameState, id: number): Property | string {
    const p = ownedByMe(s, id);
    if (typeof p !== "string" && p.on_auction) return `${p.address} is up for auction until it closes.`;
    return p;
}

// ---- actions (all by the current player, `meId`) ----

export function buy(s: GameState, id: number, nearby: boolean): Result {
    const p = propertyById(s, id);
    if (!p) return fail("That property doesn't exist.");
    if (p.foreclosed) return fail(`${p.address} was foreclosed: it's off the market for good.`);
    if (p.owned_by === s.meId) return fail(`You already own ${p.address}.`);
    if (p.owned_by !== null) return fail(`${p.address} isn't on the market.`);
    const price = buyPrice(p, nearby);
    const buyer = me(s);
    if (buyer.balance < price) return fail(`Not enough money: ${p.address} costs ${usd(price)}.`);
    let next = setProperty(s, id, { owned_by: s.meId, insurance_claimed: false });
    next = setPlayer(next, s.meId, { balance: buyer.balance - price });
    next = addNews(next, "sale", `${buyer.name} bought ${p.address} for ${usd(price)}.`);
    return { ok: true, state: next, message: `Bought ${p.address} for ${usd(price)}.` };
}

export function sell(s: GameState, id: number): Result {
    const p = ownedByMeNotAuctioned(s, id);
    if (typeof p === "string") return fail(p);
    const price = sellPrice(p);
    const seller = me(s);
    let next = setProperty(s, id, { owned_by: null, insurance_claimed: false });
    next = setPlayer(next, s.meId, { balance: seller.balance + price });
    next = addNews(next, "sale", `${seller.name} sold ${p.address} for ${usd(price)}.`);
    return { ok: true, state: next, message: `Sold ${p.address} for ${usd(price)}.` };
}

export function burn(s: GameState, id: number, rng: Rng, now = Date.now()): Result {
    const p = ownedByMeNotAuctioned(s, id);
    if (typeof p === "string") return fail(p);
    const owner = me(s);
    if (isJailed(owner)) return fail(JAIL_MESSAGE);
    // Before "already burnt": repairing it wouldn't help.
    if (p.insurance_claimed) return fail(insuranceClaimedError(p));
    if (p.status_health === HEALTH.DISREPAIR) return fail(`${p.address} is already burnt: invest to repair it first.`);
    const wait = burnWaitError(p, now);
    if (wait) return fail(wait);
    const burns = p.burns + 1;

    if (rng() < foreclosureChance(p)) {
        // The bank seizes it: no payout, no owner, and off the market for good.
        const foreclosures = owner.foreclosures + 1;
        let next = setProperty(s, id, { owned_by: null, foreclosed: true, burns, status_health: HEALTH.DISREPAIR, uninsured: 0, insurance_claimed: false });
        next = setPlayer(next, s.meId, { foreclosures });
        next = addNews(next, "foreclosure", `The bank foreclosed on ${p.address} after ${owner.name} burned it ${burns} times.`);
        let message = `The bank foreclosed on ${p.address}: no insurance payout, and it's off the market for good.`;
        if (rng() < jailChance(foreclosures)) {
            next = setPlayer(next, s.meId, { status: PLAYER_STATUS.JAILED });
            next = addNews(next, "jail", `${owner.name} went to jail after ${foreclosures} foreclosures.`);
            message += " You're going to jail.";
        }
        return { ok: true, state: next, message };
    }

    const payout = burnPayout(p);
    let next = setProperty(s, id, { burns, status_health: HEALTH.DISREPAIR, worth: Math.round(p.worth * BURNT_WORTH), uninsured: 0, insurance_claimed: true });
    next = setPlayer(next, s.meId, { balance: owner.balance + payout });
    next = addNews(next, "burn", `${owner.name} burned ${p.address} and collected ${usd(payout)} in insurance.`);
    return { ok: true, state: next, message: `Burned ${p.address} and collected ${usd(payout)} in insurance.` };
}

// Repairs a burnt property (back to Intact) and raises its worth; Enhanced once vested >= half its worth.
export function invest(s: GameState, id: number): Result {
    const p = ownedByMeNotAuctioned(s, id);
    if (typeof p === "string") return fail(p);
    const owner = me(s);
    if (owner.balance < INVEST_STEP) return fail(`Not enough money: investing costs ${usd(INVEST_STEP)}.`);
    const vested = p.vested + INVEST_STEP;
    const added = Math.round(INVEST_STEP * INVEST_RETURN);
    const worth = p.worth + added;
    const health = vested >= worth / 2 ? HEALTH.ENHANCED : HEALTH.INTACT;
    let next = setProperty(s, id, { vested, worth, uninsured: p.uninsured + added, status_health: health });
    next = setPlayer(next, s.meId, { balance: owner.balance - INVEST_STEP });
    const repaired = p.status_health === HEALTH.DISREPAIR ? " and repaired it" : "";
    return { ok: true, state: next, message: `Invested ${usd(INVEST_STEP)} in ${p.address}${repaired}: now worth ${usd(worth)}.` };
}

export function transfer(s: GameState, id: number, toId: string): Result {
    const p = ownedByMeNotAuctioned(s, id);
    if (typeof p === "string") return fail(p);
    const from = me(s);
    if (isJailed(from)) return fail(JAIL_MESSAGE);
    const to = playerById(s, toId);
    if (!to || to.id === s.meId) return fail("Pick another player to transfer to.");
    let next = setProperty(s, id, { owned_by: to.id, insurance_claimed: false });
    next = addNews(next, "transfer", `${from.name} transferred ${p.address} to ${to.name}.`);
    return { ok: true, state: next, message: `Transferred ${p.address} to ${to.name}.` };
}

// Putting your property up for auction (the auction window runs the bidding and calls settleAuction).
export function startAuction(s: GameState, id: number): Result {
    const p = ownedByMeNotAuctioned(s, id);
    if (typeof p === "string") return fail(p);
    const seller = me(s);
    if (isJailed(seller)) return fail(JAIL_MESSAGE);
    const next = addNews(setProperty(s, id, { on_auction: true }), "auction", `${seller.name} put ${p.address} up for auction.`);
    return { ok: true, state: next, message: `${p.address} is up for auction.` };
}

// A rival's bid: every bid goes in the news (auctions are public only).
export function recordBid(s: GameState, id: number, bidderId: string, amount: number): GameState {
    const p = propertyById(s, id);
    const bidder = playerById(s, bidderId);
    if (!p || !bidder) return s;
    return addNews(s, "auction", `${bidder.name} bid ${usd(amount)} on ${p.address}.`);
}

// End of an auction: the top bidder pays the seller (the current owner) and gets the property.
export function settleAuction(s: GameState, id: number, winnerId: string | null, amount: number): Result {
    const p = propertyById(s, id);
    if (!p || !p.on_auction || p.owned_by === null) return fail("That property is no longer up for auction.");
    // The owner can't change during the auction (sell, burn and transfer are locked), so the owner is the seller.
    const seller = playerById(s, p.owned_by)!;
    const winner = winnerId ? playerById(s, winnerId) : undefined;
    const closed = setProperty(s, id, { on_auction: false });
    if (!winner) {
        const next = addNews(closed, "auction", `The auction for ${p.address} closed with no bids.`);
        return { ok: true, state: next, message: `No bids: you keep ${p.address}.` };
    }
    if (winner.balance < amount) {
        const next = addNews(closed, "auction", `The auction for ${p.address} fell through: ${winner.name} couldn't pay.`);
        return { ok: true, state: next, message: `${winner.name} couldn't cover ${usd(amount)}: you keep ${p.address}.` };
    }
    let next = setProperty(closed, id, { owned_by: winner.id, insurance_claimed: false });
    next = setPlayer(next, winner.id, (w) => ({ balance: w.balance - amount }));
    next = setPlayer(next, seller.id, (w) => ({ balance: w.balance + amount }));
    next = addNews(next, "sale", `${winner.name} won ${p.address} at auction for ${usd(amount)}.`);
    return { ok: true, state: next, message: `Sold to ${winner.name} for ${usd(amount)}.` };
}

export function callSitdown(s: GameState, memberIds: string[]): Result {
    const caller = me(s);
    if (isJailed(caller)) return fail(JAIL_MESSAGE);
    const members = memberIds.map((id) => playerById(s, id)).filter((p): p is Player => !!p && p.id !== s.meId);
    if (members.length < MIN_SITDOWN_PLAYERS) return fail(`A sitdown needs at least ${MIN_SITDOWN_PLAYERS} other players.`);
    const jailed = members.filter(isJailed);
    if (jailed.length) return fail(`${jailed.map((p) => p.name).join(", ")} ${jailed.length === 1 ? "is" : "are"} in jail and can't join a sitdown.`);
    const names = members.map((p) => p.name);
    const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : names[0];
    const next = addNews(s, "sitdown", `${caller.name} called a sitdown with ${list}.`);
    return { ok: true, state: next, message: `Sitdown started with ${list}.` };
}

// ---- crews (clans): create, invite (joins or merges), leave / dissolve, kick ----

const setCrews = (s: GameState, crews: Crew[], crewInvites = s.crewInvites): GameState => ({ ...s, crews, crewInvites });
// "the Lupertazzi crew", but just "The Bada Bing" when the name already starts with "The".
const theCrew = (name: string): string => (/^the\s/i.test(name) ? name : `the ${name} crew`);

export function createCrew(s: GameState, name: string, id: string): Result {
    const founder = me(s);
    const trimmed = name.trim().replace(/\s+/g, " ");
    if (!trimmed) return fail("Give your crew a name.");
    if (trimmed.length > MAX_CREW_NAME) return fail(`Crew names are at most ${MAX_CREW_NAME} characters.`);
    const existing = crewOf(s, s.meId);
    if (existing) return fail(`You're already in ${theCrew(existing.name)}.`);
    if (s.crews.some((c) => c.name.toLowerCase() === trimmed.toLowerCase())) return fail(`There's already a crew called ${trimmed}.`);
    let next = setCrews(s, [...s.crews, { id, name: trimmed, capoId: s.meId, memberIds: [s.meId] }]);
    next = addNews(next, "crew", `${founder.name} founded ${theCrew(trimmed)}.`);
    return { ok: true, state: next, message: `You founded ${trimmed}. You're its Capo.` };
}

// Only a capo invites. The answer comes later (acceptCrewInvite).
export function inviteToCrew(s: GameState, playerId: string): Result {
    const crew = crewOf(s, s.meId);
    if (!crew) return fail("Create a crew first.");
    if (crew.capoId !== s.meId) return fail("Only your crew's Capo can invite players.");
    const target = playerById(s, playerId);
    if (!target || target.id === s.meId) return fail("Pick another player to invite.");
    if (crew.memberIds.includes(target.id)) return fail(`${target.name} is already in ${crew.name}.`);
    if (s.crewInvites.some((i) => i.crewId === crew.id && i.playerId === target.id)) return fail(`${target.name} already has an invite.`);
    const theirs = crewOf(s, target.id);
    const merge = theirs?.capoId === target.id ? ` If they accept, ${theirs.name} merges into ${crew.name}.` : "";
    return { ok: true, state: setCrews(s, s.crews, [...s.crewInvites, { crewId: crew.id, playerId: target.id }]), message: `Invite sent to ${target.name}.${merge}` };
}

// The invited player accepts. A capo brings their whole crew (merged into the inviting crew, whose
// capo stays capo; theirs is dissolved); a member of another crew leaves it first.
export function acceptCrewInvite(s: GameState, crewId: string, playerId: string): Result {
    if (!s.crewInvites.some((i) => i.crewId === crewId && i.playerId === playerId)) return fail("That invite is gone.");
    const invites = s.crewInvites.filter((i) => !(i.crewId === crewId && i.playerId === playerId));
    const crew = s.crews.find((c) => c.id === crewId);
    const target = playerById(s, playerId);
    if (!crew || !target) return { ok: true, state: setCrews(s, s.crews, invites), message: "The invite expired." };
    const theirs = crewOf(s, target.id);

    if (theirs && theirs.capoId === target.id) {
        const merged = { ...crew, memberIds: [...crew.memberIds, ...theirs.memberIds.filter((id) => !crew.memberIds.includes(id))] };
        let next = setCrews(
            s,
            s.crews.filter((c) => c.id !== theirs.id).map((c) => (c.id === crew.id ? merged : c)),
            invites.filter((i) => i.crewId !== theirs.id),
        );
        next = addNews(next, "crew", `${target.name} merged ${theCrew(theirs.name)} into ${crew.name}.`);
        return { ok: true, state: next, message: `${theirs.name} merged into ${crew.name}.` };
    }
    const crews = s.crews
        .map((c) => (c.id === theirs?.id ? { ...c, memberIds: c.memberIds.filter((id) => id !== target.id) } : c))
        .map((c) => (c.id === crew.id ? { ...c, memberIds: [...c.memberIds, target.id] } : c));
    const next = addNews(setCrews(s, crews, invites), "crew", `${target.name} joined ${theCrew(crew.name)}.`);
    return { ok: true, state: next, message: `${target.name} joined ${crew.name}.` };
}

// A member leaves; the capo leaving dissolves the crew.
export function leaveCrew(s: GameState): Result {
    const crew = crewOf(s, s.meId);
    if (!crew) return fail("You're not in a crew.");
    const name = me(s).name;
    if (crew.capoId === s.meId) {
        const next = addNews(setCrews(s, s.crews.filter((c) => c.id !== crew.id), s.crewInvites.filter((i) => i.crewId !== crew.id)), "crew", `${name} dissolved ${theCrew(crew.name)}.`);
        return { ok: true, state: next, message: `You dissolved ${crew.name}.` };
    }
    const crews = s.crews.map((c) => (c.id === crew.id ? { ...c, memberIds: c.memberIds.filter((id) => id !== s.meId) } : c));
    return { ok: true, state: addNews(setCrews(s, crews), "crew", `${name} left ${theCrew(crew.name)}.`), message: `You left ${crew.name}.` };
}

export function kickFromCrew(s: GameState, playerId: string): Result {
    const crew = crewOf(s, s.meId);
    if (!crew || crew.capoId !== s.meId) return fail("Only your crew's Capo can kick players.");
    const target = playerById(s, playerId);
    if (!target || target.id === s.meId || !crew.memberIds.includes(target.id)) return fail("They're not in your crew.");
    const crews = s.crews.map((c) => (c.id === crew.id ? { ...c, memberIds: c.memberIds.filter((id) => id !== target.id) } : c));
    const next = addNews(setCrews(s, crews), "crew", `${me(s).name} kicked ${target.name} out of ${theCrew(crew.name)}.`);
    return { ok: true, state: next, message: `Kicked ${target.name} out of ${crew.name}.` };
}


// ---- end of the game ----

// Runs an action only while the game is on: not before Play, not once it's over.
export function play(s: GameState, run: (s: GameState) => Result): Result {
    if (s.started === false) return fail(NOT_STARTED_MESSAGE);
    return s.over ? fail(GAME_OVER_MESSAGE) : run(s);
}

// Play: a dev game that opened not started begins.
export function startGame(s: GameState): Result {
    if (s.started !== false) return fail("The game has already started.");
    return { ok: true, state: { ...s, started: true }, message: "The game has started." };
}

// Time ran out, or the current player flipped (left the game): the game is over for them. Not
// before the game has started (Flip only works once started).
export function endGame(s: GameState, reason: GameOver["reason"], at: number): Result {
    if (s.started === false) return fail(NOT_STARTED_MESSAGE);
    if (s.over) return fail(GAME_OVER_MESSAGE);
    const message = reason === "time" ? "Time's up: the game is over." : "You flipped: you're out of the game.";
    return { ok: true, state: { ...s, over: { reason, at } }, message };
}

export type Standing = {
    player: Player;
    properties: number;
    portfolio: number; // worth of the properties they own
    netWorth: number;  // cash + portfolio
    rank: number;      // 1 = first; equal net worth shares a rank ("1, 2, 2, 4")
    out?: "flipped" | "debt"; // left the game before the end
};

// Everyone ranked by net worth (cash + property value), highest first; ties by name.
// Foreclosed properties have no owner, so they count for nobody.
export function standings(players: Player[], properties: Property[]): Standing[] {
    const rows = players
        .map((player) => {
            const owned = properties.filter((p) => p.owned_by === player.id);
            const portfolio = owned.reduce((sum, p) => sum + p.worth, 0);
            return { player, properties: owned.length, portfolio, netWorth: player.balance + portfolio, rank: 0 };
        })
        .sort((a, b) => b.netWorth - a.netWorth || compareNames(a.player.name, b.player.name));
    return rows.map((r) => ({ ...r, rank: rows.findIndex((o) => o.netWorth === r.netWorth) + 1 }));
}

// What a property pays its owner every INCOME_INTERVAL_SECONDS online (burnt or foreclosed: nothing).
export function incomePerTick(p: Property): number {
    return p.status_health === HEALTH.DISREPAIR || p.foreclosed ? 0 : Math.round(p.worth * INCOME_RATE);
}
