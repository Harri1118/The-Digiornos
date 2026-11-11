import { PROFILE_ICONS } from "@/data/profileIcons";
import { ProfileIconView } from "../playerAvatar";

// Profile icon choice (Settings for dev games, Register for an online account). Real radio buttons,
// visually hidden, so arrow keys move between icons. `name` keeps two pickers on a page apart.
export default function IconPicker({ name, value, onChange }: { name: string; value: string; onChange: (iconId: string) => void }) {
  return (
    <fieldset className="menu-fieldset">
      <legend className="menu-label">Profile icon</legend>
      <div className="icon-picker">
        {PROFILE_ICONS.map((icon) => (
          <label key={icon.id} className="icon-option" title={icon.label}>
            <input
              type="radio"
              name={name}
              value={icon.id}
              checked={value === icon.id}
              onChange={() => onChange(icon.id)}
              className="visually-hidden"
            />
            <span className="icon-option-disc" aria-hidden="true">
              <ProfileIconView iconId={icon.id} />
            </span>
            <span className="visually-hidden">{icon.label}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
