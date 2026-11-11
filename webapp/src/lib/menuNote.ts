// A one-off note for the menu after being sent back to it (e.g. "That game was cleared from the
// server"). Kept in sessionStorage so it survives the navigation; the menu shows it once.
const KEY = "digiornos.menuNote";

export function setMenuNote(text: string) {
  try {
    sessionStorage.setItem(KEY, text);
  } catch {
    // storage blocked: no note
  }
}

export function takeMenuNote(): string | null {
  try {
    const text = sessionStorage.getItem(KEY);
    sessionStorage.removeItem(KEY);
    return text;
  } catch {
    return null;
  }
}
