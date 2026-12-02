import {
    BURN_MARKUP, BURN_WAIT_GAME_HOURS, BURNT_WORTH, DEBT_LIMIT_DIVISOR, DEV_DEBT_LIMIT_SECONDS, DISREPAIR_UPKEEP_MULTIPLIER,
    FORECLOSURE_CHANCE, FORECLOSURE_FROM_BURN, INCOME_INTERVAL_SECONDS, INCOME_RATE, INVEST_RETURN, INVEST_STEP,
    SELL_MARKUP, TAX_RATE_PER_HOUR, TRADE_COOLDOWN_SECONDS, UPKEEP_BASE, UPKEEP_PER_BURN,
} from "./rules";

// The new-player guide's words: the tooltips' text and the first-game walkthrough's "seen" flag.
// Every number comes from the rules module, so the copy can't drift from the game.

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const pct = (share: number) => `${Math.round(share * 100)}%`;
const ordinal = (n: number) => `${n}${n % 10 === 1 && n !== 11 ? "st" : n % 10 === 2 && n !== 12 ? "nd" : n % 10 === 3 && n !== 13 ? "rd" : "th"}`;

// "3 minutes", "3 minutes 20 seconds" (as the server's rules::duration_text).
export function durationText(seconds: number): string {
    const unit = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
    const m = Math.floor(seconds / 60), s = Math.round(seconds % 60);
    if (m === 0) return unit(s, "second");
    return s === 0 ? unit(m, "minute") : `${unit(m, "minute")} ${unit(s, "second")}`;
}

// What a tooltip says: a title and one or more short paragraphs.
export type Tip = { title: string; lines: string[] };

export const investTip = (): Tip => ({
    title: "Invest",
    lines: [
        `Spend ${usd(INVEST_STEP)} to add ${usd(INVEST_STEP * INVEST_RETURN)} to the property's worth.`,
        "Investing in a burnt property repairs it.",
        "The added worth isn't insured until the next burn: Burn pays nothing extra for it, and Sell pays it back at 1×.",
    ],
});

// `online`: dev games have no insurance waiting period.
export const burnTip = (online: boolean): Tip => ({
    title: "Burn (collect insurance)",
    lines: [
        `Insurance pays ${BURN_MARKUP}× the insured worth (worth not added by investing since the last burn). The property stays yours, burnt, at ${pct(BURNT_WORTH)} of its worth.`,
        `One claim per ownership: once you've burnt it, you can't burn it again while you own it, even repaired.`,
        ...(online ? [`You must hold a property ${BURN_WAIT_GAME_HOURS} in-game hours before you can burn it.`] : []),
        `From a property's ${ordinal(FORECLOSURE_FROM_BURN)} burn on, each burn has a ${pct(FORECLOSURE_CHANCE)} chance the bank forecloses: no payout, gone for good.`,
    ],
});

export const sellTip = (online: boolean): Tip => ({
    title: "Sell",
    lines: [
        `Sells for ${SELL_MARKUP}× its worth. Worth added by investing since the last burn sells back at 1×.`,
        ...(online ? [tradeCooldownText()] : []),
    ],
});

const tradeCooldownText = () =>
    `Trade cooldown: after a buy or a sell, you wait ${durationText(TRADE_COOLDOWN_SECONDS)} before your next buy or sell. Burn, invest and transfer have no cooldown.`;

export const tradeCooldownTip = (online: boolean): Tip => ({
    title: "Trade cooldown",
    lines: [online ? tradeCooldownText() : `In online games, buys and sells share a ${durationText(TRADE_COOLDOWN_SECONDS)} cooldown. Dev games have none.`],
});

// The debt limit: the server's (online, `penalties.debt_limit_seconds`) or the rule in words.
export const debtLimitText = (serverSeconds: number | null) =>
    serverSeconds !== null
        ? durationText(serverSeconds)
        : `1/${DEBT_LIMIT_DIVISOR} of the game's length (${durationText(DEV_DEBT_LIMIT_SECONDS)} in dev games)`;

// The left panel's balance: money in and out over time, and debt. Dev games charge and pay nothing.
export const moneyTip = (online: boolean, debtLimitSeconds: number | null): Tip => ({
    title: "Income, tax and debt",
    lines: online
        ? [
            `Income: every ${INCOME_INTERVAL_SECONDS} s you're paid ${pct(INCOME_RATE)} of the worth of each property you own (burnt ones earn nothing until repaired).`,
            `Every in-game hour you pay ${pct(TAX_RATE_PER_HOUR)} of each property's worth in tax, plus upkeep: ${usd(UPKEEP_BASE)} per property, ${usd(UPKEEP_PER_BURN)} more per time it was ever burnt, ×${DISREPAIR_UPKEEP_MULTIPLIER} while it sits burnt.`,
            `Debt: below $0 for longer than ${debtLimitText(debtLimitSeconds)} in a row and you're out of the game. Sell something to get back above $0.`,
        ]
        : [
            `Online games pay income (${pct(INCOME_RATE)} of your properties' worth every ${INCOME_INTERVAL_SECONDS} s) and charge tax (${pct(TAX_RATE_PER_HOUR)} of worth per in-game hour) plus upkeep. Dev games don't.`,
            `Online, staying below $0 for longer than ${debtLimitText(null)} puts you out.`,
        ],
});

// ---- the walkthrough's "seen" flag (localStorage) ----

export const GUIDE_SEEN_KEY = "digiornos.guideSeen";
type Store = Pick<Storage, "getItem" | "setItem">;
const storage = (): Store | null => {
    try {
        return globalThis.localStorage ?? null;
    } catch {
        return null;
    }
};

export function hasSeenGuide(store: Store | null = storage()): boolean {
    try {
        return store?.getItem(GUIDE_SEEN_KEY) === "1";
    } catch {
        return false;
    }
}

export function markGuideSeen(store: Store | null = storage()) {
    try {
        store?.setItem(GUIDE_SEEN_KEY, "1");
    } catch {
        // Storage blocked: the guide shows again next time, which is harmless.
    }
}

// The walkthrough: open on a first visit (until skipped or finished), at a step; How to play reopens it.
export type GuideState = { open: boolean; step: number };
export const initialGuide = (store: Store | null = storage()): GuideState => ({ open: !hasSeenGuide(store), step: 0 });
export function closeGuide(store: Store | null = storage()): GuideState {
    markGuideSeen(store);
    return { open: false, step: 0 };
}
export const reopenGuide = (): GuideState => ({ open: true, step: 0 });
