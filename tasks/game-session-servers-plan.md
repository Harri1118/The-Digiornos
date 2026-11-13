# Design note: game sessions on separate game servers (future)

**Status:** future design. **Not approved, not scheduled.** Docs only; nothing is built. It follows the Client/Game DB split ([db-split-plan.md](db-split-plan.md)), whose `client` module seam is the boundary this needs.

## The idea (the user's, 2026-11-13)

- A user starts a game; players join a lobby.
- The backend then starts a **game session in a separate process**, so the main backend isn't overloaded with API hits.
- Peers talk **directly to the game state** (the session) instead of the main backend.
- The session has **read-only access to the Client DB and the game-state DB**, and runs transactions that **avoid dirty and phantom reads**.
- All sessions query the **Parcel API**.

## Assessment (seen by the user)

**What fits Railway:**
- A separate **"Game Server" service** (a long-running container) that runs **many sessions** as tasks/processes. Scale it vertically, or with replicas.
- **Private networking** from the game servers to Game DB, Client Data and the Parcel API.
- The **Parcel API is read-only**, so it can run as replicas.
- A **SELECT-only Postgres role** on Client Data for the game servers.

**What doesn't fit as stated, and the adjustment:**
1. **A container per game:** Railway has no fast ephemeral-machine primitive; creating a service per game through the API is slow and clunky. → A **pool of game servers**, each running many games, with the main backend **assigning** each game to one.
2. **"Peers talk directly to the session":** a Railway service has one public domain, and replicas are load-balanced with **no per-game routing**. → Either a **router** (the main backend proxies the WebSocket/MCP traffic by game id to the right server), or a **public domain per game server** that the backend hands out.
3. **Read-only game DB:** the session has to **write** game state (buys, bids, ledger, events). Read-only applies **only to the Client DB**.
4. **Isolation:** Postgres **never does dirty reads**. **REPEATABLE READ** prevents phantoms; use **SERIALIZABLE** for contended buys/bids (retry on serialization failure). There's **no transaction or snapshot across two databases**, which the DB split's copy-at-join (player name/avatar/kind copied into the game) already avoids.

**Is it worth it yet?**
- Tokio already uses every core of the one backend. The load seen so far came from the **database and chatty agents**, not CPU.
- The real wins are **fault isolation** (one bad game can't take the others down) and **deploying without killing live games** (today a backend push restarts every running game's server; see `tasks/lessons.md`).
- Prerequisite: the DB split's `client` module (all account/profile/records SQL behind one module), so a game server can depend on it read-only, or call it over HTTP later.

## Rough shape, if it's picked up later

```
browser / agents ──► main backend (accounts, lobbies, router) ──► Client DB
                         │ assigns game → server, proxies WS/MCP by game id
                         ▼
                  game server pool (N games each) ──► Game DB (read/write)
                         │                         └► Client DB (SELECT-only role)
                         └──────────────────────────► Parcel API (replicas)
```

Open questions for then: how a game moves if its server dies (state is in Game DB, so another server can resume it); how the router learns assignments (a `game.server_id` column + heartbeat); MCP sessions over the proxy; and whether background loops (market, income, penalties, game over) run per server for its own games.
