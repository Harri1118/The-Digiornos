import { useState, type SubmitEvent } from "react";
import { PROFILE_ICONS } from "@/data/profileIcons";
import { MAX_NAME, nameError, saveSettings, type UserSettings } from "@/game/setup";
import { ProfileIconView } from "../playerAvatar";
import MenuPanel from "./menuPanel";

type SettingsPanelProps = {
  settings: UserSettings;
  onSaved: (settings: UserSettings) => void;
  onClose: () => void;
};

// Display name and profile icon, saved in localStorage; the next game uses them.
export default function SettingsPanel({ settings, onSaved, onClose }: SettingsPanelProps) {
  const [name, setName] = useState(settings.name);
  const [iconId, setIconId] = useState(settings.iconId);
  // Show the name error only once the user has typed (not for the saved name).
  const [touched, setTouched] = useState(false);
  const [saved, setSaved] = useState(false);
  const error = nameError(name);
  const length = name.trim().length;

  const handleSubmit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    setTouched(true);
    if (error) return;
    const next = { name: name.trim(), iconId };
    saveSettings(next);
    onSaved(next);
    setName(next.name);
    setSaved(true);
  };

  return (
    <MenuPanel title="Settings" onClose={onClose}>
      <form className="menu-form" onSubmit={handleSubmit} noValidate>
        <div className="menu-field">
          <label htmlFor="settings-name" className="menu-label">Display name</label>
          <input
            id="settings-name"
            className="menu-input"
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              setTouched(true);
              setSaved(false);
            }}
            autoComplete="nickname"
            aria-invalid={touched && !!error}
            aria-describedby="settings-name-hint"
            required
          />
          <span id="settings-name-hint" className={`menu-hint ${touched && error ? "is-error" : ""}`}>
            {touched && error ? error : `${length}/${MAX_NAME} characters`}
          </span>
        </div>

        <fieldset className="menu-fieldset">
          <legend className="menu-label">Profile icon</legend>
          {/* Real radio buttons (visually hidden): arrow keys move between icons. */}
          <div className="icon-picker">
            {PROFILE_ICONS.map((icon) => (
              <label key={icon.id} className="icon-option" title={icon.label}>
                <input
                  type="radio"
                  name="profile-icon"
                  value={icon.id}
                  checked={iconId === icon.id}
                  onChange={() => {
                    setIconId(icon.id);
                    setSaved(false);
                  }}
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

        <div className="menu-form-actions">
          <span className="menu-saved" role="status">{saved ? "Saved" : ""}</span>
          <button type="submit" className="menu-btn menu-btn-primary" disabled={touched && !!error}>
            Save
          </button>
        </div>
      </form>
    </MenuPanel>
  );
}
