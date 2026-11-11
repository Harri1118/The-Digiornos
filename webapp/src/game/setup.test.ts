import { describe, expect, test } from "bun:test";
import { HEALTH, loadProperties } from "@/entities/property/property";
import { BURNT_WORTH, INVEST_STEP } from "./rules";
import { devProperties } from "@/data/devProperties";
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

    test("properties: 3 for me, one each for the 2 chosen bots, none for absent bots", () => {
        const count = (id: string) => s.properties.filter((p) => p.owned_by === id).length;
        expect(count("player-0")).toBe(3);
        expect(count("player-1")).toBe(1);
        expect(count("player-5")).toBe(1);
        expect(s.properties.filter((p) => p.owned_by !== null && !["player-0", "player-1", "player-5"].includes(p.owned_by))).toEqual([]);
    });

    test("sample news only mentions players in the game", () => {
        const absent = BOTS.filter((b) => !["player-1", "player-5"].includes(b.id)).map((b) => b.name);
        expect(s.news.length).toBeGreaterThan(0);
        expect(s.news.some((n) => absent.some((name) => n.text.includes(name)))).toBe(false);
    });

    test("the default setup: every bot plays, everyone with $100,000", () => {
        const d = newGameState(DEFAULT_SETTINGS, DEFAULT_SETUP);
        expect(d.players.map((p) => p.name)).toEqual(["Antonio Alto", ...BOTS.map((b) => b.name)]);
        expect(d.players.every((p) => p.balance === 100_000)).toBe(true);
    });
});

describe("dev properties (data/devProperties.ts)", () => {
    const bots = (...names: string[]) => names.map((name, i) => ({ id: `bot-${i + 1}`, name }));
    const owned = (props: ReturnType<typeof loadProperties>, id: string) => props.filter((p) => p.owned_by === id).length;
    const props = loadProperties("me", bots("Silvio Dante", "Adriana La Cerva", "A.J. Soprano", "Paulie Walnuts"));

    test("10 real parcels: the BBL is the id, a street address and coordinates on each", () => {
        expect(props).toHaveLength(10);
        for (const p of props) {
            const d = p.details!;
            expect(p.id).toBe(d.BBL);
            expect(p.address).toBe(d.Address);
            expect(d.Address).toMatch(/^\d+(-\d+)?[A-Z]? \S.*[A-Z]/); // house number + street (generator: parcelProblem)
            expect(d.Latitude).toBeGreaterThan(40.4);
            expect(d.Latitude).toBeLessThan(41);
            expect(d.Longitude).toBeGreaterThan(-74.3);
            expect(d.Longitude).toBeLessThan(-73.6);
            expect(d.points!.length).toBe(d.num_points);
            expect(d.num_points).toBeLessThan(200);
            expect(p).toMatchObject({ game_id: "dev", foreclosed: false, on_auction: false });
        }
    });

    test("Property type and Borough always filled in (the right panel never shows —)", () => {
        for (const p of props) {
            expect(p.details!.PropertyType).toBeTruthy();
            expect(p.details!.Borough).toBeTruthy();
            expect(p.details!.BoroCode).toBeGreaterThanOrEqual(1);
            expect(p.details!.BoroCode).toBeLessThanOrEqual(5);
        }
    });

    test("every borough and at least 7 property types, PropertyType from LandUse", () => {
        const labels: Record<string, string> = {
            "01": "One & two family homes", "02": "Multi-family walk-up", "03": "Multi-family elevator",
            "04": "Mixed residential + commercial", "05": "Commercial & office", "06": "Industrial & manufacturing",
            "07": "Transportation & utility", "08": "Public facilities & institutions", "09": "Open space & recreation",
            "10": "Parking", "11": "Vacant land",
        };
        expect(new Set(props.map((p) => p.details!.Borough))).toEqual(new Set(["MN", "BX", "BK", "QN", "SI"]));
        expect(new Set(props.map((p) => p.details!.PropertyType)).size).toBeGreaterThanOrEqual(7);
        for (const p of props) {
            expect(p.details!.PropertyType).toBe(labels[p.details!.LandUse!]!);
            expect(p.details!.PropertyTypeSource).toBe("landuse");
        }
    });

    test("worth = market value / 100; one Enhanced, one burnt, the rest intact", () => {
        const intact = props.filter((p) => p.status_health === HEALTH.INTACT);
        expect(intact.every((p) => p.worth === Math.round(p.details!.curmkttot! / 100) && p.vested === 0 && p.burns === 0)).toBe(true);
        const enhanced = props.filter((p) => p.status_health === HEALTH.ENHANCED);
        expect(enhanced).toHaveLength(1);
        expect(enhanced[0]!.vested).toBeGreaterThanOrEqual(enhanced[0]!.worth / 2); // what rules.invest calls Enhanced
        expect(enhanced[0]!.vested % INVEST_STEP).toBe(0);
        expect(enhanced[0]!.apy).toBeGreaterThan(0);
        const burnt = props.filter((p) => p.status_health === HEALTH.DISREPAIR);
        expect(burnt).toHaveLength(1);
        expect(burnt[0]).toMatchObject({ burns: 1, worth: Math.round(Math.round(burnt[0]!.details!.curmkttot! / 100) * BURNT_WORTH) });
    });

    test("3 for me, one each for the first 2 bots alphabetically, 5 on the market", () => {
        expect(owned(props, "me")).toBe(3);
        expect(owned(props, "bot-2")).toBe(1); // Adriana La Cerva
        expect(owned(props, "bot-3")).toBe(1); // A.J. Soprano
        expect(owned(props, "bot-1") + owned(props, "bot-4")).toBe(0);
        const market = props.filter((p) => p.owned_by === null);
        expect(market).toHaveLength(5);
        // On the market since a time; dealt ones are starting properties.
        expect(market.every((p) => !Number.isNaN(Date.parse(p.listed_at!)))).toBe(true);
        expect(props.filter((p) => p.owned_by !== null).every((p) => p.listed_at === null)).toBe(true);
        // I start with the Enhanced and the burnt one, so both states show.
        expect(props.filter((p) => p.owned_by === "me").map((p) => p.status_health).sort()).toEqual([HEALTH.DISREPAIR, HEALTH.ENHANCED, HEALTH.INTACT].sort());
    });

    test("one bot: its share is dealt, the second bot's stays on the market (listed)", () => {
        const one = loadProperties("me", bots("Silvio Dante"));
        expect(owned(one, "bot-1")).toBe(1);
        expect(one.filter((p) => p.owned_by === null)).toHaveLength(6);
        expect(one.filter((p) => p.owned_by === null).every((p) => p.listed_at !== null)).toBe(true);
    });

    test("every address in the dev data (properties, sample news) is one of the 10 fixtures", () => {
        const fixtures = devProperties().map((p) => p.address);
        expect(new Set(fixtures).size).toBe(10);
        expect(props.every((p) => fixtures.includes(p.address) && fixtures.includes(p.details!.Address))).toBe(true);
        for (const n of SAMPLE_NEWS) {
            const named = fixtures.filter((a) => n.text.includes(a));
            // News about a property names one fixture; with it and the amounts taken out, no address is left.
            expect(named.length).toBe(["sale", "auction", "transfer", "burn"].includes(n.kind) ? 1 : 0);
            expect(named.reduce((t, a) => t.replace(a, ""), n.text).replace(/\$[\d,]+/g, "")).not.toMatch(/\d/);
        }
    });

    test("every game gets its own objects", () => {
        const a = loadProperties("me", []);
        a[0]!.details!.Address = "changed";
        expect(loadProperties("me", [])[0]!.details!.Address).not.toBe("changed");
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
