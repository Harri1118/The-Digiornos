import type { PropertyDetails } from "@/entities/property/property";
import { BACKEND_URL } from "./config";

// The game server's REST API (backend/src/api), as the browser calls it: the only server it talks to.
// Shapes mirror the backend's JSON (snake_case, as sent). Every call resolves to a Result, never
// throws: errors carry the server's `{ "error": "..." }` text, or a note that it couldn't be reached.

// ---- shapes ----

export type Account = {
  id: string;
  kind: "human" | "agent"; // (bot accounts never log in)
  username: string;
  avatar: string | null;     // humans: their profile icon id (data/profileIcons.ts)
  profile_id: string | null; // agents: the character they play
  wins: number;
  losses: number;
  created_at: string;
  guest?: boolean;           // a temporary guest account ("Play now"): can't log back in, deleted a day after its last use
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
  ended_by?: "time_limit" | "last_standing" | "humans_out" | null;
  ends_at?: string | null; // started_at + duration_minutes (null before the start / no limit)
};

export type GameSummary = Game & { players: number; joined: boolean };

// GET /games/public (open lobbies) and GET /games/{id}/public (an invite card): no login, public
// fields only. `players` = people and AI agents; built-in bots are counted apart.
export type PublicGame = {
  id: string;
  status: GameStatus;
  host_name: string;
  players: number;
  bots: number;
  duration_minutes: number | null;
  starting_balance: number;
  created_at: string;
};

// Built-in bots: how sharply they play (pace, thresholds), never the rules. The backend's limits::MAX_BOTS.
export type BotDifficulty = "easy" | "normal" | "hard";
export const BOT_DIFFICULTIES: BotDifficulty[] = ["easy", "normal", "hard"];
export const MAX_BOTS = 8;

export type ServerPlayer = {
  id: string;
  kind?: "human" | "agent" | "bot"; // agents: AI players (MCP), shown as their character with an "AI" badge; bots: the server's own players ("Bot" badge)
  game_id: string;
  account_id: string;
  name: string;
  avatar: string | null;    // humans and bots: profile icon id; agents: their profile's picture path
  character: string | null; // agents: profile id (e.g. "tony-soprano"); humans: null
  role: "capo" | "consigliere" | "made_man";
  status: "active" | "disconnected" | "won" | "defeated" | "jailed";
  balance: number;
  foreclosures: number;
  trade_cooldown_until: string | null;
  out_reason?: "flipped" | "debt" | null; // null = still in the game
  online?: boolean; // presence: false = their live connection dropped (Disconnected), not out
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
  uninsured: number; // worth investments added since the last burn (not insured or marked up on a sale)
  apy: number;
  burns: number;
  foreclosed: boolean;
  on_auction: boolean;
  acquired_at: string | null; // when the current owner got it; null = no owner
  burnable_at: string | null; // when its owner may burn it (the insurance waiting period); null = no owner
  insurance_claimed: boolean; // its owner has burnt it: no second burn while they own it (cleared on a change of owner)
};

// One row of the final standings: last one standing is 1st, then the rest by net worth.
export type ServerStanding = {
  place: number; // 1 = winner
  kind?: "human" | "agent" | "bot";
  player_id: string;
  name: string;
  avatar: string | null;
  character: string | null;
  balance: number;
  property_worth: number;
  net_worth: number; // balance + property_worth
  out_reason: "flipped" | "debt" | null; // null = still in at the end
};

// ---- social (tasks/contracts/social.md) ----

export type Card = { title: string; rows: { label: string; value: string; alert?: boolean }[] };

export type ServerChatMessage = {
  id: string;
  sender_player_id: string;
  kind: "text" | "sticker" | "card" | "system";
  body: string | null; // text, the sticker emoji, or a system line ("X has joined the sit-down."); null for cards
  card: Card | null;
  sent_at: string;
};

export type DmThread = {
  id: string;
  player_id: string; // the OTHER player
  requested_by: string; // whoever sent the (latest) request
  status: "requested" | "accepted" | "declined";
  pitch: string;
  requested_at: string;
  answered_at: string | null;
  last_message: ServerChatMessage | null;
};
export type DmRequest = { thread_id: string; from_player_id: string; pitch: string; requested_at: string };

