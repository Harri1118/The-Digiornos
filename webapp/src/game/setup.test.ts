import { describe, expect, test } from "bun:test";
import { SAMPLE_NEWS } from "@/data/sampleNews";
import { compareNames } from "@/lib/names";
import { BOTS, BOTS_BY_NAME, cleanClock, loadClock, resetClock, startClockNow, cleanSettings, cleanSetup, DEFAULT_SETTINGS, DEFAULT_SETUP, nameError, newClock, newGameState } from "./setup";

describe("settings", () => {
    test("name: 1-24 characters after trimming", () => {
        expect(nameError("Carmela")).toBeNull();
        expect(nameError("   ")).toBe("Enter a name.");
        expect(nameError("x".repeat(24))).toBeNull();
        expect(nameError("x".repeat(25))).toContain("24");
        expect(nameError("  " + "x".repeat(24) + "  ")).toBeNull();
        expect(nameError("anthony soprano")).toContain("bot characters");
    });

    test("stored settings: keep what's valid, default the rest", () => {
        expect(cleanSettings({ name: " Carmela ", iconId: "fish" })).toEqual({ name: "Carmela", iconId: "fish" });
        expect(cleanSettings({ name: "", iconId: "unicorn" })).toEqual(DEFAULT_SETTINGS);
        expect(cleanSettings(null)).toEqual({ name: "Antonio Alto", iconId: "crown" });
        expect(cleanSettings("garbage")).toEqual(DEFAULT_SETTINGS);
    });
});

describe("game setup", () => {
    test("defaults: all 33 bots, $100k, a dev game (no time limit)", () => {
        expect(cleanSetup(null)).toEqual(DEFAULT_SETUP);
        expect(DEFAULT_SETUP.botIds).toHaveLength(33);
        expect(BOTS.slice(-25)).toMatchObject([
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
            { id: "player-32", name: "Tony Blundetto" },
            { id: "player-33", name: "Patsy Parisi" },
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
    test("a local (dev) game never ends on time; not started = startedAt null", () => {
        expect(newClock(1_000)).toEqual({ startedAt: 1_000, endsAt: null });
        expect(newClock(null)).toEqual({ startedAt: null, endsAt: null });
    });

    test("stored clock: started or not started survives (a reload); invalid -> null", () => {
        expect(cleanClock({ startedAt: 5, endsAt: 10 })).toEqual({ startedAt: 5, endsAt: null });
        expect(cleanClock({ startedAt: null, endsAt: null })).toEqual({ startedAt: null, endsAt: null });
        expect(cleanClock({ endsAt: 10 })).toBeNull();
        expect(cleanClock("garbage")).toBeNull();
        expect(cleanClock(null)).toBeNull();
    });

    test("the clock persists: Start game → not started; Play → started now; reload reads it back", () => {
        const store = new Map<string, string>();
        const saved = globalThis.localStorage;
        globalThis.localStorage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) } as unknown as Storage;
        try {
            expect(loadClock()).toEqual({ startedAt: null, endsAt: null }); // nothing stored: not started
            const played = startClockNow();
            expect(played.startedAt).toBeNumber();
            expect(loadClock()).toEqual(played); // a reload keeps it started
            resetClock(); // Start game on the menu: a new, not-started game
            expect(loadClock().startedAt).toBeNull();
        } finally {
            globalThis.localStorage = saved;
        }
    });
});

describe("newGameState", () => {
    const s = newGameState({ name: "Carmela", iconId: "gem" }, { botIds: ["player-1", "player-5"], startingBalance: 250_000, durationMinutes: 10, dev: false });
    const me = s.players.find((p) => p.id === s.meId)!;

    test("me + the chosen bots, everyone with the starting balance", () => {
        expect(s.meId).toBe("player-0");
        expect(me).toMatchObject({ name: "Carmela", icon: "gem", balance: 250_000 });
        expect(s.players.map((p) => p.name)).toEqual(["Carmela", "Anthony Soprano", "Silvio Dante"]);
        expect(s.players.every((p) => p.balance === 250_000)).toBe(true);
    });

    test("no properties until they're fetched from the backend (game/devDeal.ts)", () => {
        expect(s.properties).toEqual([]);
    });

    test("sample news only mentions players in the game", () => {
        // Anthony, Paulie, Silvio: one sample sitdown has just them.
        const playing = ["player-1", "player-4", "player-5"];
        const news = newGameState(DEFAULT_SETTINGS, { ...DEFAULT_SETUP, botIds: playing }).news;
        const absent = BOTS.filter((b) => !playing.includes(b.id)).map((b) => b.name);
        expect(news.length).toBeGreaterThan(0);
        expect(news.some((n) => absent.some((name) => n.text.includes(name)))).toBe(false);
        expect(s.news).toEqual([]); // Anthony and Silvio alone: every sample names someone else
    });

    test("the default setup: every bot plays, everyone with $100,000", () => {
        const d = newGameState(DEFAULT_SETTINGS, DEFAULT_SETUP);
        expect(d.players.map((p) => p.name)).toEqual(["Antonio Alto", ...BOTS.map((b) => b.name)]);
        expect(d.players.every((p) => p.balance === 100_000)).toBe(true);
    });
});

describe("sample news", () => {
    test("names no address: a dev game's properties are random", () => {
        expect(SAMPLE_NEWS.length).toBeGreaterThan(0);
        expect(SAMPLE_NEWS.every((n) => !/\d/.test(n.text))).toBe(true);
    });
});

describe("bots as listed (menu face strip, Dev picker)", () => {
    const names = BOTS_BY_NAME.map((b) => b.name);

    test("alphabetical by the name shown, case- and punctuation-insensitive", () => {
        expect(names).toHaveLength(BOTS.length);
        expect(names.every((n, i) => i === 0 || compareNames(names[i - 1]!, n) <= 0)).toBe(true);
        expect(names.slice(0, 5)).toEqual(["Adriana La Cerva", "A.J. Soprano", "Annalisa Zucca", "Anthony Soprano", "Artie Bucco"]);
        expect(names.indexOf("Dr. Jennifer Melfi")).toBe(names.indexOf("Christopher Moltisanti") + 1);
        expect(names.indexOf("Tony Blundetto")).toBe(names.indexOf("Vito Spatafore") - 1);
        expect(names.indexOf("Patsy Parisi")).toBe(names.indexOf("Paulie Walnuts") - 1);
        expect(names.at(-1)).toBe("Vito Spatafore");
    });

    test("the roster (dev ids) keeps its order", () => {
        expect(BOTS[0]).toMatchObject({ id: "player-1", name: "Anthony Soprano" });
        expect(BOTS.at(-1)).toMatchObject({ id: "player-33", name: "Patsy Parisi" });
    });
});
