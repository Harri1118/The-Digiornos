// The portfolio overview's numbers (components/portfolioOverview.tsx), from the game's real state.
// Every figure goes through the rules (sellPrice, burnPayout, incomePerTick, standings) so it matches
// what the buttons and the server do.
import type { Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import { burnPayout, INCOME_INTERVAL_SECONDS, incomePerTick, sellPrice, standings, type Standing } from "./rules";

export const UNKNOWN_TYPE = "Unknown"; // no parcel yet (online, before its details arrive)

// One colour per parcel PropertyType (the 11 PLUTO labels), so a type keeps its colour across games.
export const TYPE_COLORS: Record<string, string> = {
    "One & two family homes": "var(--series-1)",
    "Multi-family walk-up": "var(--series-2)",
    "Multi-family elevator": "var(--series-3)",
    "Mixed residential + commercial": "var(--series-4)",
    "Commercial & office": "var(--series-5)",
    "Industrial & manufacturing": "var(--series-6)",
    "Transportation & utility": "var(--series-7)",
    "Public facilities & institutions": "var(--series-8)",
    "Open space & recreation": "var(--series-9)",
    "Parking": "var(--series-10)",
    "Vacant land": "var(--series-11)",
};
export const typeColor = (type: string) => TYPE_COLORS[type] ?? "var(--series-unknown)";

export type TypeSlice = {
    type: string;
    count: number;
    worth: number;   // sum of the properties' worth
    share: number;   // worth / total worth, exact (0 when the total is 0)
    percent: number; // share as a whole percent; the slices' percents add up to 100
    color: string;
};

// Whole percents that add up to 100 (largest remainder); all 0 when the values add up to 0.
export function roundedPercents(values: number[]): number[] {
    const total = values.reduce((a, b) => a + b, 0);
    if (total <= 0) return values.map(() => 0);
    const exact = values.map((v) => (v / total) * 100);
    const out = exact.map(Math.floor);
    let left = 100 - out.reduce((a, b) => a + b, 0);
    const byRemainder = exact.map((e, i) => ({ i, r: e - Math.floor(e) })).sort((a, b) => b.r - a.r || a.i - b.i);
    for (const { i } of byRemainder) {
        if (left <= 0) break;
        out[i]! += 1;
        left -= 1;
    }
    return out;
}

// My properties grouped by their parcel's PropertyType, by worth, highest first (ties by type name).
export function byPropertyType(owned: Property[]): TypeSlice[] {
    const groups = new Map<string, { count: number; worth: number }>();
    for (const p of owned) {
        const type = p.details?.PropertyType ?? UNKNOWN_TYPE;
        const g = groups.get(type) ?? { count: 0, worth: 0 };
        groups.set(type, { count: g.count + 1, worth: g.worth + p.worth });
    }
    const rows = [...groups].map(([type, g]) => ({ type, ...g })).sort((a, b) => b.worth - a.worth || a.type.localeCompare(b.type));
    const total = rows.reduce((sum, r) => sum + r.worth, 0);
    const percents = roundedPercents(rows.map((r) => r.worth));
    return rows.map((r, i) => ({ ...r, share: total > 0 ? r.worth / total : 0, percent: percents[i]!, color: typeColor(r.type) }));
}

export type PortfolioSummary = {
    properties: number;
    worth: number;          // property value: sum of worth
    cash: number;
    netWorth: number;       // cash + worth
    incomePerTick: number;  // what the properties pay every INCOME_INTERVAL_SECONDS online (none while burnt)
    saleValue: number;      // selling everything (rules.sellPrice)
    insuranceValue: number; // burning every unburnt one (rules.burnPayout)
    invested: number;       // sum of vested
    burnt: number;          // how many are burnt right now
    foreclosures: number;
    rank: number | null;    // my place by net worth (null: not in the standings)
    of: number;             // players ranked
};

// `ranked`: the server's final standings once the game has ended, else rules.standings(players, properties).
export function summarize(me: Player, players: Player[], properties: Property[], ranked?: Standing[]): PortfolioSummary {
    const owned = properties.filter((p) => p.owned_by === me.id);
    const sum = (f: (p: Property) => number) => owned.reduce((s, p) => s + f(p), 0);
    const burnt = (p: Property) => p.status_health === HEALTH.DISREPAIR;
    const worth = sum((p) => p.worth);
    const rows = ranked ?? standings(players, properties);
    return {
        properties: owned.length,
        worth,
        cash: me.balance,
        netWorth: me.balance + worth,
        incomePerTick: sum(incomePerTick),
        saleValue: sum(sellPrice),
        insuranceValue: sum((p) => (burnt(p) ? 0 : burnPayout(p))),
        invested: sum((p) => p.vested),
        burnt: owned.filter(burnt).length,
        foreclosures: me.foreclosures,
        rank: rows.find((r) => r.player.id === me.id)?.rank ?? null,
        of: rows.length,
    };
}

// Income over one game hour minus that hour's tax + upkeep (the server's figures for my next charge).
export function netPerGameHour(incomePerTick: number, secondsPerGameHour: number, tax: number, upkeep: number): number {
    return Math.round(incomePerTick * (secondsPerGameHour / INCOME_INTERVAL_SECONDS)) - tax - upkeep;
}

export const ordinal = (n: number) => {
    const suffix = n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] ?? "th";
    return `${n}${suffix}`;
};
