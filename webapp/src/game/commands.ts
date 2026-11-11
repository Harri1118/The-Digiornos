import { HEALTH, type Property } from "@/entities/property/property";
import { byName } from "@/lib/names";
import { nicknamesOf } from "./nicknames";
import type { Player } from "@/entities/player/player";
import { foreclosureChance, GAME_OVER_MESSAGE, isJailed, JAIL_MESSAGE, type Visibility } from "./rules";

// Chat commands ("/transfer 215 First St, Cambridge, MA 2142 to Tony Soprano"), as pure functions:
// `suggest` builds the autocomplete list for what's typed so far, `parseCommand` reads a finished
// command. The chat composer runs the result (components/ui/chatComposer.tsx).
//
// Addresses and names contain spaces and commas, so arguments are never split on them: at each
// argument position the longest known address / name that the text starts with wins (case-insensitive).

// What the commands can see: the current player, everyone else, and every property.
export type CommandContext = {
    me: Player;
    others: Player[];
    properties: Property[];
    // The game has ended: commands that act are refused.
    over?: boolean;
};

export type Command =
    | { name: "transfer"; property: Property; to: Player }
    | { name: "bid"; property: Property; visibility: Visibility }
    | { name: "dm"; player: Player }
    | { name: "sitdown"; players: Player[] }
    | { name: "status"; target: StatusTarget; all: boolean }
    | { name: "buy" | "sell" | "burn"; property: Property }
    | { name: "help" };

export type StatusTarget = { kind: "property"; property: Property } | { kind: "player"; player: Player };

export type Suggestion = {
    // What the list shows, and the whole input after picking it (text so far + pick + separator).
    label: string;
    value: string;
    kind: "command" | "property" | "player" | "option";
    // A short note next to the label (a command's description).
    detail?: string;
};

export const COMMANDS = [
    { name: "transfer", usage: "/transfer <address> to <player>", description: "Give one of your properties to another player" },
    { name: "bid", usage: "/bid <address> public|private", description: "Put one of your properties up for auction" },
    { name: "dm", usage: "/dm <player>", description: "Open a direct chat with a player" },
    { name: "sitdown", usage: "/sitdown <player>, <player>, …", description: "Call a sitdown with two or more players" },
    { name: "status", usage: "/status [all] <property|player>", description: "Stats card (add all to share it with the chat)" },
    { name: "buy", usage: "/buy <address>", description: "Buy a property on the market" },
    { name: "sell", usage: "/sell <address>", description: "Sell one of your properties (30% over its worth)" },
    { name: "burn", usage: "/burn <address>", description: "Burn one of your properties for the insurance" },
    { name: "help", usage: "/help", description: "List every command" },
] as const;

export const STICKER_TRIGGER = ":sticker";
export const STICKER_HELP = { usage: STICKER_TRIGGER, description: "Pick an emoji sticker to send" };

export type CommandName = (typeof COMMANDS)[number]["name"];
type Parsed = { ok: true; command: Command } | { ok: false; error: string };

const MAX_SUGGESTIONS = 8;
const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const usage = (name: CommandName) => `Usage: ${COMMANDS.find((c) => c.name === name)!.usage}`;

// Which properties each argument offers. Parsing matches every property (so a wrong pick gets a clear
// "You don't own …" from the rules instead of "No property matches").
const mine = (ctx: CommandContext) => ctx.properties.filter((p) => p.owned_by === ctx.me.id && !p.foreclosed);
const onMarket = (ctx: CommandContext) => ctx.properties.filter((p) => p.owned_by === null && !p.foreclosed);

// ---- matching ----

// `name` is what's matched against what was typed; `label` (if set) is what's shown and inserted:
// a nickname matches, but the suggestion shows and inserts the display name.
type Named<T> = { name: string; value: T; label?: string };
const properties = (list: Property[]): Named<Property>[] => list.map((p) => ({ name: p.address, value: p }));
// Alphabetically, so suggestions list players in name order (prefix matches first, see `rank`).
const players = (list: Player[]): Named<Player>[] =>
    byName(list).flatMap((p) => [{ name: p.name, value: p }, ...nicknamesOf(p.name).map((nick) => ({ name: nick, value: p, label: p.name }))]);

// The longest candidate the text starts with, ending at a word boundary (end, space or comma), and
// what's left after it. "215 First St" must not match "215 First Street".
function matchLongest<T>(text: string, candidates: Named<T>[]): { value: T; rest: string } | null {
    const lower = text.toLowerCase();
    let best: Named<T> | null = null;
    for (const c of candidates) {
        const name = c.name.toLowerCase();
        if (!name || !lower.startsWith(name)) continue;
        const next = text[name.length];
        if (next !== undefined && next !== " " && next !== ",") continue;
        if (!best || name.length > best.name.length) best = c;
    }
    return best ? { value: best.value, rest: text.slice(best.name.length) } : null;
}

