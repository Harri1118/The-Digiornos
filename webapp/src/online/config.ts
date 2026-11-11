// Where the game server (backend) and the parcel API live. Set at build time with public env vars,
// which Bun inlines into the browser bundle (bunfig.toml [serve.static] env = "BUN_PUBLIC_*" for the
// dev server and `bun run start`; build.ts passes the same filter to Bun.build):
//   BUN_PUBLIC_BACKEND_URL  e.g. https://digiornos-backend.up.railway.app   (default http://localhost:8080)
//   BUN_PUBLIC_PARCEL_URL   e.g. https://digiornos-parcels.up.railway.app   (default http://localhost:4000)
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
export const PARCEL_URL = env(() => process.env.BUN_PUBLIC_PARCEL_URL, "http://localhost:4000");
