import { describe, expect, test } from "bun:test";
import { HEALTH } from "@/entities/property/property";
import { PLAYER_STATUS, type Player } from "@/entities/player/player";
import type { Property } from "@/entities/property/property";
import * as rules from "./rules";
import type { GameState, Result } from "./rules";

const ME = "me";
const TONY = "tony";
const SIL = "sil";
const PAULIE = "paulie";

const player = (id: string, name: string, extra: Partial<Player> = {}): Player => ({
    id, name, balance: 100_000, role: "Made Man" as Player["role"], status: PLAYER_STATUS.ACTIVE, foreclosures: 0, ...extra,
});
const property = (id: number, owned_by: string | null, extra: Partial<Property> = {}): Property => ({
    id, address: `${id} Test St`, owned_by, worth: 20_000, status_health: HEALTH.INTACT,
    game_id: "dev", details: null, listed_at: null,
    vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...extra,
});
const game = (properties: Property[], players: Player[] = []): GameState => ({
    meId: ME,
    players: [player(ME, "Antonio Alto"), player(TONY, "Tony Soprano"), player(SIL, "Silvio Dante"), player(PAULIE, "Paulie Walnuts"), ...players],
    properties,
    news: [],
    crews: [],
    crewInvites: [],
});
// A scripted Rng: returns the given rolls in order.
const rolls = (...values: number[]) => () => values.shift() ?? 0.99;

const ok = (r: Result) => {
    if (!r.ok) throw new Error(`expected ok, got: ${r.error}`);
    return r.state;
};
const err = (r: Result) => {
    if (r.ok) throw new Error(`expected an error, got: ${r.message}`);
    return r.error;
};
const meOf = (s: GameState) => s.players.find((p) => p.id === ME)!;
const prop = (s: GameState, id: number) => s.properties.find((p) => p.id === id)!;

describe("buy", () => {
    test("pays the worth, or 10% less when close by, and posts a sale", () => {
        const s = game([property(1, null), property(2, null)]);
        const a = ok(rules.buy(s, 1, false));
        expect(prop(a, 1).owned_by).toBe(ME);
        expect(meOf(a).balance).toBe(80_000);
        expect(a.news.at(-1)!.kind).toBe("sale");
        expect(meOf(ok(rules.buy(s, 2, true))).balance).toBe(82_000);
    });
    test("refuses owned, foreclosed or unaffordable properties", () => {
        const s = game([property(1, TONY), property(2, null, { foreclosed: true }), property(3, null, { worth: 500_000 })]);
        expect(err(rules.buy(s, 1, false))).toContain("isn't on the market");
        expect(err(rules.buy(s, 2, false))).toContain("foreclosed");
        expect(err(rules.buy(s, 3, false))).toContain("Not enough money");
    });
    test("works in jail", () => {
        const s = game([property(1, null)]);
        s.players[0] = player(ME, "Antonio Alto", { status: PLAYER_STATUS.JAILED });
        expect(prop(ok(rules.buy(s, 1, false)), 1).owned_by).toBe(ME);
    });
});

describe("sell", () => {
    test("pays worth x 1.3 and puts it back on the market", () => {
        const a = ok(rules.sell(game([property(1, ME)]), 1));
        expect(meOf(a).balance).toBe(126_000);
        expect(prop(a, 1).owned_by).toBeNull();
    });
    test("only your own properties", () => {
        expect(err(rules.sell(game([property(1, TONY)]), 1))).toContain("don't own");
    });
    // The exploit: investing everything into one property and selling it paid +62% at once.
    test("doesn't mark up the worth investments added since the last burn", () => {
        let s = game([property(1, ME, { worth: 10_000 })]);
        expect(rules.sellPrice(prop(s, 1))).toBe(13_000); // never invested: 1.3x
        s = ok(rules.invest(ok(rules.invest(s, 1)), 1));
        expect(prop(s, 1)).toMatchObject({ worth: 22_500, uninsured: 12_500 });
        const quote = rules.sellPrice(prop(s, 1)); // the right panel's "Sell +$X"
        expect(quote).toBe(25_500); // 22,500 + 0.3 x 10,000
        const a = ok(rules.sell(s, 1));
        expect(meOf(a).balance - meOf(s).balance).toBe(quote);
        expect(meOf(a).balance).toBe(100_000 - 10_000 + 25_500);
    });
    test("after a burn the markup applies to all of the burnt worth", () => {
        const s = ok(rules.invest(ok(rules.invest(game([property(1, ME, { worth: 10_000 })]), 1)), 1));
        const burnt = prop(ok(rules.burn(s, 1, rolls(0.99))), 1);
        expect(burnt).toMatchObject({ worth: 5_625, uninsured: 0 });
        expect(rules.sellPrice(burnt)).toBe(7_313); // 5,625 + round(1,687.5)
    });
    test("the markup is never negative", () => {
        expect(rules.sellPrice(property(1, ME, { worth: 5_000, uninsured: 6_250 }))).toBe(5_000);
    });
});