// The whole text (give or take outer spaces) is one candidate.
function matchWhole<T>(text: string, candidates: Named<T>[]): T | null {
    const m = matchLongest(text.trim(), candidates);
    return m && m.rest.trim() === "" ? m.value : null;
}

// "/name rest": the command name (lower case) and everything after the first space.
function splitCommand(input: string): { name: string; rest: string; hasSpace: boolean } | null {
    const m = /^\/(\S*)(\s(.*))?$/s.exec(input);
    if (!m) return null;
    return { name: m[1]!.toLowerCase(), rest: m[3] ?? "", hasSpace: m[2] !== undefined };
}

const isCommandName = (name: string): name is CommandName => COMMANDS.some((c) => c.name === name);

// ---- parsing ----

const noProperty = (text: string): Parsed => ({ ok: false, error: text.trim() ? `No property matches "${text.trim()}".` : "Name a property." });
const noPlayer = (text: string): Parsed => ({ ok: false, error: text.trim() ? `No player matches "${text.trim()}".` : "Name a player." });

// Reads a finished command line. `input` starts with "/".
export function parseCommand(input: string, ctx: CommandContext): Parsed {
    const split = splitCommand(input.trim());
    if (!split || !split.name) return { ok: false, error: "Type a command after /, e.g. /help." };
    const { name } = split;
    if (!isCommandName(name)) return { ok: false, error: `Unknown command "/${name}". Type /help for the list.` };
    const rest = split.rest.trim();
    const allProperties = properties(ctx.properties);

    switch (name) {
        case "help":
            return { ok: true, command: { name } };

        case "buy":
        case "sell":
        case "burn": {
            if (!rest) return { ok: false, error: usage(name) };
            const property = matchWhole(rest, allProperties);
            return property ? { ok: true, command: { name, property } } : noProperty(rest);
        }

        case "dm": {
            if (!rest) return { ok: false, error: usage(name) };
            const player = matchWhole(rest, players(ctx.others));
            return player ? { ok: true, command: { name, player } } : noPlayer(rest);
        }

        case "transfer": {
            if (!rest) return { ok: false, error: usage(name) };
            const m = matchLongest(rest, allProperties);
            const to = m && /^\s+to\s+(.*)$/is.exec(m.rest);
            if (!m || !to) {
                // Name what didn't match: the text before " to " if there is one.
                const before = /^(.*?)\s+to(\s|$)/is.exec(rest)?.[1] ?? rest;
                return m ? { ok: false, error: usage(name) } : noProperty(before);
            }
            const player = matchWhole(to[1]!, players(ctx.others));
            return player ? { ok: true, command: { name, property: m.value, to: player } } : noPlayer(to[1]!);
        }

        case "bid": {
            if (!rest) return { ok: false, error: usage(name) };
            const m = matchLongest(rest, allProperties);
            if (!m) return noProperty(rest.replace(/\s+(public|private)$/i, ""));
            const visibility = m.rest.trim().toLowerCase();
            if (visibility !== "public" && visibility !== "private") return { ok: false, error: `Say public or private: ${usage(name).slice(7)}` };
            return { ok: true, command: { name, property: m.value, visibility } };
        }

        case "sitdown": {
            if (!rest) return { ok: false, error: usage(name) };
            const picked: Player[] = [];
            let text = rest;
            while (text) {
                const m = matchLongest(text, players(ctx.others));
                if (!m) return noPlayer(text.split(",")[0]!);
                // Listing someone twice still counts them once.
                if (!picked.includes(m.value)) picked.push(m.value);
                const sep = /^\s*(,\s*|$)/.exec(m.rest);
                if (!sep) return noPlayer(text.split(",")[0]!);
                text = m.rest.slice(sep[0].length);
            }
            return { ok: true, command: { name, players: picked } };
        }

        case "status": {
            if (!rest) return { ok: false, error: usage(name) };
            const targets = statusTargets(ctx);
            // "all" can come first or last; a target named exactly like the whole text wins.
            const tries: [string, boolean][] = [[rest, false]];
            const lead = /^all\s+(.*)$/is.exec(rest);
            const trail = /^(.*?)\s+all$/is.exec(rest);
            if (lead) tries.push([lead[1]!, true]);
            if (trail) tries.push([trail[1]!, true]);
            for (const [text, all] of tries) {
                const target = matchWhole(text, targets);
                if (target) return { ok: true, command: { name, target, all } };
            }
            const shown = lead?.[1] ?? trail?.[1] ?? rest;
            return { ok: false, error: `No property or player matches "${shown.trim()}".` };
        }
    }
}

