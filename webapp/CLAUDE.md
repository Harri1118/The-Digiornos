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

- No router library: `frontend.tsx` switches on the path (`usePathname` in `src/lib/navigation.tsx`): `/admin` = the admin page (`src/admin/`); `/game` = a dev game (`GameProvider` + `App`); `/game/<uuid>` = an online game (`OnlineGameProvider` + the same `App`); anything else = the menu (`src/components/menu/`), where `/lobby/<uuid>` shows that online game's lobby. `App` is lazy-loaded so the menu doesn't mount ArcGIS. Navigate in-app with `navigate(path)` / `<Link to>` (pushState + popstate). `src/index.ts` serves index.html for `/*`, so reloads and direct visits to /game work (also with `bun run start` on Railway).
- `GameProvider` mounts fresh on every visit to /game: a new local game from the stored setup.
- User settings (display name 1–24 chars, not a bot character's name; profile icon id from `src/data/profileIcons.ts`) and the new-game setup (`{ botIds, startingBalance, durationMinutes: number | null, dev }`, the backend's POST /games shape) live in localStorage via `src/game/setup.ts` (pure helpers + `load*/save*`, tested). Stored values are cleaned on read (unknown → defaults).
- Local games are always dev games (no time limit); timed games are online only. Online, `clock` comes from the server's `started_at` / `ends_at`.
- Dev game lifecycle: a dev game opens **not started** (the menu's Start game writes a not-started clock: `resetClock()`). The header shows the status pill and the timer as "Offline" (grey, not counting) and a **Play** button; every action refuses with "The game hasn't started yet." (`rules.play`, `GameState.started === false`; Flip too), while looking around (map, lists, selecting, Scoreboard, Properties JSON) works. Play (`actions.start` → `rules.startGame` + `startClockNow()`) starts it: "In progress", Elapsed from 0:00. The clock (`digiornos.gameClock`, `startedAt: number | null`) is stored, so a reload keeps a started game counting on and a not-started one Offline.
- Header: in dev games the DEV badge sits next to the title as a dropdown (`components/devMenu.tsx`) holding **Menu** and **Properties JSON** (outside click / Esc / a pick closes it; arrow keys move). Online: no DEV badge, no Menu, Properties JSON is its own button on the right.
- House picture (right panel, `rightSidePanel.tsx`): burnt → `house-burnt.svg`, Enhanced → `house-enhanced.svg`, else `house.svg`. The variants are generated from `house.svg`'s own 64×64 pixels (same viewBox, size, crispEdges, one path per colour), so the outline lines up when they swap; the generators are not kept in the repo.
- `me` carries the profile icon as `Player.icon`; show any player's avatar with `<AvatarContent player>` (`src/components/playerAvatar.tsx`: icon → character picture → initials).
- **Pictures: one resolver**, `src/data/pictures.ts`: `profilePicture(profileId, avatar)` = a picture uploaded on /admin (the server's `avatar` is then a path, `/profiles/<id>/avatar?v=…`, served by the backend) → else the bundled `src/assets/players/<id>.jpg` (`PROFILE_PICTURES`) → else null (initials). An upload beats the bundled picture (so re-picturing a bundled character works). `playerPicture(player, avatar)` adds the dev-id fallback (`PLAYER_AVATARS`). Don't look pictures up anywhere else.
- **The roster** (menu face strip, Dev bot picker, dev games): `src/data/roster.ts`. `useRoster()` / `getRoster()` = `mergeRoster(GET /profiles)` when the backend is reachable (characters added on /admin show up, retired ones don't, renames and uploaded pictures apply), else the bundled `BOT_CHARACTERS`. Bundled characters keep their dev ids (`player-1…`, roster order); server-only ones get `bot-<profile id>`. Each roster bot carries `character` (profile id) and `avatar`. The last server roster is cached in localStorage (`digiornos.roster`) so a reload of /game rebuilds the same game before the fetch returns. `setup.ts` reads `getRoster()` for `cleanSetup` / `newGameState` / `nameError`; `BOTS` / `BOTS_BY_NAME` stay the bundled list (tests, defaults).
- Game over: `over` in the context (dev: `rules.endGame` on Flip; online: from the snapshot, `toGameOver`: you flipped / went broke, or the server ended it by time / last standing). Dev actions run through `rules.play` ("The game is over."); the server refuses with 409. The Scoreboard shows `finalStandings` (the server's places, online, once ended) or ranks with `rules.standings`.
- Bot characters: `BOT_CHARACTERS` in `player.ts` (`{ name, profileId }`, roster order = dev ids `player-1…`) + `src/data/playerAvatars.ts` (`PLAYER_AVATARS` by player id for dev games, `PROFILE_PICTURES` by profile id for online games). The profile id is given explicitly, matching the server's profile exactly: it isn't always derivable from the name (e.g. "Dr. Jennifer Melfi" → `jennifer-melfi`, `Salvatore "Big Pussy" Bonpensiero` → `big-pussy-bonpensiero`). `playerAvatars.test.ts` fails if a bot misses a picture or an id is duplicated.
- Dev games use 10 real parcels: `src/data/devProperties.ts`, **generated** by `scripts/genDevProperties.ts` (don't hand-edit; the regenerate command is at the top of both). `details` is exactly what the parcel API's /properties returns (the parcel DB read-only through the API's own `toJSON`; the PLUTO fields from the MapPLUTO .dbf in `parcelAPI/data/locations.zip`, extracted to a temp dir and deleted; `PropertyType` via the API's `derivePropertyType`). Game state as online: `worth` = curmkttot / 100, one Enhanced (vested + APY), one burnt (burns 1, worth × `BURNT_WORTH`), `listed_at` null for starting properties, an ISO time on the market. The generator repeats `BURNT_WORTH` / `INVEST_STEP` (it can't import rules.ts: rules → property → devProperties); `setup.test.ts` fails if they drift. `devProperties()` is a function (fresh objects per game; reads `HEALTH` after property.ts has loaded, avoiding the import cycle). Every fixture has `Borough`, `BoroCode` and a `PropertyType` from `LandUse` (the generator refuses a parcel without them; tested). The dev game's sample news (`data/sampleNews.ts`) takes its addresses and prices from the fixtures by BBL, so they can't drift; `setup.test.ts` checks every address in the dev data is one of the 10. No non-NYC addresses anywhere in `src/` (tests included: `commands.test.ts` uses NYC addresses with commas / units / ZIP+4 for the parsing cases).
- Dealing (`loadProperties`, `MY_START` / `BOTS_START` by BBL in property.ts): you get 3 (incl. the Enhanced and the burnt one), the first 2 bots alphabetically (`byName`) get 1 each, the rest is on the market (5). Other bots start with none; with a single bot, the second bot's property stays on the market with `listed_at` = now. "Close by" (dev): the first 10 properties with a parcel (`isNearby`), i.e. all 10 for now; online: none. The map draws a marker per dev property at `details.Latitude/Longitude` (online: none yet).
- Map bounds: the view stays inside the NY–NJ–CT tri-state extent (`TRI_STATE` in `App.tsx`, lon −75.4…−71.8, lat 39.9…41.7); starts on NYC at zoom 10, then fits the markers; maxZoom 18. ArcGIS `constraints.geometry` only keeps the view's **centre** inside, and a fixed `minZoom` shows more on a bigger window, so `keepInTriState` recomputes `minScale` and an inset centre box from the view's size, scale and rotation (watched), plus a re-settle when stationary (a `goTo` that jumps the zoom is checked against the old box). MapView 5.x has no `qualityProfile` (SceneView only) and no pixel-ratio setting (it reads `window.devicePixelRatio`).

## Online games (this project)

- Config: `src/online/config.ts`. `BUN_PUBLIC_BACKEND_URL` (default http://localhost:8080): **the only server the browser talks to** (parcel details come through the backend; the parcel API stays private, with no public domain on Railway). Inlined at build time: bunfig.toml `[serve.static] env = "BUN_PUBLIC_*"` covers the dev server and `bun run start` (what Railway runs); `build.ts` passes the same filter. Set it as a Railway variable on the webapp service (it's read when the server bundles, so redeploy after changing it). Only literal `process.env.X` is inlined; an unset var stays `process.env.X` and throws in the browser, so it's read inside a try (`env(() => process.env.X, default)`). **Never guard it with `typeof process`**: the guard isn't inlined, is false in the browser, and silently made every build use the defaults (fixed 2026-11-11). To check, grep the served bundle for your URL in its context.
- `src/online/api.ts`: every backend call (shapes as the server sends them, snake_case); calls resolve to `{ ok, data } | { ok: false, status, error }` (the server's `{ error }` text), never throw. `session.ts`: token + account in localStorage (`useSession`, log in / register (then log in) / log out; a 401 drops it). `mapping.ts` (tested): server → game types (`toPlayer`, `toProperty`, `toClock`, `toGameOver`, `toStandings`).
- `OnlineGameProvider` fills the same `GameContextValue` as `GameProvider` (`mode: "online"`): fetches the snapshot once, then stays current over the game's WebSocket (`useGameEvents`, contract: `tasks/contracts/realtime.md`), merges action results at once.
- Parcels (`Property.details`: the whole parcel, typed `PropertyDetails` = the parcel API's `PropertyJSON`, incl. Latitude/Longitude and the outline): on load / reload / reconnect, the snapshot's BBLs not cached yet are fetched once from the backend (`api.parcels` → `POST /games/:id/parcels`, ≤ 1000 per call; `missingParcels`). Properties dealt later (a join's starting property, market listings) arrive **in their event** (`player` / `property` `payload.parcels`): `addEventParcels` caches them before the snapshot refetch, so no request. A parcel sent without its outline (`points` absent: it was large) counts as missing and is fetched whole. Until a parcel arrives: `details: null`, address `BBL <n>`. Fields the parcel API adds pass through untouched (backend and webapp). Since 03ee20b every parcel has `LandUse` (string | null: ~1.7k parcels have none), `BldgClass`, `NumFloors`, `UnitsRes`, `YearBuilt` (all nullable), `PropertyType` (one of 11 labels) and `PropertyTypeSource`; `Latitude`/`Longitude` are always numbers. The right panel's details show "Property type". Dev games: real parcels from `data/devProperties.ts` (see Routing above); `game_id: "dev"` (`DEV_GAME_ID`).
- Live events: `src/online/live.ts` (framework-free, tested with a fake socket + fake timers) connects to `/games/:id/live?token=&after=` with `after` = the snapshot's `last_event_id`, drops events already processed (by id), reconnects on anything but 44xx with back-off 0.5 s → 10 s ± 20% from the last processed id (refetching the snapshot, and the DM threads, on the reconnect's `ready`), and stops on 4401 (session dropped) / 4403 / 4404 (game gone: menu note, unless it had ended). The provider's `handlers` map, by event type: `news` (feed), `chat`, `dm_request`, `dm_answer`, `sitdown_ended`, `crew_invite` go into the social store (`online/social.ts`, a pure tested reducer: DM threads, messages per channel deduped by id, history cursors, unread, my sent crew invites); a handler returning `"refetch"` also refetches. `property` and `player` cache the parcels they carry (`addEventParcels`), then refetch. Every other or unknown type (crew, sitdown, auction, bid, penalty, presence, game_over…) triggers a debounced (150 ms) snapshot refetch, which carries crews, my invites, my sitdowns, live auctions and penalties. The snapshot is polled every 2 s only while the socket is down, and never once the game has ended. The lobby uses the same hook.
- Everything is live online (contracts: `tasks/contracts/social.md`, `economy.md`): shared actions (trades, crews, sitdown calls, flip, news Clear) go through `GameContext`; online-only ones through `useOnline()` (`online/onlineContext.ts`, null in dev games): DMs (request with a ≤140-char pitch → accept/decline → chat; re-ask 10 s after a decline), sitdown answer/leave/salute/messages, crew invite answers, auctions (start / bid / pass / get; public only, no invites), news pages, server-built `/status` cards. Windows: `components/online/` (`dmWindow`, `sitdownWindow`, `auctionWindow`), the left panel's `Requests` (everything waiting for my answer) and `PenaltySummary` (next tax + upkeep; in-debt warning with the time left, from the server's `my_out_at`: the debt limit is a third of the game, never computed client-side). Show the server's message / error text as is (429 pace, 409 game over, the bid cap…). Out players show "Out (flipped / debt)"; presence `online: false` shows as Disconnected.
- Agents: snapshot `players[].kind` / `standings[].kind` → `Player.isAgent`; `<AiBadge />` next to their name (opponents, lobby, scoreboard / final standings). A 404 (game gone) → menu with a note (`lib/menuNote.ts`). No Menu button online.
- Chat commands match characters' nicknames too (`game/nicknames.ts`, tested: `/dm tony` finds Anthony Soprano); suggestions always show and insert the display name.
- Temporary: the header's "Properties JSON" tab (`components/ui/propertiesJson.tsx`, `debugProperties` in the context: the `Property` objects, whole parcel included, in both modes; tested with `renderToStaticMarkup`). Remove once the map shows the parcels.

## Admin (this project)

- `/admin` (`src/admin/`: `adminPage.tsx`, `profileWindow.tsx`, `api.ts`). Only for accounts in the backend's `ADMIN_USERNAMES`: `GET /me` returns `is_admin` (`session.logIn` and `checkSession` fetch /me, so the stored account has it). The menu shows an "Admin" link only when `is_admin`; anyone else visiting /admin gets "Log in…" / "Admins only." notes. The server re-checks every call (403 "Admins only.").
- `src/admin/api.ts`: its own calls, same `{ ok, data } | { ok: false, status, error }` style as `src/online/api.ts` (+ a raw-file body for picture uploads).
- Sections: **AI agents** (the `/settings/mcp` switch, off by default, shows the server's error text) and **Characters** (every profile, retired ones marked, alphabetical with `compareNames`). Create / edit is a floating, draggable window (several can be open; bring-to-front), portalled to `<body>` because `.menu-panel`'s open animation (a transform) would otherwise be the windows' containing block. Saving = fields (POST/PUT) → relationships (PUT, replaces the list) → picture (POST, if one was picked). Retire asks for a confirm; Restore = `PUT { retired: false }`. After a save the roster reloads (`loadRoster(true)`).
- CSS: the "Admin page" section in `index.css`. The windows reuse `.invite*`, which comes later in the file: override with `.invite.admin-window` (equal specificity loses to the later rule).

## State (this project)

- The whole game (players, property entries, news) lives in one place: `GameProvider` (`src/context/gameContext.tsx`, wrapped around `<App />` in `frontend.tsx`). Read it with `useGame()` (`me`, `others`, `getPlayer`, `news`, `actions`…) or just the properties with `useProperties()`: `properties`, `getProperty(id)`, `propertiesOf(playerId)`; `updateProperty(id, changes)` is the hook for live backend updates.
- Game rules are pure functions in `src/game/rules.ts` (tested with `bun test`); `actions.*` runs them and returns `{ ok, message } | { ok: false, error }`, which callers show. Never change balances/ownership outside the rules.
- Windows App manages (chats, auctions, transfer, sitdowns) are opened from anywhere with `useUiActions()` (`src/context/uiActions.tsx`).
- Never keep a copy of a `Property` in other state or props that outlive a render: store its `id` and look it up (e.g. auction/transfer windows in `App.tsx`). A copy goes stale when the entry changes.
- Ownership is on the property (`owned_by` = owner's `Player.id`), not on `Player`; a player's properties are `propertiesOf(player.id)`. Key anything new by `Player.id`, not by name.
- Any list of players or characters is alphabetical by the name shown (the user's rule): sort at display time with `byName` / `compareNames` (`src/lib/names.ts`: case- and punctuation-insensitive, so "A.J. Soprano" reads as "AJ", "Dr. Jennifer Melfi" sorts under D). Never reorder the roster itself (dev ids `player-1…`); `BOTS_BY_NAME` is the roster as listed. Exception: rankings (Scoreboard, final standings) stay ordered by place; also chronological logs (news, auction bids) stay in time order.

## Chat (this project)

- Chat commands and `:sticker` live in `src/game/commands.ts` (pure parse + suggest, tested) and `src/components/ui/chatComposer.tsx` (shared by ChatBox and GroupChatBox). Add a command in `COMMANDS` + `parseCommand` + `suggest`, then run it in the composer's `run`.
- Addresses and names contain spaces and commas: never split arguments on them; match the longest known name at each position (`matchLongest`).

## Dev server gotcha

- `bun --hot` can cache a failed `@/…` import for a file created after it started (new modules and new images, e.g. `src/assets/players/*.jpg`) ("Could not resolve: @/game/commands") even though `tsc` and `bun test` resolve it. Saving the importer with a relative path once, then switching back to `@/…`, clears it; no restart needed.
