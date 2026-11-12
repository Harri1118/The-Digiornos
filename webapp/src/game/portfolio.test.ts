import { describe, expect, test } from "bun:test";
import { defaultPlayer, type Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import { burnPayout, sellPrice } from "./rules";
import { byPropertyType, netPerGameHour, ordinal, roundedPercents, summarize, TYPE_COLORS, typeColor, UNKNOWN_TYPE } from "./portfolio";

const me: Player = { ...defaultPlayer(), id: "me", balance: 50_000, foreclosures: 2 };
const other = (id: string, name: string, balance: number): Player => ({ ...me, id, name, balance, foreclosures: 0 });

let nextId = 1;
const prop = (owner: string | null, worth: number, type: string | null, extra: Partial<Property> = {}): Property => ({
    id: nextId++, game_id: "g", address: "1 MAIN STREET", owned_by: owner, worth, status_health: HEALTH.INTACT,
    details: type === null ? null : ({ PropertyType: type } as Property["details"]),
    listed_at: null, vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false,
    ...extra,
});

describe("roundedPercents", () => {
    test("adds up to 100 even when every share rounds down", () => {
        const p = roundedPercents([1, 1, 1]);
        expect(p.reduce((a, b) => a + b, 0)).toBe(100);
        expect(p).toEqual([34, 33, 33]);
    });
    test("largest remainder gets the extra point", () => {
        expect(roundedPercents([1, 2, 3, 4, 5, 6])).toEqual([5, 9, 14, 19, 24, 29]) // 4.76 9.52 14.29 19.05 23.81 28.57;
    });
    test("all zero when nothing is worth anything", () => {
        expect(roundedPercents([0, 0])).toEqual([0, 0]);
        expect(roundedPercents([])).toEqual([]);
    });
});

describe("byPropertyType", () => {
    test("groups my properties by parcel type, by worth, highest first; no parcel → Unknown", () => {
        const rows = byPropertyType([
            prop("me", 100, "Parking"),
            prop("me", 300, "One & two family homes"),
            prop("me", 50, "Parking"),
            prop("me", 25, null),
        ]);
        expect(rows.map((r) => [r.type, r.count, r.worth])).toEqual([
            ["One & two family homes", 1, 300],
            ["Parking", 2, 150],
            [UNKNOWN_TYPE, 1, 25],
        ]);
        expect(rows.reduce((s, r) => s + r.percent, 0)).toBe(100);
        expect(rows.reduce((s, r) => s + r.share, 0)).toBeCloseTo(1);
        expect(rows[0]!.color).toBe(TYPE_COLORS["One & two family homes"]!);
        expect(rows[2]!.color).toBe(typeColor(UNKNOWN_TYPE));
    });
    test("empty portfolio: no slices", () => {
        expect(byPropertyType([])).toEqual([]);
    });
    test("every one of the 11 types has its own colour", () => {
        const colors = Object.values(TYPE_COLORS);
        expect(colors.length).toBe(11);
        expect(new Set(colors).size).toBe(11);
        expect(colors).not.toContain(typeColor(UNKNOWN_TYPE));
    });
});

describe("summarize", () => {
    test("figures from the rules; burnt properties pay no income and have no insurance value", () => {
        const intact = prop("me", 100_000, "Parking", { vested: 8_000, uninsured: 10_000 });
        const burnt = prop("me", 20_000, "Parking", { status_health: HEALTH.DISREPAIR, burns: 1, vested: 4_000 });
        const theirs = prop("p2", 500_000, "Parking");
        const s = summarize(me, [me, other("p2", "Bobby", 0)], [intact, burnt, theirs]);
        expect(s.properties).toBe(2);
        expect(s.worth).toBe(120_000);
        expect(s.cash).toBe(50_000);
        expect(s.netWorth).toBe(170_000);
        expect(s.incomePerTick).toBe(1_000); // 1% of the intact one only
        expect(s.saleValue).toBe(sellPrice(intact) + sellPrice(burnt));
        expect(s.insuranceValue).toBe(burnPayout(intact));
        expect(s.invested).toBe(12_000);
        expect(s.burnt).toBe(1);
        expect(s.foreclosures).toBe(2);
    });
    test("empty portfolio: zeros, net worth = cash", () => {
        const s = summarize(me, [me], []);
        expect(s).toMatchObject({ properties: 0, worth: 0, netWorth: 50_000, incomePerTick: 0, saleValue: 0, insuranceValue: 0, invested: 0, burnt: 0 });
    });
    test("rank by net worth among all players", () => {
        const players = [me, other("a", "Artie", 200_000), other("b", "Bobby", 10_000), other("c", "Carmela", 1_000)];
        const s = summarize(me, players, [prop("b", 100_000, "Parking")]);
        expect([s.rank, s.of]).toEqual([3, 4]); // Artie 200k, Bobby 110k, me 50k, Carmela 1k
    });
    test("the server's final standings win when given", () => {
        const s = summarize(me, [me], [], [{ player: me, properties: 0, portfolio: 0, netWorth: 0, rank: 2 }, { player: other("a", "A", 0), properties: 0, portfolio: 0, netWorth: 0, rank: 1 }]);
        expect([s.rank, s.of]).toEqual([2, 2]);
    });
});

test("netPerGameHour: income over the hour's 30 s ticks minus tax and upkeep", () => {
    expect(netPerGameHour(1_000, 120, 300, 200)).toBe(4 * 1_000 - 500);
    expect(netPerGameHour(0, 120, 300, 200)).toBe(-500);
});

test("ordinal", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21, 22, 112].map(ordinal)).toEqual(["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "112th"]);
});
