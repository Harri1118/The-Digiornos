import { describe, expect, test } from "bun:test";
import { HEALTH, type Property } from "@/entities/property/property";
import { PLAYER_STATUS, ROLE, type Player } from "@/entities/player/player";
import { bidError, parseCommand, statusCard, suggest, type CommandContext } from "./commands";

const player = (id: string, name: string, extra: Partial<Player> = {}): Player => ({
    id, name, balance: 100_000, role: ROLE.MADE, status: PLAYER_STATUS.ACTIVE, foreclosures: 0, ...extra,
});
const property = (id: number, address: string, owned_by: string | null, extra: Partial<Property> = {}): Property => ({
    id, address, rawObj: {} as Property["rawObj"], owned_by, worth: 20_000, status_health: HEALTH.INTACT,
    details: { Borough: null, ZipCode: null, curtaxclass: "1", AssessTot: null, AssessLand: null, Shape_Area: null },
    vested: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...extra,
});

const ME = player("me", "Antonio Alto", { role: ROLE.CAPO });
const TONY = player("tony", "Tony Soprano");
const TONY_B = player("tonyb", "Tony Blundetto");
const SIL = player("sil", "Silvio Dante");
const PAULIE = player("paulie", "Paulie Walnuts", { status: PLAYER_STATUS.JAILED, foreclosures: 5 });

const FIRST = property(1, "215 First St, Cambridge, MA 2142", "me");
// Starts with FIRST's whole address: the longer one must win when it's typed out.
const FIRST_UNIT = property(2, "215 First St, Cambridge, MA 2142, Unit 4", "me");
const GLAD = property(3, "3 Gladstone St, East Boston, MA 2128-2612", "tony");
const MARKET = property(4, "1424 W OLYMPIC BLVD, 90015", null);
const SEIZED = property(5, "920 S MATEO ST, 90021", null, { foreclosed: true, burns: 4 });
const BURNT = property(6, "12 Main St", "me", { burns: 3, status_health: HEALTH.DISREPAIR, vested: 5000, apy: 0.05 });

const ctx: CommandContext = {
    me: ME,
    others: [TONY, TONY_B, SIL, PAULIE],
    properties: [FIRST, FIRST_UNIT, GLAD, MARKET, SEIZED, BURNT],
};

const parsed = (input: string) => {
    const r = parseCommand(input, ctx);
    if (!r.ok) throw new Error(`expected a command, got: ${r.error}`);
    return r.command;
};
const error = (input: string) => {
    const r = parseCommand(input, ctx);
    if (r.ok) throw new Error(`expected an error, got: ${JSON.stringify(r.command.name)}`);
    return r.error;
};
const labels = (input: string) => suggest(input, ctx).map((s) => s.label);
const values = (input: string) => suggest(input, ctx).map((s) => s.value);

describe("parseCommand", () => {
    test("addresses with commas and multi-word names around 'to'", () => {
        expect(parsed("/transfer 215 First St, Cambridge, MA 2142 to Tony Soprano")).toEqual({ name: "transfer", property: FIRST, to: TONY });
    });

    test("case-insensitive, extra spaces tolerated", () => {
        expect(parsed("  /TRANSFER 215 first st, cambridge, ma 2142   TO   tony soprano  ")).toEqual({ name: "transfer", property: FIRST, to: TONY });
        expect(parsed("/Buy 1424 w olympic blvd, 90015")).toEqual({ name: "buy", property: MARKET });
    });

    test("the longest matching address wins", () => {
        expect(parsed("/sell 215 First St, Cambridge, MA 2142, Unit 4")).toEqual({ name: "sell", property: FIRST_UNIT });
        expect(parsed("/sell 215 First St, Cambridge, MA 2142")).toEqual({ name: "sell", property: FIRST });
        expect(parsed("/transfer 215 First St, Cambridge, MA 2142, Unit 4 to Silvio Dante")).toMatchObject({ property: FIRST_UNIT, to: SIL });
    });

    test("a name must end at a word boundary", () => {
        expect(error("/dm Tony Sopranos")).toBe('No player matches "Tony Sopranos".');
        expect(error("/sell 12 Main Street")).toBe('No property matches "12 Main Street".');
    });

    test("transfer errors name what didn't match", () => {
        expect(error("/transfer 12 Main to Tony Soprano")).toBe('No property matches "12 Main".');
        expect(error("/transfer 12 Main St to Tony")).toBe('No player matches "Tony".');
        expect(error("/transfer 12 Main St")).toBe("Usage: /transfer <address> to <player>");
        expect(error("/transfer")).toBe("Usage: /transfer <address> to <player>");
    });

    test("any property parses (the rules report wrong owners)", () => {
        expect(parsed("/sell 3 Gladstone St, East Boston, MA 2128-2612")).toEqual({ name: "sell", property: GLAD });
    });

    test("bid: public / private", () => {
        expect(parsed("/bid 12 Main St private")).toEqual({ name: "bid", property: BURNT, visibility: "private" });
        expect(parsed("/bid 215 First St, Cambridge, MA 2142 PUBLIC")).toEqual({ name: "bid", property: FIRST, visibility: "public" });
        expect(error("/bid 12 Main St")).toContain("Say public or private");
        expect(error("/bid 99 Nowhere Rd public")).toBe('No property matches "99 Nowhere Rd".');
    });

    test("dm", () => {
        expect(parsed("/dm silvio dante")).toEqual({ name: "dm", player: SIL });
        expect(error("/dm Antonio Alto")).toBe('No player matches "Antonio Alto".');
    });

    test("sitdown lists, duplicates counted once", () => {
        expect(parsed("/sitdown Tony Soprano, Silvio Dante")).toEqual({ name: "sitdown", players: [TONY, SIL] });
        expect(parsed("/sitdown tony soprano,silvio dante, Tony Soprano,")).toEqual({ name: "sitdown", players: [TONY, SIL] });
        expect(error("/sitdown Tony Soprano, Carmela")).toBe('No player matches "Carmela".');
        expect(error("/sitdown Tony Soprano Silvio Dante")).toBe('No player matches "Tony Soprano Silvio Dante".');
    });

    test("status: player or property, 'all' first or last", () => {
        expect(parsed("/status Tony Soprano")).toEqual({ name: "status", target: { kind: "player", player: TONY }, all: false });
        expect(parsed("/status antonio alto")).toMatchObject({ target: { kind: "player", player: ME } });
        expect(parsed("/status all 215 First St, Cambridge, MA 2142")).toEqual({ name: "status", target: { kind: "property", property: FIRST }, all: true });
        expect(parsed("/status 12 Main St ALL")).toEqual({ name: "status", target: { kind: "property", property: BURNT }, all: true });
        expect(error("/status all Carmela")).toBe('No property or player matches "Carmela".');
        expect(error("/status")).toBe("Usage: /status [all] <property|player>");
    });

    test("help, unknown commands", () => {
        expect(parsed("/help")).toEqual({ name: "help" });
        expect(error("/fly me to the moon")).toBe('Unknown command "/fly". Type /help for the list.');
        expect(error("/")).toContain("/help");
        expect(error("/buy")).toBe("Usage: /buy <address>");
    });
});

