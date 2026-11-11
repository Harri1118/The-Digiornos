import { expect, test } from "bun:test";
import { BOT_CHARACTERS } from "@/entities/player/player";
import { BOTS } from "@/game/setup";
import { PLAYER_AVATARS, PROFILE_PICTURES } from "./playerAvatars";

// Every bot character has its picture, by player id (dev games) and by its explicit profile id
// (online games; BOT_CHARACTERS in player.ts), and it's the same picture.
test.each(BOTS.map((b, i) => [b.name, b.id, BOT_CHARACTERS[i]!.profileId] as const))("%s has a picture", (_name, id, profileId) => {
    expect(PLAYER_AVATARS[id]).toBeTruthy();
    expect(PROFILE_PICTURES[profileId]).toBe(PLAYER_AVATARS[id]);
});

test("profile ids are unique, and every picture belongs to a bot", () => {
    const ids = BOT_CHARACTERS.map((b) => b.profileId);
    expect(new Set(ids).size).toBe(ids.length);
    expect(Object.keys(PROFILE_PICTURES).sort()).toEqual([...ids].sort());
    expect(Object.keys(PLAYER_AVATARS).length).toBe(BOTS.length);
});
