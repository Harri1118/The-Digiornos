import { describe, expect, test } from "bun:test";
import { loadProperties } from "@/entities/property/property";
import { BOTS, cleanClock, cleanSettings, cleanSetup, DEFAULT_SETTINGS, DEFAULT_SETUP, nameError, newClock, newGameState } from "./setup";

describe("settings", () => {
    test("name: 1-24 characters after trimming", () => {
        expect(nameError("Carmela")).toBeNull();
        expect(nameError("   ")).toBe("Enter a name.");
        expect(nameError("x".repeat(24))).toBeNull();
        expect(nameError("x".repeat(25))).toContain("24");
        expect(nameError("  " + "x".repeat(24) + "  ")).toBeNull();
        expect(nameError("tony soprano")).toContain("bot characters");
    });

    test("stored settings: keep what's valid, default the rest", () => {
        expect(cleanSettings({ name: " Carmela ", iconId: "fish" })).toEqual({ name: "Carmela", iconId: "fish" });
        expect(cleanSettings({ name: "", iconId: "unicorn" })).toEqual(DEFAULT_SETTINGS);
        expect(cleanSettings(null)).toEqual({ name: "Antonio Alto", iconId: "crown" });
        expect(cleanSettings("garbage")).toEqual(DEFAULT_SETTINGS);
    });
});

describe("game setup", () => {
    test("defaults: all 31 bots, $100k, a dev game (no time limit)", () => {
        expect(cleanSetup(null)).toEqual(DEFAULT_SETUP);
        expect(DEFAULT_SETUP.botIds).toHaveLength(31);
        expect(BOTS.slice(-23)).toMatchObject([
            { id: "player-9", name: "Vito Spatafore" },
            { id: "player-10", name: "Ralph Cifaretto" },
            { id: "player-11", name: "Johnny Sack" },
            { id: "player-12", name: "Richie Aprile" },
            { id: "player-13", name: "Carmine Lupertazzi Sr." },
            { id: "player-14", name: "Sungyon Kim" },
            { id: "player-15", name: "Massive Genius" },
            { id: "player-16", name: "Noah Tannenbaum" },
            { id: "player-17", name: "Furio Giunta" },
            { id: "player-18", name: "Annalisa Zucca" },
            { id: "player-19", name: "Adriana La Cerva" },
            { id: "player-20", name: "Artie Bucco" },
            { id: "player-21", name: "Livia Soprano" },
            { id: "player-22", name: "Carmela Soprano" },
            { id: "player-23", name: "Jackie Aprile Sr." },
            { id: "player-24", name: "Jackie Aprile Jr." },
            { id: "player-25", name: "A.J. Soprano" },
            { id: "player-26", name: "Charmaine Bucco" },
            { id: "player-27", name: "Hesh Rabkin" },
            { id: "player-28", name: "Carmine Lupertazzi Jr." },
            { id: "player-29", name: "Meadow Soprano" },
            { id: "player-30", name: "Dr. Jennifer Melfi" },
            { id: "player-31", name: 'Salvatore "Big Pussy" Bonpensiero' },
        ]);
    });

    test("stored setup: unknown bots dropped, none left = all; unknown balance = default", () => {
        expect(cleanSetup({ botIds: ["player-3", "nobody", "player-1"], startingBalance: 250_000 })).toEqual({
            botIds: ["player-1", "player-3"], // roster order
            startingBalance: 250_000,
            durationMinutes: null,
            dev: true,
        });
    });

    test("local games are always dev games, like the backend's dev: true (old timed setups too)", () => {
        expect(cleanSetup({ dev: false, durationMinutes: 20 })).toMatchObject({ dev: true, durationMinutes: null });
        expect(cleanSetup({ botIds: [], startingBalance: 7 })).toEqual(DEFAULT_SETUP);
    });
});

describe("game clock", () => {
    test("a local (dev) game never ends on time", () => {
        expect(newClock(1_000)).toEqual({ startedAt: 1_000, endsAt: null });
    });

    test("stored clock: keeps the start, ignores any end time; invalid -> null (a new one starts)", () => {
        expect(cleanClock({ startedAt: 5, endsAt: 10 })).toEqual({ startedAt: 5, endsAt: null });
        expect(cleanClock({ endsAt: 10 })).toBeNull();
        expect(cleanClock("garbage")).toBeNull();
        expect(cleanClock(null)).toBeNull();
    });
});

