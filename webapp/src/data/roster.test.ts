import { expect, test } from "bun:test";
import { BOT_CHARACTERS } from "@/entities/player/player";
import type { ServerProfile } from "@/online/api";
import { BUNDLED_ROSTER, mergeRoster } from "./roster";

const profile = (id: string, display_name: string, avatar = `players/${id}.jpg`): ServerProfile => ({
    id,
    display_name,
    avatar,
    persona: "p",
    voice: "v",
    playstyle: "s",
    sample_lines: [],
    reference_quotes: [],
    wins: 0,
});
const server = () => BOT_CHARACTERS.map((c) => profile(c.profileId, c.name));

test("offline: the bundled roster, dev ids player-1…", () => {
    expect(mergeRoster(null)).toBe(BUNDLED_ROSTER);
    expect(BUNDLED_ROSTER).toHaveLength(BOT_CHARACTERS.length);
    expect(BUNDLED_ROSTER[0]).toMatchObject({ id: "player-1", name: "Anthony Soprano", character: "tony-soprano", avatar: null });
    expect(BUNDLED_ROSTER.at(-1)).toMatchObject({ id: `player-${BOT_CHARACTERS.length}`, character: "patsy-parisi" });
});

test("online: bundled characters keep their dev ids, whatever order the server sends", () => {
    const merged = mergeRoster([...server()].reverse());
    expect(merged.map((b) => b.id)).toEqual(BUNDLED_ROSTER.map((b) => b.id));
    expect(merged.map((b) => b.character)).toEqual(BOT_CHARACTERS.map((c) => c.profileId));
});

test("characters added on /admin join with bot-<id>; renames and uploads come from the server", () => {
    const list = server();
    list[0] = profile("tony-soprano", "Tony", "/profiles/tony-soprano/avatar?v=2");
    list.push(profile("new-guy", "New Guy"));
    const merged = mergeRoster(list);
    expect(merged[0]).toMatchObject({ id: "player-1", name: "Tony", avatar: "/profiles/tony-soprano/avatar?v=2" });
    expect(merged.at(-1)).toMatchObject({ id: "bot-new-guy", name: "New Guy", character: "new-guy", avatar: "players/new-guy.jpg" });
    expect(merged).toHaveLength(BOT_CHARACTERS.length + 1);
});

test("characters retired on the server (not in GET /profiles) drop out; the others keep their ids", () => {
    const merged = mergeRoster(server().filter((p) => p.id !== "feech-la-manna"));
    expect(merged.some((b) => b.character === "feech-la-manna")).toBe(false);
    expect(merged.find((b) => b.character === "christopher-moltisanti")?.id).toBe("player-3");
});