describe("burn", () => {
    test("pays worth x 1.2, keeps it burnt at 25% worth, and counts the burn", () => {
        const a = ok(rules.burn(game([property(1, ME)]), 1, rolls(0)));
        expect(meOf(a).balance).toBe(124_000);
        expect(prop(a, 1)).toMatchObject({ owned_by: ME, status_health: HEALTH.DISREPAIR, worth: 5_000, burns: 1, insurance_claimed: true });
        expect(a.news.at(-1)!.kind).toBe("burn");
    });
    test("can't burn a burnt property until it's repaired", () => {
        const s = game([property(1, ME, { status_health: HEALTH.DISREPAIR })]);
        expect(err(rules.burn(s, 1, rolls(0)))).toContain("already burnt");
    });
    test("no foreclosure risk before the 4th burn, even on a 0 roll", () => {
        const a = ok(rules.burn(game([property(1, ME, { burns: 2 })]), 1, rolls(0)));
        expect(prop(a, 1).foreclosed).toBe(false);
    });
    test("from the 4th burn: 50% foreclosure, with no payout", () => {
        const s = game([property(1, ME, { burns: 3 })]);
        const safe = ok(rules.burn(s, 1, rolls(0.5)));
        expect(prop(safe, 1).foreclosed).toBe(false);
        const seized = ok(rules.burn(s, 1, rolls(0.49, 0.99)));
        expect(prop(seized, 1)).toMatchObject({ owned_by: null, foreclosed: true, burns: 4 });
        expect(meOf(seized)).toMatchObject({ balance: 100_000, foreclosures: 1 });
        expect(seized.news.at(-1)!.kind).toBe("foreclosure");
    });
    test("refused in jail", () => {
        const s = game([property(1, ME)]);
        s.players[0] = player(ME, "Antonio Alto", { status: PLAYER_STATUS.JAILED });
        expect(err(rules.burn(s, 1, rolls(0)))).toBe(rules.JAIL_MESSAGE);
    });
});

describe("jail", () => {
    test("chance: 0 before the 5th foreclosure, then 50%, +15% each, capped at 100%", () => {
        expect([4, 5, 6, 7, 8, 9, 12].map(rules.jailChance)).toEqual([0, 0.5, 0.65, 0.8, 0.95, 1, 1]);
    });
    test("a 5th foreclosure sends you to jail on a roll under 50%", () => {
        const s = game([property(1, ME, { burns: 3 })]);
        s.players[0] = player(ME, "Antonio Alto", { foreclosures: 4 });
        const free = ok(rules.burn(s, 1, rolls(0, 0.5)));
        expect(meOf(free)).toMatchObject({ foreclosures: 5, status: PLAYER_STATUS.ACTIVE });
        const jailed = ok(rules.burn(s, 1, rolls(0, 0.49)));
        expect(meOf(jailed).status).toBe(PLAYER_STATUS.JAILED);
        expect(jailed.news.at(-1)!.kind).toBe("jail");
    });
    test("blocks transfers, auctions and sitdowns, but not buy / invest / sell", () => {
        const s = game([property(1, ME), property(2, ME), property(3, null)]);
        s.players[0] = player(ME, "Antonio Alto", { status: PLAYER_STATUS.JAILED });
        expect(err(rules.transfer(s, 1, TONY))).toBe(rules.JAIL_MESSAGE);
        expect(err(rules.startAuction(s, 1))).toBe(rules.JAIL_MESSAGE);
        expect(err(rules.callSitdown(s, [TONY, SIL]))).toBe(rules.JAIL_MESSAGE);
        ok(rules.invest(s, 1));
        ok(rules.sell(s, 2));
        ok(rules.buy(s, 3, false));
    });
    test("jailed players can't be invited to a sitdown", () => {
        const s = game([]);
        s.players[1] = player(TONY, "Tony Soprano", { status: PLAYER_STATUS.JAILED });
        expect(err(rules.callSitdown(s, [TONY, SIL]))).toContain("Tony Soprano is in jail");
    });
});

