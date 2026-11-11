import { describe, expect, test } from "bun:test";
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
    test("defaults: all 8 bots, $100k, 10 minutes, not dev", () => {
        expect(cleanSetup(null)).toEqual(DEFAULT_SETUP);
        expect(DEFAULT_SETUP.botIds).toHaveLength(8);
    });

    test("stored setup: unknown bots dropped, none left = all; unknown balance = default", () => {
        expect(cleanSetup({ botIds: ["player-3", "nobody", "player-1"], startingBalance: 250_000, durationMinutes: 30 })).toEqual({
            botIds: ["player-1", "player-3"], // roster order
            startingBalance: 250_000,
            durationMinutes: 30,
            dev: false,
        });
        expect(cleanSetup({ durationMinutes: 12 }).durationMinutes).toBe(10);
    });

    test("dev game: no time limit (durationMinutes null), like the backend's dev: true", () => {
        expect(cleanSetup({ dev: true, durationMinutes: 20 })).toMatchObject({ dev: true, durationMinutes: null });
        expect(cleanSetup({ dev: "yes", durationMinutes: null })).toMatchObject({ dev: false, durationMinutes: 10 });
        expect(cleanSetup({ botIds: [], startingBalance: 7 })).toEqual(DEFAULT_SETUP);
    });
});

describe("game clock", () => {
    const DEV = cleanSetup({ dev: true });

    test("ends `durationMinutes` after it starts; a dev game never ends", () => {
        expect(newClock({ ...DEFAULT_SETUP, durationMinutes: 15 }, 1_000)).toEqual({ startedAt: 1_000, endsAt: 1_000 + 15 * 60_000 });
        expect(newClock(DEV, 1_000)).toEqual({ startedAt: 1_000, endsAt: null });
    });

    test("stored clock: invalid -> null (a new one starts)", () => {
        expect(cleanClock({ startedAt: 5, endsAt: 10 }, DEFAULT_SETUP)).toEqual({ startedAt: 5, endsAt: 10 });
        expect(cleanClock({ startedAt: 10, endsAt: 5 }, DEFAULT_SETUP)).toBeNull();
        expect(cleanClock({ startedAt: 5, endsAt: null }, DEFAULT_SETUP)).toBeNull();
        expect(cleanClock({ endsAt: "soon" }, DEFAULT_SETUP)).toBeNull();
        expect(cleanClock(null, DEFAULT_SETUP)).toBeNull();
    });

    test("dev game: a stored end time is ignored", () => {
        expect(cleanClock({ startedAt: 5, endsAt: 10 }, DEV)).toEqual({ startedAt: 5, endsAt: null });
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
