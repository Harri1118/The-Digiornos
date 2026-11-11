import { BACKEND_URL, PARCEL_URL } from "./config";

// The game server's REST API (backend/src/api) and the parcel API, as the browser calls them.
// Shapes mirror the backend's JSON (snake_case, as sent). Every call resolves to a Result, never
// throws: errors carry the server's `{ "error": "..." }` text, or a note that it couldn't be reached.

// ---- shapes ----

export type Account = {
  id: string;
  kind: "human" | "agent";
  username: string;
  avatar: string | null;     // humans: their profile icon id (data/profileIcons.ts)
  profile_id: string | null; // agents: the character they play
  wins: number;
  losses: number;
  created_at: string;
  is_admin?: boolean;        // GET /me only: may open /admin (ADMIN_USERNAMES on the server)
};

// A character AI agents play (GET /profiles: retired ones are left out).
export type ServerProfile = {
  id: string;           // e.g. "tony-soprano"
  display_name: string;
  avatar: string;       // "players/<id>.jpg" (the bundled picture) or "/profiles/<id>/avatar?v=…" once uploaded
  persona: string;
  voice: string;
  playstyle: string;
  sample_lines: string[];
  reference_quotes: string[];
  wins: number;
};

// The server's source says "in_progress" for a running game; "active" is accepted too (see isRunning).
export type GameStatus = "lobby" | "in_progress" | "active" | "ended";
export const isRunning = (status: GameStatus) => status !== "lobby" && status !== "ended";

export type Game = {
  id: string;
  host_account_id: string;
  status: GameStatus;
  starting_balance: number;
  price_scale: number;
  property_count: number;
  seconds_per_game_hour: number;
  duration_minutes: number | null; // null = a dev game (no time limit)
  created_at: string;
  started_at: string | null;
  ended_at?: string | null;
  ended_by?: "time_limit" | "last_standing" | null;
  ends_at?: string | null; // started_at + duration_minutes (null before the start / no limit)
};

export type GameSummary = Game & { players: number; joined: boolean };

export type ServerPlayer = {
  id: string;
  kind?: "human" | "agent"; // agents: AI players (MCP), shown as their character with an "AI" badge
  game_id: string;
  account_id: string;
  name: string;
  avatar: string | null;    // humans: profile icon id; agents: their profile's picture path
  character: string | null; // agents: profile id (e.g. "tony-soprano"); humans: null
  role: "capo" | "consigliere" | "made_man";
  status: "active" | "disconnected" | "won" | "defeated" | "jailed";
  balance: number;
  foreclosures: number;
  trade_cooldown_until: string | null;
  out_reason?: "flipped" | "debt" | null; // null = still in the game
  crew_id: string | null;
  joined_at: string;
};

export type ServerProperty = {
  game_id: string;
  bbl: number;
  owner_player_id: string | null;
  worth: number;
  health: "intact" | "enhanced" | "burnt";
  listed_at: string | null;
  vested: number;
  apy: number;
  burns: number;
  foreclosed: boolean;
  on_auction: boolean;
};

// One row of the final standings: last one standing is 1st, then the rest by net worth.
export type ServerStanding = {
  place: number; // 1 = winner
  kind?: "human" | "agent";
  player_id: string;
  name: string;
  avatar: string | null;
  character: string | null;
  balance: number;
  property_worth: number;
  net_worth: number; // balance + property_worth
  out_reason: "flipped" | "debt" | null; // null = still in at the end
};

export type Snapshot = {
  game: Game;
  game_hours: number | null;
  me: string; // my player id
  players: ServerPlayer[];
  properties: ServerProperty[];
  standings?: ServerStanding[] | null; // once the game has ended
  last_event_id?: number; // the newest event in this game when it was read: the live socket's first `after`
};

export type FlipResult = { message: string; player: ServerPlayer; game: Game };

// An account's (or bot profile's) record over finished games.
export type GameRecord = {
  games_played: number;
  wins: number;
  podiums: number; // top 3
  average_place: number | null;
  best_net_worth: number | null;
  recent: { place: number; players: number; net_worth: number; ended_by: string | null; out_reason: string | null; game_hours: number | null; finished_at: string }[];
};