// The exploit: invest everything, burn, repeat doubled your money. Investment since the last burn isn't
// insured; the right panel's "Burn (Collect Insurance)" quote is burnPayout, so it must match the payout.
describe("insurance waiting period", () => {
    // The server sets burnable_at (BURN_WAIT_GAME_HOURS after the owner got it); same message as rules.rs.
    const NOW = Date.parse("2026-11-11T20:00:00Z");
    const at = (secs: number) => new Date(NOW + secs * 1000).toISOString();
    test("refused until burnable_at, with the real time left as m:ss (rounded up), then allowed", () => {
        const s = game([property(1, ME, { burnable_at: at(84) })]);
        expect(err(rules.burn(s, 1, rolls(0.99), NOW))).toBe(
            "Insurance waiting period: you can burn 1 Test St in 1:24 (owners must hold a property 2 in-game hours first).",
        );
        expect(err(rules.burn(s, 1, rolls(0.99), NOW + 83_500))).toContain(" in 0:01 ");
        expect(meOf(ok(rules.burn(s, 1, rolls(0.99), NOW + 84_000))).balance).toBe(124_000);
    });
    test("no burnable_at (dev games, no game hours): no wait", () => {
        expect(rules.burnWaitError(property(1, ME), NOW)).toBeNull();
        expect(rules.burnWaitError(property(1, ME, { burnable_at: null }), NOW)).toBeNull();
        expect(ok(rules.burn(game([property(1, ME)]), 1, rolls(0.99), NOW))).toBeDefined();
    });
});

describe("burn insurance", () => {
    const quoteThenBurn = (s: GameState) => {
        const quote = rules.burnPayout(prop(s, 1));
        const before = meOf(s).balance;
        const a = ok(rules.burn(s, 1, rolls(0.99)));
        expect(meOf(a).balance - before).toBe(quote);
        return { a, quote };
    };
    test("a $10,000 lot, $5k invested twice: the burn pays on the $10,000, then (next owner) on the burnt worth", () => {
        let s = game([property(1, ME, { worth: 10_000 })]);
        expect(rules.burnPayout(prop(s, 1))).toBe(12_000);
        s = ok(rules.invest(ok(rules.invest(s, 1)), 1));
        expect(prop(s, 1)).toMatchObject({ worth: 22_500, uninsured: 12_500 });
        const first = quoteThenBurn(s);
        expect(first.quote).toBe(12_000);
        expect(meOf(first.a).balance).toBe(100_000 - 10_000 + 12_000);
        expect(prop(first.a, 1)).toMatchObject({ worth: 5_625, uninsured: 0, status_health: HEALTH.DISREPAIR });

        const repaired = ok(rules.invest(first.a, 1));
        expect(prop(repaired, 1)).toMatchObject({ worth: 11_875, uninsured: 6_250, status_health: HEALTH.ENHANCED }); // repaired; vested 15,000 >= half
        expect(rules.burnPayout(prop(repaired, 1))).toBe(6_750); // 1.2 x 5,625, for a later owner
    });
    test("a foreclosure resets it too", () => {
        const a = ok(rules.burn(game([property(1, ME, { burns: 3, uninsured: 6_250 })]), 1, rolls(0, 0.99)));
        expect(prop(a, 1)).toMatchObject({ foreclosed: true, uninsured: 0 });
    });
    test("it stays with the property when it's given away", () => {
        const s = game([property(1, ME, { worth: 22_500, uninsured: 12_500 })]);
        const given = prop(ok(rules.transfer(s, 1, TONY)), 1);
        expect(given).toMatchObject({ owned_by: TONY, uninsured: 12_500 });
        expect(rules.burnPayout(given)).toBe(12_000);
    });
    test("never negative", () => {
        expect(rules.burnPayout(property(1, ME, { worth: 5_000, uninsured: 6_250 }))).toBe(0);
    });
});

