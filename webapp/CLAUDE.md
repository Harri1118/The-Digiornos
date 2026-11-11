---
description: Use Bun instead of Node.js, npm, pnpm, or vite.
globs: "*.ts, *.tsx, *.html, *.css, *.js, *.jsx, package.json"
alwaysApply: false
---

Default to using Bun instead of Node.js.

- Use `bun <file>` instead of `node <file>` or `ts-node <file>`
- Use `bun test` instead of `jest` or `vitest`
- Use `bun build <file.html|file.ts|file.css>` instead of `webpack` or `esbuild`
- Use `bun install` instead of `npm install` or `yarn install` or `pnpm install`
- Use `bun run <script>` instead of `npm run <script>` or `yarn run <script>` or `pnpm run <script>`
- Use `bunx <package> <command>` instead of `npx <package> <command>`
- Bun automatically loads .env, so don't use dotenv.

## APIs

- `Bun.serve()` supports WebSockets, HTTPS, and routes. Don't use `express`.
- `bun:sqlite` for SQLite. Don't use `better-sqlite3`.
- `Bun.redis` for Redis. Don't use `ioredis`.
- `Bun.sql` for Postgres. Don't use `pg` or `postgres.js`.
- `WebSocket` is built-in. Don't use `ws`.
- Prefer `Bun.file` over `node:fs`'s readFile/writeFile
- Bun.$`ls` instead of execa.

## Testing

Use `bun test` to run tests.

```ts#index.test.ts
import { test, expect } from "bun:test";

test("hello world", () => {
  expect(1).toBe(1);
});
```

## Frontend

Use HTML imports with `Bun.serve()`. Don't use `vite`. HTML imports fully support React, CSS, Tailwind.

Server:

```ts#index.ts
import index from "./index.html"

Bun.serve({
  routes: {
    "/": index,
    "/api/users/:id": {
      GET: (req) => {
        return new Response(JSON.stringify({ id: req.params.id }));
      },
    },
  },
  // optional websocket support
  websocket: {
    open: (ws) => {
      ws.send("Hello, world!");
    },
    message: (ws, message) => {
      ws.send(message);
    },
    close: (ws) => {
      // handle close
    }
  },
  development: {
    hmr: true,
    console: true,
  }
})
```

HTML files can import .tsx, .jsx or .js files directly and Bun's bundler will transpile & bundle automatically. `<link>` tags can point to stylesheets and Bun's CSS bundler will bundle.

```html#index.html
<html>
  <body>
    <h1>Hello, world!</h1>
    <script type="module" src="./frontend.tsx"></script>
  </body>
</html>
```

With the following `frontend.tsx`:

```tsx#frontend.tsx
import React from "react";
import { createRoot } from "react-dom/client";

// import .css files directly and it works
import './index.css';

const root = createRoot(document.body);

export default function Frontend() {
  return <h1>Hello, world!</h1>;
}

root.render(<Frontend />);
```

Then, run index.ts

```sh
bun --hot ./index.ts
```

For more information, read the Bun API docs in `node_modules/bun-types/docs/**.mdx`.

## Styling (this project)

- App styles are plain CSS classes in `src/index.css`, imported by `App.tsx`. Tailwind (`styles/globals.css`) and the shadcn components in `src/components/ui/` (button, card, select…) are template leftovers: only `APITester.tsx` uses them, and `globals.css` is never imported.
- `src/index.css` is ordered by page structure, each section under a `/* ===== Section ===== */` banner: theme tokens (`:root`) → base → menu (the `/` screen) → site header → layout/map → sidebars → shared panel pieces → left panel (player summary, property list, friends/opponents, recent news) → right panel → modal → portfolio overview → scoreboard (full-screen modal body) → sitdown invite + transfer ownership windows → chat box (direct + sitdown group chat + auction window). Add new rules to the matching section; don't append to the end.
- Colours are `:root` custom properties (dark theme); use them instead of raw hex.
- Moving rules between sections can change the cascade (e.g. `.panel-btn` vs `.panel-btn-buy` have equal specificity). After any reorder, diff computed styles before/after rather than eyeballing.
- Stretched hit areas (`::after { position: absolute; inset: 0 }` on a button, e.g. `.other-player-toggle`): any later sibling that gets a `transform` (like a rotated chevron) paints *above* the overlay and swallows clicks. Give decorative icons over the hit area `pointer-events: none`, and test toggles in both directions (open *and* close) with real clicks.