// Players first (including you), then properties.
const statusTargets = (ctx: CommandContext): Named<StatusTarget>[] => [
    ...byName([ctx.me, ...ctx.others]).flatMap((player) => {
        const value = { kind: "player" as const, player };
        return [{ name: player.name, value }, ...nicknamesOf(player.name).map((nick) => ({ name: nick, value, label: player.name }))];
    }),
    ...ctx.properties.map((property) => ({ name: property.address, value: { kind: "property" as const, property } })),
];

// ---- suggestions ----

// Case-insensitive substring match, prefix matches first, capped.
// Each value once (a player may match by name and by nickname): its best match wins.
function rank<T>(query: string, candidates: Named<T>[], max = MAX_SUGGESTIONS): Named<T>[] {
    const q = query.trim().toLowerCase();
    const prefix: Named<T>[] = [];
    const inside: Named<T>[] = [];
    for (const c of candidates) {
        const name = c.name.toLowerCase();
        if (name.startsWith(q)) prefix.push(c);
        else if (name.includes(q)) inside.push(c);
    }
    const seen = new Set<T>();
    return [...prefix, ...inside].filter((c) => !seen.has(c.value) && (seen.add(c.value), true)).slice(0, max);
}

// The argument typed is exactly a display name (a nickname alone keeps the list open: "tony" is also
// the start of "Tony Blundetto").
const isComplete = (ranked: Named<unknown>[], query: string) =>
    ranked.some((c) => !c.label && c.name.toLowerCase() === query.trim().toLowerCase());

// The autocomplete list for what's typed so far: commands after "/", then whatever the current
// argument expects. Empty when nothing fits or the argument is already complete (so Enter sends).
export function suggest(input: string, ctx: CommandContext): Suggestion[] {
    const split = splitCommand(input);
    if (!split) return [];

    if (!split.hasSpace) {
        const commands = COMMANDS.map((c) => ({ name: c.name, value: c }));
        // Every command fits (there are only nine), so /help is never cut off.
        return rank(split.name, commands, COMMANDS.length)
            .filter((c) => `/${c.name}` !== input.toLowerCase() || c.name !== "help")
            .map(({ value: c }) => ({
                label: c.usage,
                value: c.name === "help" ? "/help" : `/${c.name} `,
                kind: "command" as const,
                detail: c.description,
            }));
    }
    if (!isCommandName(split.name)) return [];

    const { rest } = split;
    // Everything before the argument being typed, kept as typed.
    const head = input.slice(0, input.length - rest.length);
    const list = (prefix: string, query: string, kind: Suggestion["kind"], candidates: Named<unknown>[], sep: string): Suggestion[] => {
        const ranked = rank(query, candidates);
        // The argument is already complete and nothing follows it: no list, so Enter sends.
        if (!sep && isComplete(ranked, query)) return [];
        return ranked.map((c) => ({ label: c.label ?? c.name, value: prefix + (c.label ?? c.name) + sep, kind }));
    };

    switch (split.name) {
        case "help":
            return [];
        case "buy":
            return list(head, rest, "property", properties(onMarket(ctx)), "");
        case "sell":
        case "burn":
            return list(head, rest, "property", properties(mine(ctx)), "");
        case "dm":
            return list(head, rest, "player", players(ctx.others), "");

        case "transfer": {
            const m = matchLongest(rest, properties(mine(ctx)));
            const to = m && /^\s+to\s+/i.exec(m.rest);
            if (m && to) {
                const query = m.rest.slice(to[0].length);
                return list(input.slice(0, input.length - query.length), query, "player", players(ctx.others), "");
            }
            return list(head, rest, "property", properties(mine(ctx)), " to ");
        }

        case "bid": {
            const m = matchLongest(rest, properties(mine(ctx)));
            if (m && /^\s/.test(m.rest)) {
                const query = m.rest.trimStart();
                const options = (["public", "private"] as const).map((v) => ({ name: v, value: v }));
                return list(input.slice(0, input.length - query.length), query, "option", options, "");
            }
            return list(head, rest, "property", properties(mine(ctx)), " ");
        }

        case "sitdown": {
            // Skip past the players already listed ("Tony Soprano, Silvio Dante, "); offer the rest.
            const picked: Player[] = [];
            let text = rest;
            for (;;) {
                const m = matchLongest(text, players(ctx.others));
                const sep = m && /^\s*,\s*/.exec(m.rest);
                if (!m || !sep) break;
                picked.push(m.value);
                text = m.rest.slice(sep[0].length);
            }
            const free = ctx.others.filter((p) => !picked.includes(p) && !isJailed(p));
            // A complete name can end the list: close it so Enter sends (typing ", " offers more).
            if (matchWhole(text, players(ctx.others).filter((c) => !c.label))) return [];
            return list(input.slice(0, input.length - text.length), text, "player", players(free), ", ");
        }

        case "status": {
            const lead = /^all\s+/i.exec(rest);
            const query = lead ? rest.slice(lead[0].length) : rest;
            const prefix = input.slice(0, input.length - query.length);
            const targets = statusTargets(ctx);
            const target = matchLongest(query, targets);
            // A complete target followed by a space: offer "all" at the end.
            if (target && !lead && /^\s+\S*$/.test(target.rest)) {
                const word = target.rest.trimStart();
                if (word.toLowerCase() === "all" || !"all".startsWith(word.toLowerCase())) return [];
                return [{ label: "all", value: input.slice(0, input.length - word.length) + "all", kind: "option", detail: "Share it with the chat" }];
            }
            const ranked = rank(query, targets);
            if (isComplete(ranked, query)) return [];
            const out: Suggestion[] = ranked.map(({ name, value, label }) => ({ label: label ?? name, value: prefix + (label ?? name), kind: value.kind }));
            // "all" first while nothing (or a start of "all") is typed.
            if (!lead && "all".startsWith(query.toLowerCase())) {
                out.unshift({ label: "all", value: `${head}all `, kind: "option", detail: "Share it with the chat" });
            }
            return out.slice(0, MAX_SUGGESTIONS);
        }
    }
}