export type Sitdown = {
  id: string;
  caller_player_id: string;
  crew_only: boolean;
  started_at: string;
  members: { player_id: string; status: "invited" | "joined" | "declined" | "left" }[];
};

export type ServerCrew = { id: string; name: string; capo_player_id: string; member_ids: string[] };
export type CrewInvite = { id: string; crew_id: string; crew_name: string; from_player_id: string; to_player_id: string; merge: boolean; at: string };

export type ServerNewsItem = { id: number; kind: string; text: string; actor_player_id: string | null; bbl: number | null; at: string };
export type Page<T, C> = T & { next_before: C | null };

// ---- economy (tasks/contracts/economy.md) ----

export type AuctionBid = { player_id: string; amount: number; at: string };
export type Auction = {
  id: string;
  bbl: number;
  address: string;
  seller_player_id: string;
  status: "live" | "sold" | "no_bids" | "cancelled";
  opening_price: number;
  started_at: string;
  ends_at: string;
  high_bid: AuctionBid | null;
  min_bid: number | null;
  bid_count: number;
  bids: AuctionBid[]; // newest first
  passed_player_ids: string[];
  winner_player_id: string | null;
  final_amount: number | null;
  me: { passed: boolean; can_bid: boolean; max_bid: number };
};
export type AuctionResult = { message: string; auction: Auction };

export type Penalties = {
  tax_rate_per_hour: number;
  upkeep_base_per_hour: number;
  upkeep_per_burn_per_hour: number;
  disrepair_upkeep_multiplier: number;
  charged_through_hour: number;
  next_charge_hour: number;
  next_charge_at: string | null;
  my_next_tax: number;
  my_next_upkeep: number;
  debt_limit_seconds: number;
  my_out_at: string | null; // in debt: when you're out unless you get back above $0
};

