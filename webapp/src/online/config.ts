// Where the game server (backend) and the parcel API live. Set at build time with public env vars,
// which Bun inlines into the browser bundle (bunfig.toml [serve.static] env = "BUN_PUBLIC_*" for the
// dev server and `bun run start`; build.ts passes the same filter to Bun.build):
//   BUN_PUBLIC_BACKEND_URL  e.g. https://digiornos-backend.up.railway.app   (default http://localhost:8080)
//   BUN_PUBLIC_PARCEL_URL   e.g. https://digiornos-parcels.up.railway.app   (default http://localhost:4000)
// Only literal `process.env.X` references are inlined; when a variable isn't set the reference stays
// as is, and `process` doesn't exist in the browser, hence the typeof guard.

const env = (value: string | undefined, fallback: string) => (value || fallback).replace(/\/+$/, "");

export const BACKEND_URL = env(typeof process !== "undefined" ? process.env.BUN_PUBLIC_BACKEND_URL : undefined, "http://localhost:8080");
export const PARCEL_URL = env(typeof process !== "undefined" ? process.env.BUN_PUBLIC_PARCEL_URL : undefined, "http://localhost:4000");