describe("suggest", () => {
    test("commands after /, prefix first; every command is listed", () => {
        expect(labels("/").length).toBe(9);
        expect(labels("/b")[0]).toBe("/bid <address> public|private");
        expect(labels("/b")).toContain("/burn <address>");
        // "sitdown" contains "t" but doesn't start with it: after the prefix matches
        expect(labels("/t")[0]).toStartWith("/transfer");
        expect(values("/tr")).toEqual(["/transfer "]);
        expect(values("/help")).toEqual([]);
        expect(values("hello")).toEqual([]);
    });

    test("properties fit the command", () => {
        expect(labels("/sell ")).toEqual([FIRST.address, FIRST_UNIT.address, BURNT.address]);
        expect(labels("/buy ")).toEqual([MARKET.address]);
        expect(labels("/sell cambridge")).toEqual([FIRST.address, FIRST_UNIT.address]);
        expect(labels("/sell MAIN")).toEqual([BURNT.address]);
    });

    test("prefix matches come before substring matches", () => {
        // Each group alphabetically: prefix matches, then the others.
        expect(labels("/dm t")).toEqual(["Tony Blundetto", "Tony Soprano", "Paulie Walnuts", "Silvio Dante"]);
    });

    test("transfer: property then ' to ', then other players", () => {
        expect(values("/transfer 12")).toEqual(["/transfer 12 Main St to "]);
        expect(labels("/transfer 12 Main St to ")).toEqual(["Paulie Walnuts", "Silvio Dante", "Tony Blundetto", "Tony Soprano"]);
        expect(values("/transfer 215 First St, Cambridge, MA 2142 TO sil")).toEqual(["/transfer 215 First St, Cambridge, MA 2142 TO Silvio Dante"]);
    });

    test("bid: property then public / private", () => {
        expect(values("/bid 12 m")).toEqual(["/bid 12 Main St "]);
        expect(values("/bid 12 Main St ")).toEqual(["/bid 12 Main St public", "/bid 12 Main St private"]);
        expect(values("/bid 12 Main St pr")).toEqual(["/bid 12 Main St private"]);
    });

    test("sitdown: offered again after each ', ', minus picked and jailed players", () => {
        expect(labels("/sitdown ")).toEqual(["Silvio Dante", "Tony Blundetto", "Tony Soprano"]);
        expect(values("/sitdown Tony Soprano, ")).toEqual([
            "/sitdown Tony Soprano, Silvio Dante, ",
            "/sitdown Tony Soprano, Tony Blundetto, ",
        ]);
        expect(values("/sitdown tony soprano, si")).toEqual(["/sitdown tony soprano, Silvio Dante, "]);
    });

    test("status: players and properties tagged by kind, plus 'all'", () => {
        const s = suggest("/status ", ctx);
        expect(s[0]).toMatchObject({ label: "all", kind: "option", value: "/status all " });
        expect(suggest("/status tony s", ctx)).toEqual([{ label: "Tony Soprano", value: "/status Tony Soprano", kind: "player" }]);
        expect(suggest("/status all main", ctx)).toEqual([{ label: "12 Main St", value: "/status all 12 Main St", kind: "property" }]);
        expect(values("/status Tony Soprano a")).toEqual(["/status Tony Soprano all"]);
    });

    test("a complete final argument closes the list, so Enter sends", () => {
        expect(values("/dm Tony Soprano")).toEqual([]);
        expect(values("/buy 1424 W Olympic Blvd, 90015")).toEqual([]);
        expect(values("/bid 12 Main St public")).toEqual([]);
        expect(values("/status Tony Soprano")).toEqual([]);
        expect(values("/status Tony Soprano all")).toEqual([]);
        expect(values("/sitdown Tony Soprano, Silvio Dante")).toEqual([]);
    });
});

