import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GameContext, type GameContextValue } from "@/context/gameContext";
import { OnlineContext, type OnlineApi } from "@/online/onlineContext";
import { defaultPlayer, type Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import PortfolioOverview from "./portfolioOverview";

const me: Player = { ...defaultPlayer(), id: "me", balance: 50_000 };
const bob: Player = { ...me, id: "bob", name: "Bobby", balance: 500_000 };
const prop = (id: number, worth: number, type: string, status_health = HEALTH.INTACT): Property => ({
    id, game_id: "g", address: "1 MAIN STREET", owned_by: "me", worth, status_health,
    details: { PropertyType: type } as Property["details"],
    listed_at: null, vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false,
});

const render = (properties: Property[], mode: "local" | "online", online: Partial<OnlineApi> | null = null) =>
    renderToStaticMarkup(
        <GameContext.Provider
            value={{ mode, players: [me, bob], properties, propertiesOf: (id: string) => properties.filter((p) => p.owned_by === id) } as unknown as GameContextValue}
        >
            <OnlineContext.Provider value={online as OnlineApi | null}>
                <PortfolioOverview player={me} />
            </OnlineContext.Provider>
        </GameContext.Provider>,
    );

const text = (html: string) => html.replace(/<[^>]+>/g, " ").replace(/&#x27;/g, "'").replace(/\s+/g, " ");

test("no properties: the empty note, no donut, no placeholder figures", () => {
    const html = render([], "local");
    expect(text(html)).toContain("You don't own any properties yet.");
    expect(html).not.toContain("<svg");
    expect(html).not.toContain("Core Residential");
    expect(html).not.toContain("investment advice");
});

test("dev game: by property type, income only online, no tax card", () => {
    const t = text(render([prop(1, 300_000, "Parking"), prop(2, 100_000, "Vacant land", HEALTH.DISREPAIR)], "local"));
    expect(t).toContain("Antonio Alto · 2 properties");
    expect(t).toContain("Parking 75% $300,000");
    expect(t).toContain("Vacant land 25% $100,000");
    expect(t).toContain("Total value $400,000");
    expect(t).toContain("Net worth $450,000");
    expect(t).toContain("Income — Online games only");
    expect(t).not.toContain("Next tax");
    expect(t).toContain("Burnt 1 Of 2 properties");
    expect(t).toContain("Rank 2nd of 2");
});

test("online: income, the server's next bill and the net per game hour", () => {
    const penalties = { my_next_tax: 3_000, my_next_upkeep: 1_000, next_charge_hour: 4 } as OnlineApi["penalties"];
    const t = text(render([prop(1, 300_000, "Parking")], "online", { penalties, secondsPerGameHour: 120 }));
    expect(t).toContain("Income +$3,000 Every 30 s");
    expect(t).toContain("Next tax + upkeep $4,000 Hour 4: $3,000 tax + $1,000 upkeep");
    expect(t).toContain("Net cash flow +$8,000 Per game hour (2 min)"); // 4 ticks × 3,000 − 4,000
});