export type Snapshot = {
  game: Game;
  game_hours: number | null;
  me: string; // my player id
  players: ServerPlayer[];
  properties: ServerProperty[];
  standings?: ServerStanding[] | null; // once the game has ended
  last_event_id?: number; // the newest event in this game when it was read: the live socket's first `after`
  // social
  crews?: ServerCrew[];
  my_invites?: { crews: CrewInvite[]; sitdowns: Sitdown[]; dms: DmRequest[] };
  my_sitdowns?: Sitdown[];
  news?: ServerNewsItem[]; // the latest 15, oldest first, unfiltered
  news_cleared_through?: number | null;
  // economy
  auctions?: Auction[]; // live ones (auctions are public only)
  penalties?: Penalties;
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

// A parcel as the parcel API sends it, served by the backend: the full parcel (`Property.details`).
// Live events carry it too, without the outline (`points` / `parts` absent) when that's large.
export type Parcel = PropertyDetails;

// GET /dev/properties: a random parcel with a random state, for a dev game (game/devDeal.ts deals it).
// The snapshot's property fields (no game, no owner clock: dev games have no burn wait) + how it was dealt + the whole parcel.
export type DevProperty = Omit<ServerProperty, "game_id" | "acquired_at" | "burnable_at" | "insurance_claimed"> & { state: "vacant" | "owned" | "destroyed"; parcel: Parcel };

// GET /auth/challenge: a question to answer when registering; send its token with the answer.
export type Challenge = { token: string; question: string; expires_at: string };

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
    return { ok: false, status: 0, error: UNREACHABLE };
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
  challenge: () => backend<Challenge>("/auth/challenge"),
  register: (username: string, password: string, avatar: string, challengeToken: string, answer: string) =>
    backend<Account>("/auth/register", { method: "POST", body: { username, password, avatar, challenge_token: challengeToken, answer } }),
  login: (username: string, password: string) =>
    backend<{ token: string; account: Account }>("/auth/login", { method: "POST", body: { username, password } }),
  // "Play now": a temporary guest account and its session, like a login (no challenge).
  guest: () => backend<{ token: string; account: Account }>("/auth/guest", { method: "POST" }),
  logout: (token: string) => backend<null>("/auth/logout", { method: "POST", token }),
  me: (token: string) => backend<Account>("/me", { token }),

  createGame: (token: string, body: { duration_minutes?: number; starting_balance: number; dev?: boolean }) =>
    backend<Game>("/games", { method: "POST", body, token }),
  // "Play now": a game against 3 bots, hosted by the caller, already started.
  quickGame: (token: string) => backend<Game>("/games/quick", { method: "POST", token }),
  listGames: (token: string) => backend<GameSummary[]>("/games", { token }),
  // No login (rate-limited per IP): open lobbies, newest first; one game's invite card.
  publicLobbies: () => backend<PublicGame[]>("/games/public"),
  publicGame: (gameId: string) => backend<PublicGame>(`/games/${gameId}/public`),
  snapshot: (token: string, gameId: string) => backend<Snapshot>(`/games/${gameId}`, { token }),
  join: (token: string, gameId: string) => backend<unknown>(`/games/${gameId}/join`, { method: "POST", token }),
  start: (token: string, gameId: string) => backend<Game>(`/games/${gameId}/start`, { method: "POST", token }),
  // Host only, lobby only: deletes the lobby; everyone in it gets a `lobby_closed` event.
  cancel: (token: string, gameId: string) => backend<{ message: string }>(`/games/${gameId}/cancel`, { method: "POST", token }),
  // Host only, lobby only: built-in bots (server-run players, kind "bot"), at most MAX_BOTS a game.
  addBots: (token: string, gameId: string, count: number, difficulty: BotDifficulty) =>
    backend<{ message: string; players: ServerPlayer[] }>(`/games/${gameId}/bots`, { method: "POST", body: { count, difficulty }, token }),
  removeBot: (token: string, gameId: string, playerId: string) =>
    backend<{ message: string }>(`/games/${gameId}/bots/${playerId}`, { method: "DELETE", token }),
  act: (token: string, gameId: string, bbl: number, action: "buy" | "sell" | "burn" | "invest") =>
    backend<ServerActionResult>(`/games/${gameId}/properties/${bbl}/${action}`, { method: "POST", token }),
  flip: (token: string, gameId: string) => backend<FlipResult>(`/games/${gameId}/flip`, { method: "POST", token }),
  profiles: () => backend<ServerProfile[]>("/profiles"),
  // Public: whether the admin has agents (MCP) switched on.
  mcpSetting: () => backend<{ enabled: boolean }>("/settings/mcp"),
  myRecord: (token: string) => backend<GameRecord>("/me/record", { token }),
  transfer: (token: string, gameId: string, bbl: number, toPlayerId: string) =>
    backend<ServerActionResult>(`/games/${gameId}/properties/${bbl}/transfer`, { method: "POST", body: { to_player_id: toPlayerId }, token }),

  // ---- social ----
  listDms: (t: string, g: string) => backend<{ threads: DmThread[] }>(`/games/${g}/dms`, { token: t }),
  requestDm: (t: string, g: string, playerId: string, pitch: string) =>
    backend<{ message: string; thread: DmThread }>(`/games/${g}/dms/${playerId}/request`, { method: "POST", body: { pitch }, token: t }),
  answerDm: (t: string, g: string, playerId: string, answer: "accept" | "decline") =>
    backend<{ message: string; thread: DmThread }>(`/games/${g}/dms/${playerId}/${answer}`, { method: "POST", token: t }),
  sendDm: (t: string, g: string, playerId: string, kind: "text" | "sticker", body: string) =>
    backend<{ message: ServerChatMessage }>(`/games/${g}/dms/${playerId}/messages`, { method: "POST", body: { kind, body }, token: t }),
  dmMessages: (t: string, g: string, playerId: string, before?: string) =>
    backend<Page<{ thread: DmThread | null; messages: ServerChatMessage[] }, string>>(`/games/${g}/dms/${playerId}/messages${before ? `?before=${before}` : ""}`, { token: t }),

  callSitdown: (t: string, g: string, playerIds: string[], crewOnly: boolean) =>
    backend<{ message: string; sitdown: Sitdown }>(`/games/${g}/sitdowns`, { method: "POST", body: { player_ids: playerIds, crew_only: crewOnly }, token: t }),
  sitdownAction: (t: string, g: string, sitdownId: string, action: "accept" | "decline" | "leave" | "salute") =>
    backend<{ message: string; sitdown?: Sitdown }>(`/games/${g}/sitdowns/${sitdownId}/${action}`, { method: "POST", token: t }),
  sendSitdown: (t: string, g: string, sitdownId: string, kind: "text" | "sticker", body: string) =>
    backend<{ message: ServerChatMessage }>(`/games/${g}/sitdowns/${sitdownId}/messages`, { method: "POST", body: { kind, body }, token: t }),
  sitdownMessages: (t: string, g: string, sitdownId: string, before?: string) =>
    backend<Page<{ sitdown: Sitdown; messages: ServerChatMessage[] }, string>>(`/games/${g}/sitdowns/${sitdownId}/messages${before ? `?before=${before}` : ""}`, { token: t }),

  createCrew: (t: string, g: string, name: string) => backend<{ message: string; crew: ServerCrew }>(`/games/${g}/crews`, { method: "POST", body: { name }, token: t }),
  inviteToCrew: (t: string, g: string, playerId: string) =>
    backend<{ message: string; invite: CrewInvite }>(`/games/${g}/crews/invites`, { method: "POST", body: { player_id: playerId }, token: t }),
  answerCrewInvite: (t: string, g: string, inviteId: string, answer: "accept" | "decline") =>
    backend<{ message: string }>(`/games/${g}/crews/invites/${inviteId}/${answer}`, { method: "POST", token: t }),
  leaveCrew: (t: string, g: string) => backend<{ message: string }>(`/games/${g}/crews/leave`, { method: "POST", token: t }),
  kickFromCrew: (t: string, g: string, playerId: string) => backend<{ message: string }>(`/games/${g}/crews/kick`, { method: "POST", body: { player_id: playerId }, token: t }),

  news: (t: string, g: string, before?: number) => backend<Page<{ news: ServerNewsItem[] }, number>>(`/games/${g}/news${before ? `?before=${before}` : ""}`, { token: t }),
  clearNews: (t: string, g: string, throughId: number) =>
    backend<{ news_cleared_through: number }>(`/games/${g}/news/clear`, { method: "POST", body: { through_id: throughId }, token: t }),
  // /status: a server-built card; `share` posts it into a chat (an accepted DM or a joined sitdown).
  statusCard: (t: string, g: string, target: { player_id: string } | { bbl: number }, share?: { player_id: string } | { sitdown_id: string }) =>
    backend<{ card: Card; message: ServerChatMessage | null }>(`/games/${g}/status`, { method: "POST", body: { ...target, ...(share ? { share } : {}) }, token: t }),

  // ---- auctions ----
  startAuction: (t: string, g: string, bbl: number) =>
    backend<AuctionResult>(`/games/${g}/auctions`, { method: "POST", body: { bbl }, token: t }),
  bid: (t: string, g: string, auctionId: string, amount: number) =>
    backend<AuctionResult>(`/games/${g}/auctions/${auctionId}/bids`, { method: "POST", body: { amount }, token: t }),
  pass: (t: string, g: string, auctionId: string) => backend<AuctionResult>(`/games/${g}/auctions/${auctionId}/pass`, { method: "POST", token: t }),
  getAuction: (t: string, g: string, auctionId: string) => backend<Auction>(`/games/${g}/auctions/${auctionId}`, { token: t }),

  // These BBLs' parcel details (the parcel API's data, from the backend's store; BBLs not in the
  // game are skipped), at most 1000 per call.
  parcels: (t: string, g: string, bbls: number[]) => backend<Parcel[]>(`/games/${g}/parcels`, { method: "POST", body: bbls, token: t }),

  // ---- dev games (no login) ----
  // `state`: only that state (the dev market loop asks for vacant ones: new listings); omitted, a random mix.
  devProperties: (amount = 10, state?: DevProperty["state"]) =>
    backend<DevProperty[]>(`/dev/properties?amount=${amount}${state ? `&state=${state}` : ""}`),
};
