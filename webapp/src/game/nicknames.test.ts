import { expect, test } from "bun:test";
import { BOT_CHARACTERS } from "@/entities/player/player";
import { NICKNAMES } from "./nicknames";

const names = new Set(BOT_CHARACTERS.map((b) => b.name));

test("every nickname belongs to a real character", () => {
    expect(Object.keys(NICKNAMES).filter((n) => !names.has(n))).toEqual([]);
});

test("no nickname points at two characters, or is another character's display name", () => {
    const owner = new Map<string, string>();
    for (const [name, nicks] of Object.entries(NICKNAMES)) {
        for (const nick of nicks) {
            const key = nick.toLowerCase();
            expect(owner.get(key) ?? name).toBe(name);
            owner.set(key, name);
            expect([...names].some((n) => n !== name && n.toLowerCase() === key)).toBe(false);
        }
    }
});