describe("newGameState", () => {
    const s = newGameState({ name: "Carmela", iconId: "gem" }, { botIds: ["player-1", "player-5"], startingBalance: 250_000, durationMinutes: 10, dev: false });
    const me = s.players.find((p) => p.id === s.meId)!;

    test("me + the chosen bots, everyone with the starting balance", () => {
        expect(s.meId).toBe("player-0");
        expect(me).toMatchObject({ name: "Carmela", icon: "gem", balance: 250_000 });
        expect(s.players.map((p) => p.name)).toEqual(["Carmela", "Tony Soprano", "Silvio Dante"]);
        expect(s.players.every((p) => p.balance === 250_000)).toBe(true);
    });

    test("properties: 10 for me, one per chosen bot, none for absent bots", () => {
        const count = (id: string) => s.properties.filter((p) => p.owned_by === id).length;
        expect(count("player-0")).toBe(10);
        expect(count("player-1")).toBe(1);
        expect(count("player-5")).toBe(1);
        expect(s.properties.filter((p) => p.owned_by !== null && !["player-0", "player-1", "player-5"].includes(p.owned_by))).toEqual([]);
    });

    test("sample news only mentions players in the game", () => {
        const absent = BOTS.filter((b) => !["player-1", "player-5"].includes(b.id)).map((b) => b.name);
        expect(s.news.length).toBeGreaterThan(0);
        expect(s.news.some((n) => absent.some((name) => n.text.includes(name)))).toBe(false);
    });

    test("the default setup is the old sample game", () => {
        const d = newGameState(DEFAULT_SETTINGS, DEFAULT_SETUP);
        expect(d.players.map((p) => p.name)).toEqual(["Antonio Alto", ...BOTS.map((b) => b.name)]);
        expect(d.players.every((p) => p.balance === 100_000)).toBe(true);
        expect(BOTS.every((b) => d.properties.filter((p) => p.owned_by === b.id).length === 1)).toBe(true);
    });
});

describe("starting properties (39 addresses on the map)", () => {
    const bots = (n: number) => Array.from({ length: n }, (_, i) => `bot-${i + 1}`);
    const owned = (props: ReturnType<typeof loadProperties>, id: string) => props.filter((p) => p.owned_by === id).length;

    test("31 bots (the whole cast): each keeps 1, 5 stay on the market, mine shrink to 3", () => {
        const s = newGameState(DEFAULT_SETTINGS, DEFAULT_SETUP);
        expect(BOTS).toHaveLength(31);
        expect(owned(s.properties, s.meId)).toBe(3);
        expect(BOTS.every((b) => owned(s.properties, b.id) === 1)).toBe(true);
        expect(s.properties.filter((p) => p.owned_by == null)).toHaveLength(5);
    });

    test("only addresses on the map become properties (no PO boxes, \"0\", directions)", () => {
        const props = loadProperties("me", bots(2));
        expect(props).toHaveLength(39);
        expect(props.every((p) => p.rawObj?.location != null)).toBe(true);
        expect(props.some((p) => p.address === "0" || /^PO BOX/i.test(p.address))).toBe(false);
    });

    test("few bots: I get the full 10", () => {
        const props = loadProperties("me", bots(2));
        expect(owned(props, "me")).toBe(10);
        expect(bots(2).map((b) => owned(props, b))).toEqual([1, 1]);
    });

    test("38 bots: I keep at least 1, every bot still gets 1", () => {
        const props = loadProperties("me", bots(38));
        expect(owned(props, "me")).toBe(1);
        expect(bots(38).every((b) => owned(props, b) === 1)).toBe(true);
    });

    test("over 38 bots: the extra bots start with none", () => {
        const props = loadProperties("me", bots(45));
        expect(owned(props, "me")).toBe(1);
        expect(bots(45).map((b) => owned(props, b))).toEqual([...Array(38).fill(1), ...Array(7).fill(0)]);
    });
});