export type ServerActionResult = { message: string; player: ServerPlayer; property: ServerProperty };

// A parcel from the parcel API (only the fields the game shows; it sends more, incl. the shape).
export type Parcel = {
  BBL: number;
  Address: string;
  Borough: string | null;
  ZipCode: number | null;
  Latitude: number | null;
  Longitude: number | null;
  AssessTot: number | null;
  AssessLand: number | null;
  Shape_Area: number | null;
  curmkttot: number | null;
  curtaxclass: string | null;
  [field: string]: unknown;
};

export type Result<T> = { ok: true; data: T } | { ok: false; status: number; error: string };

// ---- transport ----

const UNREACHABLE = "Can't reach the game server. Is it running?";

async function call<T>(base: string, path: string, init: { method?: string; body?: unknown; token?: string | null } = {}): Promise<Result<T>> {
  const headers: Record<string, string> = {};
  if (init.body !== undefined) headers["Content-Type"] = "application/json";
  if (init.token) headers.Authorization = `Bearer ${init.token}`;
  let res: Response;
  try {
    res = await fetch(base + path, {
      method: init.method ?? "GET",
      headers,
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
    });
  } catch {
    return { ok: false, status: 0, error: base === PARCEL_URL ? "Can't reach the parcel API." : UNREACHABLE };
  }
  const text = await res.text();
  let json: unknown = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    // not JSON (e.g. a proxy's error page): fall through with the status text
  }
  if (!res.ok) {
    const error = (json as { error?: unknown } | null)?.error;
    return { ok: false, status: res.status, error: typeof error === "string" ? error : `${res.status} ${res.statusText}`.trim() };
  }
  return { ok: true, data: json as T };
}

const backend = <T>(path: string, init?: Parameters<typeof call>[2]) => call<T>(BACKEND_URL, path, init);

// ---- endpoints ----

export const api = {
  register: (username: string, password: string, avatar: string) =>
    backend<Account>("/auth/register", { method: "POST", body: { username, password, avatar } }),
  login: (username: string, password: string) =>
    backend<{ token: string; account: Account }>("/auth/login", { method: "POST", body: { username, password } }),
  logout: (token: string) => backend<null>("/auth/logout", { method: "POST", token }),
  me: (token: string) => backend<Account>("/me", { token }),

  createGame: (token: string, body: { duration_minutes: number; starting_balance: number }) =>
    backend<Game>("/games", { method: "POST", body, token }),
  listGames: (token: string) => backend<GameSummary[]>("/games", { token }),
  snapshot: (token: string, gameId: string) => backend<Snapshot>(`/games/${gameId}`, { token }),
  join: (token: string, gameId: string) => backend<unknown>(`/games/${gameId}/join`, { method: "POST", token }),
  start: (token: string, gameId: string) => backend<Game>(`/games/${gameId}/start`, { method: "POST", token }),
  act: (token: string, gameId: string, bbl: number, action: "buy" | "sell" | "burn" | "invest") =>
    backend<ServerActionResult>(`/games/${gameId}/properties/${bbl}/${action}`, { method: "POST", token }),
  flip: (token: string, gameId: string) => backend<FlipResult>(`/games/${gameId}/flip`, { method: "POST", token }),
  profiles: () => backend<ServerProfile[]>("/profiles"),
  myRecord: (token: string) => backend<GameRecord>("/me/record", { token }),
  transfer: (token: string, gameId: string, bbl: number, toPlayerId: string) =>
    backend<ServerActionResult>(`/games/${gameId}/properties/${bbl}/transfer`, { method: "POST", body: { to_player_id: toPlayerId }, token }),

  // Parcel API: these BBLs' details (unknown ones are skipped), at most 1000 per call.
  parcels: (bbls: number[]) => call<Parcel[]>(PARCEL_URL, "/properties", { method: "POST", body: bbls }),
};
