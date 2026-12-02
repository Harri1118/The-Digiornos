import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GameContext, type GameContextValue } from "@/context/gameContext";
import { defaultPlayer, type Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import RightSidePanel from "./rightSidePanel";
import { burnTip, investTip } from "@/game/guide";

const me: Player = { ...defaultPlayer(), id: "me", balance: 50_000 };
const prop = (extra: Partial<Property> = {}): Property => ({
    id: 1, game_id: "g", address: "1320 BROADWAY", owned_by: "me", worth: 20_000, status_health: HEALTH.INTACT,
    details: null, listed_at: null, vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...extra,
});

const render = (property: Property) =>
    renderToStaticMarkup(
        <GameContext.Provider value={{ mode: "online", me, properties: [], actions: {}, isNearby: () => false } as unknown as GameContextValue}>
            <RightSidePanel property={property} me={me} players={[me]} onAuction={() => {}} onTransfer={() => {}} />
        </GameContext.Provider>,
    );

const unescape = (html: string) => html.replace(/&#x27;/g, "'").replace(/&quot;/g, '"');
// The Burn button's opening tag (its disabled flag and tooltip).
const burnButton = (html: string) => unescape(html).match(/<button[^>]*panel-btn-burn[^>]*>/)![0];

test("Burn is disabled during the insurance waiting period, with the countdown as its reason", () => {
    // 83.5 s left reads 1:24 (rounded up), as long as the render takes under half a second.
    const button = burnButton(render(prop({ burnable_at: new Date(Date.now() + 83_500).toISOString() })));
    expect(button).toContain("disabled");
    expect(button).toContain(
        'title="Insurance waiting period: you can burn 1320 BROADWAY in 1:24 (owners must hold a property 2 in-game hours first)."',
    );
});

test("Burn is enabled once burnable_at has passed", () => {
    const button = burnButton(render(prop({ burnable_at: new Date(Date.now() - 1000).toISOString() })));
    expect(button).not.toContain("disabled");
    expect(button).toContain('title="Collect 20% over its worth in insurance; once while you own it"');
});

test("Burn is disabled once I've claimed the insurance, repaired or not, with the reason", () => {
    const reason = 'title="You already claimed the insurance on 1320 BROADWAY: it can\'t be burnt again while you own it."';
    for (const health of [HEALTH.DISREPAIR, HEALTH.INTACT]) {
        const button = burnButton(render(prop({ insurance_claimed: true, status_health: health })));
        expect(button).toContain("disabled");
        expect(button).toContain(reason);
    }
});

test("a listing someone invested in says so; one nobody did doesn't", () => {
    const note = "Previous owners invested $40,000 in it: worth includes that.";
    expect(unescape(render(prop({ owned_by: null, vested: 40_000, worth: 119_000 })))).toContain(note);
    expect(unescape(render(prop({ owned_by: null })))).not.toContain("Previous owners invested");
    // My own invested property: no note (it's not a listing).
    expect(unescape(render(prop({ vested: 40_000 })))).not.toContain("Previous owners invested");
});

test("a listing on the market has a wishlist star; my own property doesn't", () => {
    const html = unescape(render(prop({ owned_by: null })));
    expect(html).toMatch(/<button[^>]*aria-pressed="false"[^>]*aria-label="Add 1320 BROADWAY to wishlist"/);
    expect(unescape(render(prop()))).not.toContain("to wishlist");
    expect(unescape(render(prop({ owned_by: null, foreclosed: true })))).not.toContain("to wishlist");
});

test("Invest, Sell, Burn and the trade cooldown each have an info tip with the rules' text", () => {
    const html = unescape(render(prop()));
    for (const label of ["About Invest", "About Sell", "About Burn (collect insurance)", "About Trade cooldown"]) {
        expect(html).toContain(`aria-label="${label}"`);
    }
    expect(html).toContain(burnTip(true).lines[0]!);
    expect(html).toContain(investTip().lines[0]!);
});