## Routing, settings, new-game setup (this project)

- Two screens, no router library: `frontend.tsx` switches on the path (`usePathname` in `src/lib/navigation.tsx`): `/game` (or `/game/`) = the game (`GameProvider` + `App`, lazy-loaded so the menu doesn't load ArcGIS); anything else = the menu (`src/components/menu/`). Navigate in-app with `navigate(path)` / `<Link to>` (pushState + popstate). `src/index.ts` serves index.html for `/*`, so reloads and direct visits to /game work (also with `bun run start` on Railway).
- `GameProvider` mounts fresh on every visit to /game: a new local game from the stored setup.
- User settings (display name 1–24 chars, not a bot character's name; profile icon id from `src/data/profileIcons.ts`) and the new-game setup (`{ botIds, startingBalance, durationMinutes: number | null, dev }`, the backend's POST /games shape) live in localStorage via `src/game/setup.ts` (pure helpers + `load*/save*`, tested). Stored values are cleaned on read (unknown → defaults).
- The game clock `{ startedAt, endsAt }` is stored separately (`digiornos.gameClock`): Start game writes a fresh one, /game reads it (so a reload keeps counting down). Dev games (`dev: true`) have `endsAt: null` and ignore any stored end time. Tests can shorten a game by rewriting that key.
- `me` carries the profile icon as `Player.icon`; show any player's avatar with `<AvatarContent player>` (`src/components/playerAvatar.tsx`: icon → bot picture → initials).
- Game over: `GameState.over` (`rules.endGame`, time or Flip); every action runs through `rules.play`, which refuses with "The game is over." Rankings come from `rules.standings` (used by the Scoreboard and the final standings).

## State (this project)

- The whole game (players, property entries, news) lives in one place: `GameProvider` (`src/context/gameContext.tsx`, wrapped around `<App />` in `frontend.tsx`). Read it with `useGame()` (`me`, `others`, `getPlayer`, `news`, `actions`…) or just the properties with `useProperties()`: `properties`, `getProperty(id)`, `propertiesOf(playerId)`; `updateProperty(id, changes)` is the hook for live backend updates.
- Game rules are pure functions in `src/game/rules.ts` (tested with `bun test`); `actions.*` runs them and returns `{ ok, message } | { ok: false, error }`, which callers show. Never change balances/ownership outside the rules.
- Windows App manages (chats, auctions, transfer, sitdowns) are opened from anywhere with `useUiActions()` (`src/context/uiActions.tsx`).
- Never keep a copy of a `Property` in other state or props that outlive a render: store its `id` and look it up (e.g. auction/transfer windows in `App.tsx`). A copy goes stale when the entry changes.
- Ownership is on the property (`owned_by` = owner's `Player.id`), not on `Player`; a player's properties are `propertiesOf(player.id)`. Key anything new by `Player.id`, not by name.

## Chat (this project)

- Chat commands and `:sticker` live in `src/game/commands.ts` (pure parse + suggest, tested) and `src/components/ui/chatComposer.tsx` (shared by ChatBox and GroupChatBox). Add a command in `COMMANDS` + `parseCommand` + `suggest`, then run it in the composer's `run`.
- Addresses and names contain spaces and commas: never split arguments on them; match the longest known name at each position (`matchLongest`).

## Dev server gotcha

- `bun --hot` can cache a failed `@/…` import for a file created after it started (new modules and new images, e.g. `src/assets/players/*.jpg`) ("Could not resolve: @/game/commands") even though `tsc` and `bun test` resolve it. Saving the importer with a relative path once, then switching back to `@/…`, clears it; no restart needed.