describe("checks and cards", () => {
    test("bid pre-check: owner and jail", () => {
        expect(bidError(ctx, FIRST)).toBeNull();
        expect(bidError(ctx, GLAD)).toBe(`You don't own ${GLAD.address}.`);
        expect(bidError(ctx, SEIZED)).toContain("foreclosed");
        expect(bidError({ ...ctx, me: { ...ME, status: PLAYER_STATUS.JAILED } }, FIRST)).toContain("jail");
        expect(bidError({ ...ctx, over: true }, FIRST)).toBe("The game is over.");
    });

    test("property card", () => {
        const rows = Object.fromEntries(statusCard({ kind: "property", property: BURNT }, ctx).rows.map((r) => [r.label, r.value]));
        expect(rows).toEqual({
            Owner: "Antonio Alto (you)",
            Worth: "$20,000",
            Health: "Burnt",
            "Times burnt": "3 · 50% foreclosure risk",
            Vested: "$5,000 · 5.0% APY",
        });
        expect(statusCard({ kind: "property", property: SEIZED }, ctx).rows[0]!.value).toBe("Bank (foreclosed)");
        expect(statusCard({ kind: "property", property: MARKET }, ctx).rows[0]!.value).toBe("On the market");
    });

    test("player card", () => {
        const card = statusCard({ kind: "player", player: PAULIE }, ctx);
        expect(card.rows.find((r) => r.label === "Status")).toEqual({ label: "Status", value: "Jailed!", alert: true });
        const mine = Object.fromEntries(statusCard({ kind: "player", player: ME }, ctx).rows.map((r) => [r.label, r.value]));
        expect(mine.Properties).toBe("3");
        expect(mine["Portfolio worth"]).toBe("$60,000");
    });
});

describe("nicknames (matching only; the display name is shown and inserted)", () => {
    const ANTHONY = player("a", "Anthony Soprano");
    const BLUNDETTO = player("b", "Tony Blundetto");
    const PUSSY = player("p", 'Salvatore "Big Pussy" Bonpensiero');
    const MELFI = player("m", "Dr. Jennifer Melfi");
    const nctx: CommandContext = { me: ME, others: [BLUNDETTO, PUSSY, ANTHONY, MELFI], properties: [FIRST] };
    const nlabels = (input: string) => suggest(input, nctx).map((s) => s.label);

    test("/dm tony: Anthony Soprano (nickname) and Tony Blundetto; each once", () => {
        expect(nlabels("/dm tony")).toEqual(["Anthony Soprano", "Tony Blundetto"]);
        expect(suggest("/dm tony", nctx)[0]!.value).toBe("/dm Anthony Soprano");
    });

    test("a nickname alone keeps the list open; the display name closes it", () => {
        expect(nlabels("/dm tony").length).toBe(2);
        expect(nlabels("/dm Anthony Soprano")).toEqual([]);
    });

    test("parsing: a nickname finds the player; the longest name still wins", () => {
        expect(parseCommand("/dm tony", nctx)).toEqual({ ok: true, command: { name: "dm", player: ANTHONY } });
        expect(parseCommand("/dm tony blundetto", nctx)).toEqual({ ok: true, command: { name: "dm", player: BLUNDETTO } });
        expect(parseCommand("/dm Big Pussy", nctx)).toEqual({ ok: true, command: { name: "dm", player: PUSSY } });
        expect(parseCommand("/dm sal", nctx)).toEqual({ ok: true, command: { name: "dm", player: PUSSY } });
        expect(parseCommand("/dm melfi", nctx)).toEqual({ ok: true, command: { name: "dm", player: MELFI } });
        expect(parseCommand("/sitdown tony, melfi", nctx)).toEqual({ ok: true, command: { name: "sitdown", players: [ANTHONY, MELFI] } });
        expect(parseCommand("/status all Pussy", nctx)).toMatchObject({ ok: true, command: { target: { kind: "player", player: PUSSY }, all: true } });
    });

    test("suggestions show and insert display names for nicknames", () => {
        expect(nlabels("/dm puss")).toEqual(['Salvatore "Big Pussy" Bonpensiero']);
        expect(nlabels("/dm melf")).toEqual(["Dr. Jennifer Melfi"]);
        expect(suggest("/status mel", nctx).find((s) => s.kind === "player")).toMatchObject({ label: "Dr. Jennifer Melfi", value: "/status Dr. Jennifer Melfi" });
    });
});
