// Where the game server (backend) lives: the browser's only server (parcel details come through it
// too, so the parcel API can stay private). Set at build time with a public env var,
// which Bun inlines into the browser bundle (bunfig.toml [serve.static] env = "BUN_PUBLIC_*" for the
// dev server and `bun run start`; build.ts passes the same filter to Bun.build):
//   BUN_PUBLIC_BACKEND_URL  e.g. https://digiornos-backend.up.railway.app   (default http://localhost:8080)
// Only literal `process.env.X` references are inlined; when a variable isn't set the reference stays
// as is, and `process` doesn't exist in the browser, so reading it throws: hence the try. (Not a
// `typeof process` guard: the guard isn't inlined, so it was false in the browser even when the
// variable was set, and every build called the defaults.)

const env = (read: () => string | undefined, fallback: string) => {
  let value: string | undefined;
  try {
    value = read();
  } catch {
    // not set: `process` is undefined in the browser
  }
  return (value || fallback).replace(/\/+$/, "");
};

export const BACKEND_URL = env(() => process.env.BUN_PUBLIC_BACKEND_URL, "http://localhost:8080");

// The menu's donation link ("Help a wiseguy out"). The page doesn't exist yet: swap in the real
// link here, or set BUN_PUBLIC_DONATE_URL at build time.
export const DONATE_URL = env(() => process.env.BUN_PUBLIC_DONATE_URL, "https://example.com/donate");
