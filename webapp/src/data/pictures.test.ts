import { expect, test } from "bun:test";
import { BACKEND_URL } from "@/online/config";
import { PLAYER_AVATARS, PROFILE_PICTURES } from "./playerAvatars";
import { playerPicture, profilePicture } from "./pictures";

test("a bundled character shows its bundled picture", () => {
    expect(profilePicture("tony-soprano", "players/tony-soprano.jpg")).toBe(PROFILE_PICTURES["tony-soprano"]!);
    expect(profilePicture("tony-soprano")).toBe(PROFILE_PICTURES["tony-soprano"]!);
});

test("a picture uploaded on /admin wins, served by the backend", () => {
    const path = "/profiles/tony-soprano/avatar?v=1731312000000";
    expect(profilePicture("tony-soprano", path)).toBe(`${BACKEND_URL}${path}`);
    expect(profilePicture("new-guy", "/profiles/new-guy/avatar?v=1")).toBe(`${BACKEND_URL}/profiles/new-guy/avatar?v=1`);
});

test("no bundled or uploaded picture → null (initials)", () => {
    expect(profilePicture("new-guy", "players/new-guy.jpg")).toBeNull();
    expect(profilePicture(undefined, null)).toBeNull();
});

test("players: by character, else by dev id", () => {
    expect(playerPicture({ id: "uuid-1", character: "silvio-dante" })).toBe(PROFILE_PICTURES["silvio-dante"]!);
    expect(playerPicture({ id: "player-5" })).toBe(PLAYER_AVATARS["player-5"]!);
    expect(playerPicture({ id: "player-0" })).toBeNull();
});