// One insurance claim per ownership (backend rules.rs, economy.md §2f): repair-then-reburn is gone.
describe("one insurance claim per ownership", () => {
    const refused = "You already claimed the insurance on 1 Test St: it can't be burnt again while you own it.";
    test("after a burn its owner can't burn it again, burnt or repaired", () => {
        const burnt = ok(rules.burn(game([property(1, ME)]), 1, rolls(0.99)));
        expect(err(rules.burn(burnt, 1, rolls(0.99)))).toBe(refused);
        const repaired = ok(rules.invest(burnt, 1));
        expect(prop(repaired, 1).insurance_claimed).toBe(true);
        expect(err(rules.burn(repaired, 1, rolls(0.99)))).toBe(refused);
    });
    test("every change of owner clears it", () => {
        const claimed = { insurance_claimed: true };
        expect(prop(ok(rules.transfer(game([property(1, ME, claimed)]), 1, TONY)), 1).insurance_claimed).toBe(false);
        expect(prop(ok(rules.sell(game([property(1, ME, claimed)]), 1)), 1).insurance_claimed).toBe(false);
        expect(prop(ok(rules.buy(game([property(1, null, claimed)]), 1, false)), 1).insurance_claimed).toBe(false);
        const seized = ok(rules.burn(game([property(1, ME, { burns: 3 })]), 1, rolls(0, 0.99)));
        expect(prop(seized, 1)).toMatchObject({ foreclosed: true, owned_by: null, insurance_claimed: false });
    });
});

describe("invest", () => {
    test("spends $5,000, adds $6,250 of worth, and repairs a burnt property", () => {
        const a = ok(rules.invest(game([property(1, ME, { status_health: HEALTH.DISREPAIR, worth: 5_000 })]), 1));
        expect(meOf(a).balance).toBe(95_000);
        expect(prop(a, 1)).toMatchObject({ worth: 11_250, vested: 5_000, status_health: HEALTH.INTACT });
    });
    test("Enhanced once vested reaches half the worth", () => {
        const s = game([property(1, ME, { vested: 10_000, worth: 25_000 })]);
        expect(prop(ok(rules.invest(s, 1)), 1).status_health).toBe(HEALTH.INTACT); // vested 15,000 < 31,250 / 2
        s.properties[0] = property(1, ME, { vested: 12_000, worth: 25_000 });
        expect(prop(ok(rules.invest(s, 1)), 1).status_health).toBe(HEALTH.ENHANCED); // vested 17,000 >= 31,250 / 2
    });
    test("needs $5,000", () => {
        const s = game([property(1, ME)]);
        s.players[0] = player(ME, "Antonio Alto", { balance: 4_999 });
        expect(err(rules.invest(s, 1))).toContain("Not enough money");
    });
});

describe("transfer, auction, sitdown", () => {
    test("transfer gives the property away and posts it", () => {
        const a = ok(rules.transfer(game([property(1, ME)]), 1, TONY));
        expect(prop(a, 1).owned_by).toBe(TONY);
        expect(a.news.at(-1)!.text).toContain("transferred");
    });
    test("an auction locks the property: no sell, burn, transfer or second auction until it closes", () => {
        const s = ok(rules.startAuction(game([property(1, ME)]), 1));
        expect(s.news.at(-1)!.text).toBe("Antonio Alto put 1 Test St up for auction.");
        expect(prop(s, 1).on_auction).toBe(true);
        for (const r of [rules.sell(s, 1), rules.burn(s, 1, rolls(0)), rules.transfer(s, 1, TONY), rules.startAuction(s, 1), rules.invest(s, 1)]) {
            expect(err(r)).toContain("up for auction");
        }
        expect(prop(ok(rules.settleAuction(s, 1, null, 0)), 1).on_auction).toBe(false);
    });
    test("invest waits for the property's auction to close", () => {
        expect(err(rules.invest(game([property(1, ME, { on_auction: true })]), 1))).toContain("up for auction until it closes");
    });
    test("income: 1% of worth per tick, nothing while burnt", () => {
        expect(rules.incomePerTick(property(1, ME, { worth: 64_380 }))).toBe(644);
        expect(rules.incomePerTick(property(1, ME, { worth: 64_380, status_health: HEALTH.DISREPAIR }))).toBe(0);
    });
    test("settling needs a running auction", () => {
        expect(err(rules.settleAuction(game([property(1, ME)]), 1, TONY, 30_000))).toContain("no longer up for auction");
    });
    test("a winner who can't pay: the sale falls through and the seller keeps it", () => {
        const s = game([property(1, ME, { on_auction: true })]);
        s.players[1] = player(TONY, "Tony Soprano", { balance: 1_000 });
        const a = ok(rules.settleAuction(s, 1, TONY, 30_000));
        expect(prop(a, 1)).toMatchObject({ owned_by: ME, on_auction: false });
    });
    test("auction: the winner pays the seller and gets the property", () => {
        const a = ok(rules.settleAuction(game([property(1, ME, { on_auction: true })]), 1, TONY, 30_000));
        expect(prop(a, 1).owned_by).toBe(TONY);
        expect(a.players.find((p) => p.id === TONY)!.balance).toBe(70_000);
        expect(meOf(a).balance).toBe(130_000);
    });
    test("auction with no bids changes nothing but the news", () => {
        const s = game([property(1, ME, { on_auction: true })]);
        const a = ok(rules.settleAuction(s, 1, null, 0));
        expect(prop(a, 1)).toMatchObject({ owned_by: ME, on_auction: false });
        expect(a.news.at(-1)!.text).toContain("no bids");
    });
    test("every bid goes in the news (auctions are public)", () => {
        const s = game([property(1, ME)]);
        expect(rules.recordBid(s, 1, TONY, 25_000).news.at(-1)!.text).toBe("Tony Soprano bid $25,000 on 1 Test St.");
    });
    test("sitdown needs two other players", () => {
        expect(err(rules.callSitdown(game([]), [TONY]))).toContain("at least 2");
        expect(ok(rules.callSitdown(game([]), [TONY, SIL, PAULIE])).news.at(-1)!.text).toBe(
            "Antonio Alto called a sitdown with Tony Soprano, Silvio Dante and Paulie Walnuts.",
        );
    });
});

