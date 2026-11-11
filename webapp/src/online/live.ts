// The live connection to an online game: the WebSocket at /games/:id/live (tasks/contracts/realtime.md).
// Framework-free so it's testable with a fake socket and fake timers (live.test.ts); the React side is
// useGameEvents.ts.
//
// What it does, per the contract:
// - connects with `after` = the last event id processed (the snapshot's last_event_id at first), so
//   the server replays what was missed, then sends a `ready` control frame, then streams live;
// - drops events it has already processed (by id: applying one twice must be harmless);
// - on 4401 / 4403 / 4404 stops for good; on anything else reconnects with back-off 0.5 s, 1, 2, 4,
//   8, then every 10 s (± 20% jitter), the back-off resetting once a connection has stayed up 30 s.

// One frame from the server. Events have an id; control frames (`ready`) have id null.
export type LiveFrame = { id: number | null; type: string; payload: unknown; created_at: string };

// The part of a browser WebSocket this uses (a fake in tests).
export type SocketLike = {
  onopen: (() => void) | null;
  onmessage: ((e: { data: unknown }) => void) | null;
  onclose: ((e: { code: number; reason: string }) => void) | null;
  onerror: (() => void) | null;
  close: (code?: number) => void;
};

// "connecting": first connection, not ready yet; "up": ready and streaming; "down": lost, retrying
// (the caller polls the snapshot meanwhile); "stopped": closed for good.
export type LiveStatus = "connecting" | "up" | "down" | "stopped";
export type StopReason = "unauthorized" | "forbidden" | "gone";

export const BACKOFF_MS = [500, 1000, 2000, 4000, 8000, 10_000];
export const STABLE_MS = 30_000;

// The wait before reconnect attempt `attempt` (0-based), ± 20% (`random` like Math.random).
export function backoffDelay(attempt: number, random: () => number = Math.random): number {
  const base = BACKOFF_MS[Math.min(attempt, BACKOFF_MS.length - 1)]!;
  return Math.round(base * (0.8 + 0.4 * random()));
}

// What a close code means: stop for good, or reconnect (1001 restart, 1006 dropped, 1011 error…).
export function closeOutcome(code: number): StopReason | "reconnect" {
  if (code === 4401) return "unauthorized";
  if (code === 4403) return "forbidden";
  if (code === 4404) return "gone";
  return "reconnect";
}

// ws(s)://<backend>/games/<id>/live?token=…&after=… (the token goes in the URL: browsers can't set
// headers on a WebSocket).
export function liveUrl(backend: string, gameId: string, token: string, after: number): string {
  const url = new URL(`${backend.replace(/^http/, "ws")}/games/${gameId}/live`);
  url.searchParams.set("token", token);
  url.searchParams.set("after", String(after));
  return url.toString();
}

export type LiveOptions = {
  url: (after: number) => string;
  after: number; // the first cursor: the snapshot's last_event_id
  connect: (url: string) => SocketLike;
  onEvent: (frame: LiveFrame) => void; // each event once, in id order
  onReady: (reconnected: boolean) => void; // the replay is done; on a reconnect, refetch the snapshot
  onStatus: (status: LiveStatus) => void;
  onStop: (reason: StopReason) => void;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (timer: unknown) => void;
  now?: () => number;
  random?: () => number;
};

export type LiveConnection = { close: () => void; lastId: () => number };

export function openLive(o: LiveOptions): LiveConnection {
  const setTimer = o.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
  const clearTimer = o.clearTimer ?? ((t) => clearTimeout(t as ReturnType<typeof setTimeout>));
  const now = o.now ?? Date.now;
  let lastId = o.after;
  let attempt = 0;
  let wasReady = false; // a connection has been ready before: the next ready is a reconnect
  let status: LiveStatus = "connecting";
  let stopped = false;
  let socket: SocketLike | null = null;
  let openedAt = 0;
  let timer: unknown = null;

  const setStatus = (s: LiveStatus) => {
    if (s === status) return;
    status = s;
    o.onStatus(s);
  };

  const onFrame = (raw: unknown) => {
    let frame: LiveFrame;
    try {
      frame = JSON.parse(String(raw)) as LiveFrame;
    } catch {
      return; // not JSON: ignore
    }
    if (!frame || typeof frame.type !== "string") return;
    if (frame.id === null) {
      if (frame.type !== "ready") return; // control frames we don't know: ignore
      setStatus("up");
      o.onReady(wasReady);
      wasReady = true;
      return;
    }
    if (typeof frame.id !== "number" || frame.id <= lastId) return; // already processed
    lastId = frame.id;
    o.onEvent(frame);
  };

  const connect = () => {
    if (stopped) return;
    const s = o.connect(o.url(lastId));
    socket = s;
    s.onopen = () => {
      openedAt = now();
    };
    s.onmessage = (e) => {
      if (socket === s) onFrame(e.data);
    };
    s.onerror = () => {}; // a close follows
    s.onclose = (e) => {
      if (socket !== s || stopped) return;
      socket = null;
      const outcome = closeOutcome(e.code);
      if (outcome !== "reconnect") {
        stopped = true;
        setStatus("stopped");
        o.onStop(outcome);
        return;
      }
      // A connection that stayed up a while starts the back-off over.
      if (openedAt && now() - openedAt >= STABLE_MS) attempt = 0;
      openedAt = 0;
      setStatus("down");
      timer = setTimer(() => {
        timer = null;
        connect();
      }, backoffDelay(attempt++, o.random));
    };
  };

  connect();
  return {
    close: () => {
      stopped = true;
      if (timer !== null) clearTimer(timer);
      const s = socket;
      socket = null;
      s?.close(1000);
    },
    lastId: () => lastId,
  };
}

// Event types handled in place (chat, DM requests, news…); any other type, or an unknown one, means
// "something changed": refetch the snapshot. A handler may also ask for a refetch (it updated its
// own state, but the snapshot changed too, e.g. a DM request also lands in `my_invites`).
export type EventHandlers = Partial<Record<string, (payload: unknown, frame: LiveFrame) => void | "refetch">>;

export function routeEvent(frame: LiveFrame, handlers: EventHandlers): "handled" | "refetch" {
  const handle = handlers[frame.type];
  if (!handle) return "refetch";
  return handle(frame.payload, frame) === "refetch" ? "refetch" : "handled";
}

// Calls `fn` once, `ms` after the last of a burst of calls (a buy sends `property` + `player` + `news`).
export function debounce(fn: () => void, ms: number, setTimer: (fn: () => void, ms: number) => unknown = (f, m) => setTimeout(f, m), clearTimer: (t: unknown) => void = (t) => clearTimeout(t as ReturnType<typeof setTimeout>)) {
  let timer: unknown = null;
  const call = () => {
    if (timer !== null) clearTimer(timer);
    timer = setTimer(() => {
      timer = null;
      fn();
    }, ms);
  };
  call.cancel = () => {
    if (timer !== null) clearTimer(timer);
    timer = null;
  };
  return call;
}
