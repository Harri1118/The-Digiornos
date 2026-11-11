import { BACKEND_URL } from "@/online/config";
import { PLAYER_AVATARS, PROFILE_PICTURES } from "./playerAvatars";

// A character's picture, the one place that decides it:
//   1. a picture uploaded on /admin (the server's `avatar` is then a path, "/profiles/<id>/avatar?v=…"),
//   2. else the bundled picture for that profile id (src/assets/players/<id>.jpg),
//   3. else null: show initials.
// An upload wins over the bundled picture, so replacing a bundled character's picture on /admin works.
export function profilePicture(profileId: string | null | undefined, avatar?: string | null): string | null {
    if (avatar?.startsWith("/")) return BACKEND_URL + avatar;
    return (profileId && PROFILE_PICTURES[profileId]) || null;
}

// A player's picture: by its character (online agents, roster bots), else by dev id (bundled bots).
export function playerPicture(player: { id: string; character?: string }, avatar?: string | null): string | null {
    return profilePicture(player.character, avatar) ?? PLAYER_AVATARS[player.id] ?? null;
}