describe("crews", () => {
    const crewNamed = (s: GameState, name: string) => s.crews.find((c) => c.name === name)!;

    test("everyone starts with no crew; creating one makes you its capo", () => {
        const s = game([]);
        expect(s.crews).toHaveLength(0);
        const a = ok(rules.createCrew(s, "  The   Bing  ", "c1"));
        expect(crewNamed(a, "The Bing")).toEqual({ id: "c1", name: "The Bing", capoId: ME, memberIds: [ME] });
        expect(a.news.at(-1)!.kind).toBe("crew");
        expect(err(rules.createCrew(a, "Another", "c2"))).toContain("already in The Bing");
        expect(err(rules.createCrew(s, "   ", "c3"))).toContain("name");
    });

    test("an invited player with no crew joins when they accept", () => {
        const s = ok(rules.createCrew(game([]), "The Bing", "c1"));
        const invited = ok(rules.inviteToCrew(s, TONY));
        expect(invited.crewInvites).toEqual([{ crewId: "c1", playerId: TONY }]);
        expect(err(rules.inviteToCrew(invited, TONY))).toContain("already has an invite");
        const joined = ok(rules.acceptCrewInvite(invited, "c1", TONY));
        expect(crewNamed(joined, "The Bing").memberIds).toEqual([ME, TONY]);
        expect(joined.crewInvites).toHaveLength(0);
    });

    test("inviting another crew's capo merges their crew into yours; the inviter stays capo", () => {
        let s = game([]);
        s = { ...s, crews: [{ id: "x", name: "Lupertazzi", capoId: TONY, memberIds: [TONY, SIL] }] };
        s = ok(rules.createCrew(s, "The Bing", "c1"));
        s = ok(rules.inviteToCrew(s, TONY));
        const merged = ok(rules.acceptCrewInvite(s, "c1", TONY));
        expect(merged.crews).toEqual([{ id: "c1", name: "The Bing", capoId: ME, memberIds: [ME, TONY, SIL] }]);
        expect(merged.news.at(-1)!.text).toContain("merged the Lupertazzi crew into The Bing");
    });

    test("a member of another crew leaves it to join", () => {
        let s = game([]);
        s = { ...s, crews: [{ id: "x", name: "Lupertazzi", capoId: TONY, memberIds: [TONY, SIL] }] };
        s = ok(rules.createCrew(s, "The Bing", "c1"));
        const a = ok(rules.acceptCrewInvite(ok(rules.inviteToCrew(s, SIL)), "c1", SIL));
        expect(crewNamed(a, "Lupertazzi").memberIds).toEqual([TONY]);
        expect(crewNamed(a, "The Bing").memberIds).toEqual([ME, SIL]);
    });

    test("only the capo invites or kicks; a member leaves; the capo leaving dissolves the crew", () => {
        let s = game([]);
        s = { ...s, crews: [{ id: "x", name: "Lupertazzi", capoId: TONY, memberIds: [TONY, ME] }] };
        expect(err(rules.inviteToCrew(s, SIL))).toContain("Only your crew's Capo");
        expect(err(rules.kickFromCrew(s, TONY))).toContain("Only your crew's Capo");
        expect(crewNamed(ok(rules.leaveCrew(s)), "Lupertazzi").memberIds).toEqual([TONY]);

        let mine = ok(rules.createCrew(game([]), "The Bing", "c1"));
        mine = ok(rules.acceptCrewInvite(ok(rules.inviteToCrew(mine, TONY)), "c1", TONY));
        expect(crewNamed(ok(rules.kickFromCrew(mine, TONY)), "The Bing").memberIds).toEqual([ME]);
        const pending = ok(rules.inviteToCrew(mine, SIL));
        const gone = ok(rules.leaveCrew(pending));
        expect(gone.crews).toHaveLength(0);
        expect(gone.crewInvites).toHaveLength(0);
        expect(err(rules.acceptCrewInvite(gone, "c1", SIL))).toContain("invite is gone");
    });
});

