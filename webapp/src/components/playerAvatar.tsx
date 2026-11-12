import type { Player } from "@/entities/player/player";
import { playerPicture } from "@/data/pictures";
import { useRoster } from "@/data/roster";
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

// A player's picture URL (data/pictures.ts: uploaded on /admin, else bundled; the roster has the
// uploaded paths), or null: a human's profile icon, or initials.
export function usePlayerPicture(player: Player): string | null {
  const roster = useRoster();
  if (profileIcon(player.icon)) return null;
  const character = player.character ?? roster.find((b) => b.id === player.id)?.character;
  const avatar = character ? roster.find((b) => b.character === character)?.avatar : null;
  return playerPicture({ id: player.id, character }, avatar);
}

// What goes inside a player's avatar circle: a human's profile icon, a bot's picture, else initials.
export function AvatarContent({ player }: { player: Player }) {
  const picture = usePlayerPicture(player);
  if (profileIcon(player.icon)) return <ProfileIconView iconId={player.icon} />;
  return picture ? <img src={picture} alt="" /> : <>{initialsOf(player.name)}</>;
}
