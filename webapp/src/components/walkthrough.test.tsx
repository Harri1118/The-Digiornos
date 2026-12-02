import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import Walkthrough, { guideSteps } from "./walkthrough";
import InfoTip from "./infoTip";
import { burnTip, closeGuide, durationText, GUIDE_SEEN_KEY, initialGuide, investTip, moneyTip, reopenGuide, sellTip, tradeCooldownTip, type GuideState } from "@/game/guide";
import {
    BURN_MARKUP, BURN_WAIT_GAME_HOURS, BURNT_WORTH, DISREPAIR_UPKEEP_MULTIPLIER, FORECLOSURE_FROM_BURN, INCOME_INTERVAL_SECONDS,
    INCOME_RATE, INVEST_RETURN, INVEST_STEP, SELL_MARKUP, TAX_RATE_PER_HOUR, TRADE_COOLDOWN_SECONDS, UPKEEP_BASE, UPKEEP_PER_BURN,
} from "@/game/rules";

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const text = (tip: { lines: string[] }) => tip.lines.join(" ");
const unescape = (html: string) => html.replace(/&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, "&");

// A localStorage stand-in.
const fakeStore = () => {
    const data = new Map<string, string>();
    return { data, getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v) };
};

// What App renders for the guide in a given state.
const renderGuide = (state: GuideState, online = true) =>
    state.open
        ? unescape(renderToStaticMarkup(<Walkthrough steps={guideSteps(online, 200)} step={state.step} onStep={() => {}} onClose={() => {}} />))
        : "";

test("the walkthrough shows on a first visit, at step 1, as a labelled modal dialog", () => {
    const html = renderGuide(initialGuide(fakeStore()));
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('aria-labelledby="guide-title"');
    expect(html).toContain("Step 1 of 6");
    expect(html).toContain("Welcome to The DiGiornos");
    expect(html).toContain(">Skip<");
    // Back is disabled on the first step
    expect(html).toMatch(/<button[^>]*disabled[^>]*>Back<\/button>/);
});

test("skipping stores 'seen', so the next visit doesn't show it", () => {
    const store = fakeStore();
    const after = closeGuide(store);
    expect(after.open).toBe(false);
    expect(store.data.get(GUIDE_SEEN_KEY)).toBe("1");
    expect(renderGuide(initialGuide(store))).toBe("");
});

test("How to play reopens it at step 1, even once seen", () => {
    const store = fakeStore();
    closeGuide(store);
    const html = renderGuide(reopenGuide());
    expect(html).toContain("Step 1 of 6");
    expect(initialGuide(store).open).toBe(false); // reopening doesn't forget it was seen
});

test("the last step finishes with Let's play and Close, and explains the Bot and AI badges", () => {
    const html = renderGuide({ open: true, step: 5 });
    expect(html).toContain("Step 6 of 6");
    expect(html).toContain("Let's play");
    expect(html).toContain(">Close<");
    expect(html).toContain("bot-badge");
    expect(html).toContain("AI agent");
});

test("the steps' numbers come from the rules and the server's debt limit", () => {
    const all = guideSteps(true, 200).map((_, i) => renderGuide({ open: true, step: i })).join("");
    expect(all).toContain("3 minutes 20 seconds"); // penalties.debt_limit_seconds = 200
    expect(all).toContain(usd(INVEST_STEP));
    expect(all).toContain(usd(INVEST_STEP * INVEST_RETURN));
    expect(all).toContain(`${SELL_MARKUP}×`);
    expect(all).toContain(`${BURN_MARKUP}×`);
    expect(all).toContain(durationText(TRADE_COOLDOWN_SECONDS));
    // Dev games: no cooldown, the debt rule in words
    const dev = guideSteps(false, null).map((_, i) => renderGuide({ open: true, step: i }, false)).join("");
    expect(dev).not.toContain("cooldown");
    expect(dev).toContain("Dev games have no time limit.");
});

test("durationText reads like the server's", () => {
    expect(durationText(180)).toBe("3 minutes");
    expect(durationText(200)).toBe("3 minutes 20 seconds");
    expect(durationText(60)).toBe("1 minute");
    expect(durationText(45)).toBe("45 seconds");
});

test("tooltip text uses the rules' constants", () => {
    const invest = text(investTip());
    expect(invest).toContain(usd(INVEST_STEP));
    expect(invest).toContain(usd(INVEST_STEP * INVEST_RETURN));
    expect(invest).toContain("repairs");
    expect(invest).toContain("isn't insured until the next burn");

    const burn = text(burnTip(true));
    expect(burn).toContain(`${BURN_MARKUP}× the insured worth`);
    expect(burn).toContain(`${Math.round(BURNT_WORTH * 100)}% of its worth`);
    expect(burn).toContain("One claim per ownership");
    expect(burn).toContain(`${BURN_WAIT_GAME_HOURS} in-game hours`);
    expect(burn).toContain(`${FORECLOSURE_FROM_BURN}th burn`);
    expect(text(burnTip(false))).not.toContain("in-game hours"); // dev games have no waiting period

    const sell = text(sellTip(true));
    expect(sell).toContain(`${SELL_MARKUP}× its worth`);
    expect(sell).toContain(durationText(TRADE_COOLDOWN_SECONDS));
    expect(text(tradeCooldownTip(true))).toContain(`wait ${durationText(TRADE_COOLDOWN_SECONDS)} before your next buy or sell`);

    const money = text(moneyTip(true, 200));
    expect(money).toContain(`every ${INCOME_INTERVAL_SECONDS} s`);
    expect(money).toContain(`${Math.round(INCOME_RATE * 100)}% of the worth`);
    expect(money).toContain(`${Math.round(TAX_RATE_PER_HOUR * 100)}% of each property's worth`);
    expect(money).toContain(usd(UPKEEP_BASE));
    expect(money).toContain(usd(UPKEEP_PER_BURN));
    expect(money).toContain(`×${DISREPAIR_UPKEEP_MULTIPLIER}`);
    expect(money).toContain("longer than 3 minutes 20 seconds");
    expect(text(moneyTip(false, null))).toContain("1/3 of the game's length (10 minutes in dev games)");
});

test("an InfoTip is a labelled button described by its (hidden) tooltip", () => {
    const html = unescape(renderToStaticMarkup(<InfoTip tip={investTip()} />));
    const id = html.match(/aria-describedby="([^"]+)"/)![1];
    expect(html).toContain('aria-label="About Invest"');
    expect(html).toContain(`id="${id}" role="tooltip"`);
    expect(html).toMatch(/role="tooltip"[^>]*hidden/);
    expect(html).toContain(`Spend ${usd(INVEST_STEP)}`);
});