// ---- checks and cards for the composer ----

// /bid only opens the auction window, so check here what startAuction would refuse.
export function bidError(ctx: CommandContext, property: Property): string | null {
    if (ctx.over) return GAME_OVER_MESSAGE;
    if (property.foreclosed) return `${property.address} was foreclosed: it's off the market for good.`;
    if (property.owned_by !== ctx.me.id) return `You don't own ${property.address}.`;
    if (isJailed(ctx.me)) return JAIL_MESSAGE;
    return null;
}

export type CardRow = { label: string; value: string; alert?: boolean };
// `stacked`: each value under its label (for long labels, like the help card's usages).
export type Card = { title: string; rows: CardRow[]; stacked?: boolean };

// /status: a snapshot of the stats at the moment it was asked (it's a chat message, so it doesn't update).
export function statusCard(target: StatusTarget, ctx: CommandContext): Card {
    const everyone = [ctx.me, ...ctx.others];
    if (target.kind === "property") {
        const p = target.property;
        const ownerName = everyone.find((pl) => pl.id === p.owned_by)?.name ?? "Unknown player";
        const owner = p.foreclosed ? "Bank (foreclosed)" : p.owned_by === null ? "On the market" : p.owned_by === ctx.me.id ? `${ownerName} (you)` : ownerName;
        const risk = foreclosureChance(p);
        return {
            title: p.address,
            rows: [
                { label: "Owner", value: owner },
                { label: "Worth", value: usd(p.worth) },
                { label: "Health", value: p.status_health === HEALTH.DISREPAIR ? "Burnt" : p.status_health, alert: p.status_health === HEALTH.DISREPAIR },
                {
                    label: "Times burnt",
                    value: `${p.burns}${risk > 0 && !p.foreclosed ? ` · ${Math.round(risk * 100)}% foreclosure risk` : ""}`,
                    alert: risk > 0 && !p.foreclosed,
                },
                { label: "Vested", value: p.vested ? `${usd(p.vested)} · ${(p.apy * 100).toFixed(1)}% APY` : "None" },
            ],
        };
    }
    const pl = target.player;
    const owned = ctx.properties.filter((p) => p.owned_by === pl.id && !p.foreclosed);
    return {
        title: pl.id === ctx.me.id ? `${pl.name} (you)` : pl.name,
        rows: [
            { label: "Role", value: pl.role },
            { label: "Status", value: isJailed(pl) ? "Jailed!" : pl.status, alert: isJailed(pl) },
            { label: "Balance", value: usd(pl.balance) },
            { label: "Properties", value: String(owned.length) },
            { label: "Portfolio worth", value: usd(owned.reduce((sum, p) => sum + p.worth, 0)) },
            { label: "Foreclosures", value: String(pl.foreclosures), alert: pl.foreclosures > 0 },
        ],
    };
}

export const HELP_CARD: Card = {
    title: "Commands",
    stacked: true,
    rows: [
        ...COMMANDS.map((c) => ({ label: c.usage, value: c.description })),
        { label: STICKER_HELP.usage, value: STICKER_HELP.description },
    ],
};