describe("end of the game", () => {
    test("endGame: time or flip; only once", () => {
        const s = ok(rules.endGame(game([]), "time", 1000));
        expect(s.over).toEqual({ reason: "time", at: 1000 });
        expect(err(rules.endGame(s, "flipped", 2000))).toBe(rules.GAME_OVER_MESSAGE);
        expect(ok(rules.endGame(game([]), "flipped", 5)).over?.reason).toBe("flipped");
    });

    test("play: every action is refused once the game is over", () => {
        const s = game([property(1, null)]);
        expect(ok(rules.play(s, (g) => rules.buy(g, 1, false))).players.find((p) => p.id === ME)!.balance).toBe(80_000);
        const over = ok(rules.endGame(s, "time", 0));
        expect(err(rules.play(over, (g) => rules.buy(g, 1, false)))).toBe("The game is over.");
    });

    test("standings: net worth = cash + property worth, highest first; ties share a rank", () => {
        const s = game(
            [property(1, ME), property(2, TONY), property(3, TONY), property(4, null, { foreclosed: true }), property(5, SIL)],
            [],
        );
        s.players = s.players.map((p) => (p.id === PAULIE ? { ...p, balance: 120_000 } : p));
        const rows = rules.standings(s.players, s.properties);
        // Tony 100k + 40k; Antonio, Paulie, Silvio all at 120k (by name)
        expect(rows.map((r) => [r.player.id, r.netWorth, r.rank])).toEqual([
            [TONY, 140_000, 1],
            [ME, 120_000, 2],
            [PAULIE, 120_000, 2],
            [SIL, 120_000, 2],
        ]);
        expect(rows[0]).toMatchObject({ properties: 2, portfolio: 40_000 });
        expect(rows.find((r) => r.player.id === PAULIE)).toMatchObject({ properties: 0, portfolio: 0 });
    });
});

describe("dev game lifecycle: not started until Play", () => {
    const fresh = () => ({ ...game([property(1, null), property(2, ME)]), started: false });

    test("not started: every action is refused with the server's text", () => {
        const s = fresh();
        expect(err(rules.play(s, (g) => rules.buy(g, 1, false)))).toBe("The game hasn't started yet.");
        expect(err(rules.play(s, (g) => rules.sell(g, 2)))).toBe(rules.NOT_STARTED_MESSAGE);
        expect(err(rules.play(s, (g) => rules.callSitdown(g, [TONY, SIL])))).toBe(rules.NOT_STARTED_MESSAGE);
    });

    test("Flip only works once started", () => {
        expect(err(rules.endGame(fresh(), "flipped", 1))).toBe(rules.NOT_STARTED_MESSAGE);
    });

    test("Play starts it; then actions run; Play again is refused", () => {
        const s = ok(rules.startGame(fresh()));
        expect(s.started).toBe(true);
        expect(ok(rules.play(s, (g) => rules.buy(g, 1, false))).properties.find((p) => p.id === 1)!.owned_by).toBe(ME);
        expect(err(rules.startGame(s))).toBe("The game has already started.");
        expect(ok(rules.endGame(s, "flipped", 5)).over?.reason).toBe("flipped");
    });

    test("games without the flag (the rule tests above, old states) count as started", () => {
        expect(rules.play(game([property(1, null)]), (g) => rules.buy(g, 1, false)).ok).toBe(true);
    });
});
