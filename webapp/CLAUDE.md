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

- No router library: `frontend.tsx` switches on the path (`usePathname` in `src/lib/navigation.tsx`): `/admin` = the admin page (`src/admin/`); `/agents` = how to connect your own AI agent (`src/agents/`); `/game` = a dev game (`GameProvider` + `App`); `/game/<uuid>` = an online game (`OnlineGameProvider` + the same `App`); anything else = the menu (`src/components/menu/`), where `/lobby/<uuid>` shows that online game's lobby. `App` is lazy-loaded so the menu doesn't mount ArcGIS. Navigate in-app with `navigate(path)` / `<Link to>` (pushState + popstate). `src/index.ts` serves index.html for `/*`, so reloads and direct visits to /game work (also with `bun run start` on Railway).
- `GameProvider` mounts fresh on every visit to /game: a new local game from the stored setup.
- User settings (display name 1–24 chars, not a bot character's name; profile icon id from `src/data/profileIcons.ts`) and the new-game setup (`{ botIds, startingBalance, durationMinutes: number | null, dev }`, the backend's POST /games shape) live in localStorage via `src/game/setup.ts` (pure helpers + `load*/save*`, tested). Stored values are cleaned on read (unknown → defaults).
- Local games are always dev games (no time limit); timed games are online only. Online, `clock` comes from the server's `started_at` / `ends_at`.
- **Online dev games** (for UI testing with agents): New game → Normal → Game length **No limit (dev)** calls `api.createGame` with `{ dev: true }` (no `duration_minutes`; the server stores NULL, `ends_at` stays null). Same lobby → start (2+ players) → `/game/<id>` flow. In the game, `clock.endsAt === null` online: no "Ends in" countdown, and the header shows a plain **DEV · no time limit** label (`.dev-badge`, no dropdown: Menu / Properties JSON stay as online has them). Agents joining over MCP get the server's dev note (follow the operator, out of character; `tasks/backend-plan.md`). The local Dev mode is unchanged.
- Dev game lifecycle: a dev game opens **not started** (the menu's Start game writes a not-started clock: `resetClock()`). The header shows the status pill and the timer as "Offline" (grey, not counting) and a **Play** button; every action refuses with "The game hasn't started yet." (`rules.play`, `GameState.started === false`; Flip too), while looking around (map, lists, selecting, Scoreboard, Properties JSON) works. Play (`actions.start` → `rules.startGame` + `startClockNow()`) starts it: "In progress", Elapsed from 0:00. The clock (`digiornos.gameClock`, `startedAt: number | null`) is stored, so a reload keeps a started game counting on and a not-started one Offline.
- Header: in dev games the DEV badge sits next to the title as a dropdown (`components/devMenu.tsx`) holding **Menu**, **Market loop: on/off**, **Refresh market now** (greyed out, `aria-disabled`, until the game is in progress) and **Properties JSON** (outside click / Esc / a pick closes it; arrow keys move). Online: no DEV dropdown (an online dev game shows the plain `.dev-badge` label instead), no Menu, Properties JSON is its own button on the right. Note: `ElapsedTime` and `TimeLeft` both use `.site-timer`; tell the countdown apart by its "Ends in" label / `title="Time left in the game"`.
- **Property pictures: one resolver**, `src/data/propertyArt.ts`: `propertyPicture(property)` → `{ src, alt }` by the parcel's `PropertyType` (the 11 labels) × state: burnt (`DISREPAIR`) **or foreclosed** (a foreclosure only follows a burn) → burnt, Enhanced → enhanced, else intact; alt like "Burnt parking lot" / "Renovated park". Unknown type or no parcel yet (`details: null`) → the house set. Used by the right panel; don't pick pictures anywhere else. Tested (`propertyArt.test.ts`: every label × state is an existing file, fallback, burnt wins).
- **The art**: 64×64 pixel art, viewBox, shown at 256 px, crispEdges, one `<path>` per colour, a `<title>`, ~10–20 KB each. Homes = the hand-made `src/assets/house*.svg` (left where they are). The other 10 types × 3 states = `src/assets/property-art/<slug>-<state>.svg`, drawn by `scripts/genPropertyArt.ts` (`bun scripts/genPropertyArt.ts` from webapp/, deterministic): each scene draws once in palette *keys*, and every state resolves the same key grid with its own colours (lit windows / charred), so outlines line up across states; enhanced adds the scene's upgrades + sparkles, burnt adds soot, flames, a caved-in roofline, embers, smoke. Edit the script and regenerate; never hand-edit those SVGs. Check a change on a contact sheet (all 33 at panel size) before committing.
- `me` carries the profile icon as `Player.icon`; show any player's avatar with `<AvatarContent player>` (`src/components/playerAvatar.tsx`: icon → character picture → initials).
- **Pictures: one resolver**, `src/data/pictures.ts`: `profilePicture(profileId, avatar)` = a picture uploaded on /admin (the server's `avatar` is then a path, `/profiles/<id>/avatar?v=…`, served by the backend) → else the bundled `src/assets/players/<id>.jpg` (`PROFILE_PICTURES`) → else null (initials). An upload beats the bundled picture (so re-picturing a bundled character works). `playerPicture(player, avatar)` adds the dev-id fallback (`PLAYER_AVATARS`). Don't look pictures up anywhere else.
- **The roster** (menu face strip, Dev bot picker, dev games): `src/data/roster.ts`. `useRoster()` / `getRoster()` = `mergeRoster(GET /profiles)` when the backend is reachable (characters added on /admin show up, retired ones don't, renames and uploaded pictures apply), else the bundled `BOT_CHARACTERS`. Bundled characters keep their dev ids (`player-1…`, roster order); server-only ones get `bot-<profile id>`. Each roster bot carries `character` (profile id) and `avatar`. The last server roster is cached in localStorage (`digiornos.roster`) so a reload of /game rebuilds the same game before the fetch returns. `setup.ts` reads `getRoster()` for `cleanSetup` / `newGameState` / `nameError`; `BOTS` / `BOTS_BY_NAME` stay the bundled list (tests, defaults).
- Game over: `over` in the context (dev: `rules.endGame` on Flip; online: from the snapshot, `toGameOver`: you flipped / went broke, or the server ended it by time / last standing). Dev actions run through `rules.play` ("The game is over."); the server refuses with 409. The Scoreboard shows `finalStandings` (the server's places, online, once ended) or ranks with `rules.standings`.
- Bot characters: `BOT_CHARACTERS` in `player.ts` (`{ name, profileId }`, roster order = dev ids `player-1…`) + `src/data/playerAvatars.ts` (`PLAYER_AVATARS` by player id for dev games, `PROFILE_PICTURES` by profile id for online games). The profile id is given explicitly, matching the server's profile exactly: it isn't always derivable from the name (e.g. "Dr. Jennifer Melfi" → `jennifer-melfi`, `Salvatore "Big Pussy" Bonpensiero` → `big-pussy-bonpensiero`). `playerAvatars.test.ts` fails if a bot misses a picture or an id is duplicated.
- Dev games get their properties from the backend (no fixtures, the user's decision): when /game opens with none stored, `GameProvider` fetches `GET /dev/properties?amount=10` (no login; random real parcels, each `vacant` / `owned` / `destroyed`, the snapshot's property fields + `state` + the whole `parcel`) and deals them (`game/devDeal.ts`, tested): **every player starts with exactly one property**, like the real game. The owned and destroyed parcels are the starting properties, owned (intact) ones first: one to me (so I get an intact one when there is one), then one to each bot alphabetically (`byName`); with fewer of them than players, the last bots start with none (fine in dev). Leftovers go on the market, unowned, `listed_at` now, keeping their health (a burnt leftover shows red); vacant ones stay on the market (`listed_at` from the server). The dealt set is stored with the game (`digiornos.devProperties`, `saveDevProperties`) so a reload keeps it; `resetClock()` (the menu's Start game) clears it; `cleanDevProperties` drops a stored set that doesn't fit (unreadable, an owner who isn't playing, anyone owning more than one: a deal from the old every-third rule) and a new one is fetched. Backend unreachable: the map shows "Start the backend to load properties." with Try again (`loadingProperties` in the context; dev only). - **Dev market loop** (dev games only; `game/devMarket.ts`, pure + tested; constants in `DEV_MARKET`): every `TICK_MS` (10 s) while the game is **in progress** (after Play, not Offline, not over) and the properties are in, `planTick` rolls 1–2 removals and 1–3 new listings; the provider fetches them (`GET /dev/properties?amount=n&state=vacant`) and `marketTick` (on the state when the fetch returns) takes the oldest unsold listings off (no `listed_at` = oldest; never anyone's property, a foreclosed one or one on auction), adds the new ones as unowned listings since now (never a BBL already in the game), news "N new properties hit the market." (the real loop's text). **Cap** `CAP` (30): none added while the market already holds 30, else filled to at most 30 after the removals. Net +0.5 a tick on average, so ~9 minutes from a handful to the cap. The same change is applied to the stored deal (`applyMarketChange` → `saveDevProperties`), so a reload keeps the market. Backend down: the tick is skipped (one `console.warn` per outage, nothing on screen). One `setInterval` in an effect keyed on "should run": StrictMode's remount clears the first; a late fetch result is dropped once its tick was cancelled (toggle off, Offline, over) or the provider unmounted (`alive` ref: nothing is written to storage after leaving /game). The toggle (default on) isn't stored: a reload turns it back on. Online games keep the backend's real loop.
- "Close by" (dev): the first 10 dealt properties with a parcel (`isNearby`); online: none. The sample news (`data/sampleNews.ts`) is sitdowns only: it names no address.
- Map bounds: the view stays inside the NY–NJ–CT tri-state extent (`TRI_STATE` in `App.tsx`, lon −75.4…−71.8, lat 39.9…41.7); starts on NYC, then goes to the home view once the first properties are on the map (see Map below); maxZoom 18. ArcGIS `constraints.geometry` only keeps the view's **centre** inside, and a fixed `minZoom` shows more on a bigger window, so `limitZoomOut` sets `minScale` from the view's size and rotation, and `limitCentre` an inset centre box for the current zoom. **Never update constraints on any frame of an animation**, zoom or rotation (watching `scale` did that, and ArcGIS re-clamped the centre each frame: visible jitter, fixed 2026-11-11): both run when the size changes (`[ready, width, height]`) and when the view is stationary (rotation is read then), followed by one `goTo` back inside if a zoom-out or rotation at an edge went past the box. **Only assign a constraint that changed** (`limitCentre`: `Extent.equals`; `limitZoomOut`: beyond 1e-6 relative): assigning an equal box makes ArcGIS re-apply it, which ends `stationary`, which re-ran the stationary watch: an endless loop while idle (~7 assignments/s, 69 instead of ~270 frames in 3 s headless; fixed 2026-11-11). Measure with the view's `constraints.geometry` identity per frame, not by eye: headless (SwiftShader) never showed the jitter as centre reversals. MapView 5.x has no `qualityProfile` (SceneView only) and no pixel-ratio setting (it reads `window.devicePixelRatio`).

## Map (this project)

- `src/map/`: the game's properties as a client-side layer (not a server FeatureServer; that's for later). `propertyLayer.ts` (`PropertyLayer`, framework-free): two GraphicsLayers, `shapes` (filled outline, thin edge) under `dots`. `App.tsx` calls `sync(properties, meId, selectedId)` on every change; it diffs by BBL: new → added, gone → removed, a changed colour or selection → the symbols swap on the same graphics, an outline that arrives later (a large parcel online) → its shape is added. Symbols are shared per (colour, selected).
- **Colours** (`colors.ts`, `propertyColor(property, meId)`, tested; RGB in `MAP_COLORS`, the one place, matching `:root` tokens): green = mine, blue = someone else's, gray = unowned **or foreclosed**, red = burnt (`HEALTH.DISREPAIR`), whoever owns it. Foreclosed is checked first: a foreclosure only happens on a burn, so a foreclosed property is always burnt too. Selected: an amber outline (`SELECTED_COLOR`, `--auction-text`) on the shape or dot.
- **Shape or dot**, per property: the shape when its longer side is ≥ `MIN_SHAPE_PX` (8 px) on screen (`setResolution`, watched from `view.resolution`), else a 9 px dot at its parcel's Latitude/Longitude. A property whose outline hasn't arrived is a dot at every zoom; one without a parcel yet (online) isn't drawn.
- **Projection** (`projection.ts`): outlines are NY State Plane Long Island (EPSG:2263, US feet); ArcGIS's `projectOperator` (5.2 names: `projectLoad` / `projectIsLoaded` / `projectExecute`; the old `load` / `execute` are deprecated) projects them to Web Mercator, loaded once (~150 ms), cached per BBL (outlines never change). Until it's loaded, properties are dots. `parts` + `points` → rings as is (shapefile order = ArcGIS: clockwise outer, counter-clockwise holes). It runs under `bun test`. `projection.test.ts` checks, on 16 real parcels (`testParcels.json`: every borough, multi-polygons, holes), that each Latitude/Longitude is inside its projected outline and that the State Plane point lands within 3 m of it. **Data caveat:** for ~38% of multi-part lots (240 of 628), PLUTO's own point is outside every piece, in the source data before any projection, so the fixture only has parcels whose point is inside. Don't "fix" the projection for those.
- **Click**: a hit-test on both layers → `setSelectedId` (as a row click, but the view doesn't move); a click that hits no property (blank map) deselects (`null`: the right panel says "None selected."), and so does Esc while the map has focus (`key-down`). ArcGIS's `click` never fires for a drag, so panning keeps the selection. No hover.
- **Sidebar click zooms** (`selectFromList` in `App.tsx`): any list row (My properties, On the market, Close by) selects and `goTo`s the property: `layer.extentOf(bbl)` = its projected outline's extent (cached by BBL), or a tiny extent at its point while it has no outline; `propertyView` centres it at the scale that fits the extent × `PROPERTY_PADDING` (1.5), never closer than `STREET_SCALE` (1:4,514, ~1.2 m/px: `view.zoom` 16 on this basemap): a house shows at street zoom, a big lot whole. Rotation is ignored for the fit. No animation under `prefers-reduced-motion`. Each `goTo` interrupts the last (rapid clicks): the interrupted promise rejects with `AbortError`, which is swallowed. It never touches the constraints (`limitCentre` / `limitZoomOut`): goTo keeps to them.
- **Wishlist** (frontend only; the user's call, 2026-11-13): a star (`components/wishlistStar.tsx`, `aria-pressed`, "Add/Remove <address> to/from wishlist") on every On the market row (its own button beside the row's, so it never selects/zooms) and in the right panel's card header for a listing on the market; nowhere else. The left panel's "Wishlist" section (above On the market) lists the starred listings like the market rows, `byPriceDesc`, same `onSelect`; empty: "Star a property on the market to keep an eye on it." Pure + tested in `game/wishlist.ts` (`isOnMarket` = unowned and not foreclosed, toggle, prune, load/save cleaning); `useWishlist()` (`context/wishlist.ts`) is a tiny `useSyncExternalStore` store over localStorage, so both panels share it with no provider, in both modes. Key `digiornos.wishlist.<gameId>.<playerId>`: `useOnline()?.gameId` (added to `OnlineApi`) or `dev`. Only ids are stored; a listing that leaves the market (refresh, bought, auctioned, foreclosed) is pruned and the stored list rewritten silently, but never while `loadingProperties` (dev ids would all look unknown).
- **Headless runs:** `view.stationary` (5.x: also the render stage's own flag) can stay false for a long time under SwiftShader while tiles update; wait for `!view.animation` in scripts instead.
- **Home / Recenter** (`goHome` in `App.tsx`): `homeExtent(meId)` = my properties (else everyone's), at least 1.5 km a side (`MIN_HOME_SIZE`, a single property's neighbourhood); the home view is the **closest whole zoom level at which all of them fit with `HOME_MARGIN_PX` (40) to spare**, north-up (the user's call, 2026-11-11: the old "fit, then `HOME_ZOOM_IN` one level closer" pushed properties at the edges off screen, often all of them). The tri-state constraints are set once for that target (rotation 0, its resolution) before the `goTo`, so the current view's box can't clamp it. A level's resolution comes from the view (`view.resolution * 2 ** (view.zoom - z)`): this vector basemap numbers its levels one off the 256-px scheme (zoom 13 = 9.55 m/px), so never hard-code 156543 / 2^z. The map goes home once the first properties are drawn; Recenter recomputes it from the current state.
- **Performance** (2026-11-11, headless Chromium with SwiftShader, 1280×800, drag-panning): empty map 25.6 fps (city) / 27.7 (Brooklyn, z16); 200 properties 22.0 (all dots) / 23.4 (200 shapes in view). About −15%, the same for dots as for shapes, so it's per graphic, not per vertex: outlines aren't simplified. Idle 120 fps either way. Online, a buy recolours on another player's screen ~400–480 ms after the request (event 27 ms → debounced snapshot refetch done ~190 ms → next frames). Measure with a CDP screencast (`Page.startScreencast`, frame timestamps): a headless `page.screenshot` under SwiftShader takes ~1.2 s, so polling screenshots measures the screenshot, not the app.

## Online games (this project)

- Config: `src/online/config.ts`. `BUN_PUBLIC_BACKEND_URL` (default http://localhost:8080): **the only server the browser talks to** (parcel details come through the backend; the parcel API stays private, with no public domain on Railway). Inlined at build time: bunfig.toml `[serve.static] env = "BUN_PUBLIC_*"` covers the dev server and `bun run start` (what Railway runs); `build.ts` passes the same filter. Set it as a Railway variable on the webapp service (it's read when the server bundles, so redeploy after changing it). Only literal `process.env.X` is inlined; an unset var stays `process.env.X` and throws in the browser, so it's read inside a try (`env(() => process.env.X, default)`). **Never guard it with `typeof process`**: the guard isn't inlined, is false in the browser, and silently made every build use the defaults (fixed 2026-11-11). To check, grep the served bundle for your URL in its context.
- `src/online/api.ts`: every backend call (shapes as the server sends them, snake_case); calls resolve to `{ ok, data } | { ok: false, status, error }` (the server's `{ error }` text), never throw. `session.ts`: token + account in localStorage (`useSession`, log in / register (then log in) / log out; a 401 drops it). `mapping.ts` (tested): server → game types (`toPlayer`, `toProperty`, `toClock`, `toGameOver`, `toStandings`).
- `OnlineGameProvider` fills the same `GameContextValue` as `GameProvider` (`mode: "online"`): fetches the snapshot once, then stays current over the game's WebSocket (`useGameEvents`, contract: `tasks/contracts/realtime.md`), merges action results at once.
- Parcels (`Property.details`: the whole parcel, typed `PropertyDetails` = the parcel API's `PropertyJSON`, incl. Latitude/Longitude and the outline): on load / reload / reconnect, the snapshot's BBLs not cached yet are fetched once from the backend (`api.parcels` → `POST /games/:id/parcels`, ≤ 1000 per call; `missingParcels`). Properties dealt later (a join's starting property, market listings) arrive **in their event** (`player` / `property` `payload.parcels`): `addEventParcels` caches them before the snapshot refetch, so no request. A parcel sent without its outline (`points` absent: it was large) counts as missing and is fetched whole. Until a parcel arrives: `details: null`, address `BBL <n>`. Fields the parcel API adds pass through untouched (backend and webapp). Since 03ee20b every parcel has `LandUse` (string | null: ~1.7k parcels have none), `BldgClass`, `NumFloors`, `UnitsRes`, `YearBuilt` (all nullable), `PropertyType` (one of 11 labels) and `PropertyTypeSource`; `Latitude`/`Longitude` are always numbers. The right panel's details show "Property type". Dev games: random real parcels from the backend (`GET /dev/properties`, see Routing above); `game_id: "dev"` (`DEV_GAME_ID`).
- Live events: `src/online/live.ts` (framework-free, tested with a fake socket + fake timers) connects to `/games/:id/live?token=&after=` with `after` = the snapshot's `last_event_id`, drops events already processed (by id), reconnects on anything but 44xx with back-off 0.5 s → 10 s ± 20% from the last processed id (refetching the snapshot, and the DM threads, on the reconnect's `ready`), and stops on 4401 (session dropped) / 4403 / 4404 (game gone: menu note, unless it had ended). The provider's `handlers` map, by event type: `news` (feed), `chat`, `dm_request`, `dm_answer`, `sitdown_ended`, `crew_invite` go into the social store (`online/social.ts`, a pure tested reducer: DM threads, messages per channel deduped by id, history cursors, unread, my sent crew invites); a handler returning `"refetch"` also refetches. `property` and `player` cache the parcels they carry (`addEventParcels`), then refetch. Every other or unknown type (crew, sitdown, auction, bid, penalty, presence, game_over…) triggers a debounced (150 ms) snapshot refetch, which carries crews, my invites, my sitdowns, live auctions and penalties. The snapshot is polled every 2 s only while the socket is down, and never once the game has ended. The lobby uses the same hook.
- Everything is live online (contracts: `tasks/contracts/social.md`, `economy.md`): shared actions (trades, crews, sitdown calls, flip, news Clear) go through `GameContext`; online-only ones through `useOnline()` (`online/onlineContext.ts`, null in dev games): DMs (request with a ≤140-char pitch → accept/decline → chat; re-ask 10 s after a decline), sitdown answer/leave/salute/messages, crew invite answers, auctions (start / bid / pass / get; public only, no invites), news pages, server-built `/status` cards. Windows: `components/online/` (`dmWindow`, `sitdownWindow`, `auctionWindow`), the left panel's `Requests` (everything waiting for my answer) and `PenaltySummary` (next tax + upkeep; in-debt warning with the time left, from the server's `my_out_at`: the debt limit is a third of the game, never computed client-side). Show the server's message / error text as is (429 pace, 409 game over, the bid cap…). Out players show "Out (flipped / debt)"; presence `online: false` shows as Disconnected.
- **Play now** (menu's first button, `components/menu/playNowButton.tsx` → `session.playNow()`, tested in `session.test.ts`): no session → `api.guest()` (POST /auth/guest), stored like a login's session; then `api.quickGame` (POST /games/quick: 3 bots, started) → `/game/<id>`. A 401 drops the stored session and makes a new guest, once; other refusals (429 guest limit, 409 one game at a time) show in the menu's note banner. `Account.guest` → the menu's "Playing as", and the final standings' "Create an account to keep your record" (logs the guest out, `/#register` opens Account → Register). Contract: `tasks/contracts/realtime.md` §9.
- **Invite links + public lobby list** (contract: `tasks/contracts/realtime.md` §10): the lobby shows its link (`InviteLink`: Copy invite link, Share via `navigator.share` when present). `/lobby/<id>` for someone not in the game shows the public card (`InviteCard`, from `api.publicGame`, no login): logged in → joins at once (once); logged out → Play as guest (`session.joinAsGuest`) or Log in (`rememberInvite`; the menu's effect on a new session `takeInvite()`s and goes back to the lobby). Started/ended → a note + Back to the menu. Online games lists `api.publicLobbies()` for everyone (+ "Your games" from `listGames` when logged in), every 10 s. Pure parts in `online/invite.ts` (tested).
- Agents: snapshot `players[].kind` / `standings[].kind` → `Player.isAgent`; `<AiBadge />` next to their name (opponents, lobby, scoreboard / final standings). A 404 (game gone) → menu with a note (`lib/menuNote.ts`). No Menu button online.
- Chat commands match characters' nicknames too (`game/nicknames.ts`, tested: `/dm tony` finds Anthony Soprano); suggestions always show and insert the display name.
- Temporary: the header's "Properties JSON" tab (`components/ui/propertiesJson.tsx`, `debugProperties` in the context: the `Property` objects, whole parcel included, in both modes; tested with `renderToStaticMarkup`). Remove once the map shows the parcels.

## Agents page (this project)

- `/agents` (`src/agents/`): "Connect your AI", public, linked from the menu (one `menu-btn` link). Status from the public `GET /settings/mcp` (`api.mcpSetting`: on / off by the admin / unreachable); copy-paste configs built from `BACKEND_URL + "/mcp"` (Claude Code `claude mcp add --transport http`; Claude Desktop: Customize → Connectors → Add custom connector (recommended; needs a public https URL on 443, the page warns otherwise), or `claude_desktop_config.json` + `npx -y mcp-remote <url>` as the local fallback; any client: streamable HTTP + `session_token`); how it works, key rules and limits (summarised from the server's `game_guide()` in `backend/src/mcp/character.rs` and `limits.rs`: change them together); the characters (roster) and the tools.
- The tool list is static (`src/agents/tools.ts`, grouped); `tools.test.ts` parses `backend/src/mcp/tools.rs` (`async fn <name>(` after each `#[tool…]`) and fails when they differ: a new MCP tool needs a line there.
- `AgentsView` is pure (status, url, characters as props) and render-tested with `renderToStaticMarkup`; CSS: the "Agents page" section in `index.css`. The page scrolls inside `.menu` (height 100%), so Playwright `fullPage` screenshots cut off: use a tall viewport instead.

## Admin (this project)

- `/admin` (`src/admin/`: `adminPage.tsx`, `profileWindow.tsx`, `api.ts`). Only for accounts in the backend's `ADMIN_USERNAMES`: `GET /me` returns `is_admin` (`session.logIn` and `checkSession` fetch /me, so the stored account has it). The menu shows an "Admin" link only when `is_admin`; anyone else visiting /admin gets "Log in…" / "Admins only." notes. The server re-checks every call (403 "Admins only.").
- `src/admin/api.ts`: its own calls, same `{ ok, data } | { ok: false, status, error }` style as `src/online/api.ts` (+ a raw-file body for picture uploads).
- Sections: **AI agents** (the `/settings/mcp` switch, off by default, shows the server's error text) and **Characters** (every profile, retired ones marked, alphabetical with `compareNames`). Create / edit is a floating, draggable window (several can be open; bring-to-front), portalled to `<body>` because `.menu-panel`'s open animation (a transform) would otherwise be the windows' containing block. Saving = fields (POST/PUT) → relationships (PUT, replaces the list) → picture (POST, if one was picked). Retire asks for a confirm; Restore = `PUT { retired: false }`. After a save the roster reloads (`loadRoster(true)`).
- CSS: the "Admin page" section in `index.css`. The windows reuse `.invite*`, which comes later in the file: override with `.invite.admin-window` (equal specificity loses to the later rule).

## State (this project)

- The whole game (players, property entries, news) lives in one place: `GameProvider` (`src/context/gameContext.tsx`, wrapped around `<App />` in `frontend.tsx`). Read it with `useGame()` (`me`, `others`, `getPlayer`, `news`, `actions`…) or just the properties with `useProperties()`: `properties`, `getProperty(id)`, `propertiesOf(playerId)`; `updateProperty(id, changes)` is the hook for live backend updates.
- Game rules are pure functions in `src/game/rules.ts` (tested with `bun test`); `actions.*` runs them and returns `{ ok, message } | { ok: false, error }`, which callers show. Never change balances/ownership outside the rules.
- Windows App manages (chats, auctions, transfer, sitdowns) are opened from anywhere with `useUiActions()` (`src/context/uiActions.tsx`).
- **Floating windows: one drag hook**, `src/hooks/useDraggable.ts`, used by every window (dev + online DM, sitdown, auction; transfer; sitdown invite; /admin profile windows). Never roll your own. It keeps the window fully in the viewport **below `.site-header`** (`clampWindowPosition` in `src/lib/windowPosition.ts`, pure + tested; too big to fit → its top-left, the title bar, stays in view) on drag, on open/show, on viewport or header resize, when the window resizes (content, un-minimize: bottom-docked `.chat-dock` windows grow *upward*) and when its container resizes (a sidebar toggle moves the map). The header (z 30) stays above the windows (z 10+) so the DEV dropdown opens over them; the clamp is what keeps a handle from going under it (the 2026-11-13 prod bug: an auction window dragged/restored up under the header couldn't be grabbed back).
- **Player stats modal** (`components/playerStats.tsx`): ONE modal, held by App; open it with `useUiActions().openPlayerStats(playerId)` (a player's ⋯ menu, the avatar in a DM window header (dev ChatBox + online dmWindow), a member's avatar/name in a sitdown's members dropdown (dev + online), me included). `PlayerStats` works out the relation itself (You / Crew / Opponent). Never render another `<PlayerStats>` modal. Agents get the same data from MCP `get_player_stats` (tasks/contracts/social.md §6): change one, check the other.
- **Portfolio overview** (`components/portfolioOverview.tsx`, the left panel's Portfolio tile; my properties only): all real, computed in `game/portfolio.ts` (pure, tested) through the rules so the numbers match the buttons and the server. Donut = worth by the parcel's `PropertyType` (no parcel → "Unknown"), whole percents by largest remainder (add up to 100), one fixed colour per type (`TYPE_COLORS` → `--series-1…11`, `--series-unknown`). Cards: net worth, cash, income per 30 s tick (`incomePerTick`; dev: "—", online only), next tax + upkeep (online: the server's `penalties`, as PenaltySummary), net cash flow per game hour (online: income × `secondsPerGameHour`/30 − that bill; `secondsPerGameHour` is in `useOnline()` from the snapshot's game), sale value (`sellPrice`), insurance value (`burnPayout`, unburnt only), invested (`vested`), burnt, foreclosures, rank (`finalStandings` ?? `standings`). The client has no tax/upkeep rules, so dev games show no bill.
- **Avatar lightbox**: in the stats pane, a player with a picture (`usePlayerPicture(player)` in `playerAvatar.tsx`, the same resolver as `AvatarContent`) has a button avatar ("View <name>'s picture") that shows it large (`.lightbox`, portalled, up to 480 px; bundled pictures are 256 px). Click / Esc / × close it. Its Esc listener is on `window` in the **capture** phase with `stopPropagation`, so it closes only the lightbox, not the Modal under it (whose Esc listener is on `window`, bubble phase); reuse that for anything stacked over a Modal. A profile icon or initials isn't clickable.
- Never keep a copy of a `Property` in other state or props that outlive a render: store its `id` and look it up (e.g. auction/transfer windows in `App.tsx`). A copy goes stale when the entry changes.
- Ownership is on the property (`owned_by` = owner's `Player.id`), not on `Player`; a player's properties are `propertiesOf(player.id)`. Key anything new by `Player.id`, not by name.
- Any list of players or characters is alphabetical by the name shown (the user's rule): sort at display time with `byName` / `compareNames` (`src/lib/names.ts`: case- and punctuation-insensitive, so "A.J. Soprano" reads as "AJ", "Dr. Jennifer Melfi" sorts under D). Never reorder the roster itself (dev ids `player-1…`); `BOTS_BY_NAME` is the roster as listed. Exception: rankings (Scoreboard, final standings) stay ordered by place; also chronological logs (news, auction bids) stay in time order.

## New-player guide (this project)

- **Walkthrough** (`components/walkthrough.tsx`, `guideSteps(online, debtLimitSeconds)`): 6 coach-mark steps (goal, map colours, left panel, right-panel actions, social play, Bot/AI badges). Opens the first time any game screen mounts (`initialGuide()`), until Skip / Close / Let's play / Esc stores `digiornos.guideSeen` = "1" (`closeGuide`); the header's **How to play** (`.site-help-btn`, also step 6's spotlight target) reopens it at step 1 (`reopenGuide`). State helpers are pure in `game/guide.ts`. Each step may spotlight a CSS selector (a missing / collapsed target → centred card, plain backdrop); the card goes beside it. Modal: focus starts on Next, Tab is trapped in the card, ←/→ move, a click on the dimmed page does nothing, focus returns to where it was. React reuses a sibling `<div>` across renders: the spotlight and backdrop carry `key`s, or the spotlight transitions in from the backdrop's box.
- **Info tips** (`components/infoTip.tsx`): an ⓘ button + `role="tooltip"` bubble linked by `aria-describedby` (always in the DOM, `hidden` while closed). Hover / focus show it, a click or tap pins it, Esc (capture phase, stopPropagation) or a tap elsewhere closes it. The bubble is `position: fixed` **beside** the button (side with more room), never above/below: in the right panel's column of ⓘ buttons an open bubble above/below covered the next ⓘ (found in the browser check). On: Actions (trade cooldown), Invest, Sell, Burn, Balance (income, tax, upkeep, debt).
- **Copy = rules**: every number in the guide and the tips comes from `game/rules.ts` (`TRADE_COOLDOWN_SECONDS`, `TAX_RATE_PER_HOUR`, `UPKEEP_*`, `DISREPAIR_UPKEEP_MULTIPLIER`, `DEBT_LIMIT_DIVISOR`, `DEV_DEBT_LIMIT_SECONDS` mirror the backend; the client still charges none of them in dev games) through `game/guide.ts` (`investTip`, `burnTip`, `sellTip`, `tradeCooldownTip`, `moneyTip`); online, the debt limit is the server's `penalties.debt_limit_seconds`. Tested in `components/walkthrough.test.tsx`; change a rule → its tip follows.

## Chat (this project)

- No placeholder or fake messages (the user's rule): a dev DM window (`ui/chatbox.tsx`) opens empty with a muted "Say something to start the conversation." (`ChatLog`'s `empty` prop) and the first message is mine; dev bots never answer (dev DMs and dev sitdowns). Real replies come from agents in online games. A dev sitdown opens with one `notice` line, "Sitdown started with …" (a real event, not a message).

- **Online DM windows** (`online/dmWindow.tsx`): a DM request's pitch lives on the `dm_thread` (`DmThread.pitch`, replaced on a re-ask), never as a chat message, so GET `/dms/:player_id/messages` doesn't return it. The window shows it through `dmLog(thread, messages)` (`online/social.ts`): the requester's line at `requested_at`, among the messages. Until the history's first page is in, the log shows "Loading messages…" (or the error + Retry); an empty thread shows "Say something to start the conversation." A window must never render a blank log (the 2026-11-13 prod bug: accepted pitch-only threads opened empty). Render-tested in `components/online/dmWindow.test.tsx`. In the request form, Enter sends the pitch (`enterSends`: not with Shift, not while an IME composes) through `form.requestSubmit()`, only when the button would be enabled (`canSend`: not busy, non-empty, re-ask wait over); Shift+Enter is a newline.

- Chat commands and `:sticker` live in `src/game/commands.ts` (pure parse + suggest, tested) and `src/components/ui/chatComposer.tsx` (shared by ChatBox and GroupChatBox). Add a command in `COMMANDS` + `parseCommand` + `suggest`, then run it in the composer's `run`.
- Addresses and names contain spaces and commas: never split arguments on them; match the longest known name at each position (`matchLongest`).

## Dev server gotcha

- `bun --hot` can cache a failed `@/…` import for a file created after it started (new modules and new images, e.g. `src/assets/players/*.jpg`) ("Could not resolve: @/game/commands") even though `tsc` and `bun test` resolve it. Saving the importer with a relative path once, then switching back to `@/…`, clears it; no restart needed.
