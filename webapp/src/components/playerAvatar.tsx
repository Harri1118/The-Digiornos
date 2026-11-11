import type { Player } from "@/entities/player/player";
import { PLAYER_AVATARS, PROFILE_PICTURES } from "@/data/playerAvatars";
import { profileIcon } from "@/data/profileIcons";

export const initialsOf = (name: string) => name.split(" ").map((w) => w[0]).join("").slice(0, 2);

// A profile icon (lucide glyph in a coloured disc) filling whatever avatar circle it's put in.
export function ProfileIconView({ iconId }: { iconId: string | undefined }) {
  const icon = profileIcon(iconId);
  if (!icon) return null;
  return (
    <span className="profile-icon" style={{ background: `var(--profile-${icon.color})` }}>
      <icon.Icon aria-hidden="true" />
    </span>
  );
}

// What goes inside a player's avatar circle: a human's profile icon, a bot's picture (by profile online,
// by player id in dev games), else initials.
export function AvatarContent({ player }: { player: Player }) {
  if (profileIcon(player.icon)) return <ProfileIconView iconId={player.icon} />;
  const picture = (player.character && PROFILE_PICTURES[player.character]) || PLAYER_AVATARS[player.id];
  return picture ? <img src={picture} alt="" /> : <>{initialsOf(player.name)}</>;
}
