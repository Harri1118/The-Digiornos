import { useEffect, useRef, useState } from "react";
import { BACKEND_URL } from "./config";
import { debounce, liveUrl, openLive, routeEvent, type EventHandlers, type LiveStatus, type SocketLike, type StopReason } from "./live";

// How long a burst of "something changed" events waits before one snapshot refetch.
const REFETCH_DEBOUNCE_MS = 150;

type Options = {
  gameId: string;
  token: string | null;
  // The snapshot's last_event_id: the connection starts once it's known (null = not yet).
  after: number | null;
  // Event types handled in place (news, and later chat / sitdown / invite / auction); others refetch.
  handlers: EventHandlers;
  // Refetch the snapshot: debounced after unhandled events, at once after a reconnect's replay.
  refetch: () => void;
  // After a reconnect's replay, besides the snapshot (e.g. reload lists that aren't in it).
  onReconnect?: () => void;
  onStop: (reason: StopReason) => void;
};

// The live updates of one online game over its WebSocket (live.ts has the rules). Returns the
// connection status: callers poll the snapshot only while it's "down".
export function useGameEvents({ gameId, token, after, handlers, refetch, onReconnect, onStop }: Options): LiveStatus {
  const [status, setStatus] = useState<LiveStatus>("connecting");
  // The latest callbacks, so the connection isn't reopened when they change.
  const latest = useRef({ handlers, refetch, onReconnect, onStop });
  latest.current = { handlers, refetch, onReconnect, onStop };
  const started = after !== null;

  useEffect(() => {
    if (!token || after === null) return;
    const refetchSoon = debounce(() => latest.current.refetch(), REFETCH_DEBOUNCE_MS);
    setStatus("connecting");
    const conn = openLive({
      url: (a) => liveUrl(BACKEND_URL, gameId, token, a),
      after,
      // A browser WebSocket has these members; its handler types are just wider than SocketLike's.
      connect: (url) => new WebSocket(url) as unknown as SocketLike,
      onEvent: (frame) => {
        if (routeEvent(frame, latest.current.handlers) === "refetch") refetchSoon();
      },
      // After a reconnect, refetch once: the replay only covers the last hour of events.
      onReady: (reconnected) => {
        if (!reconnected) return;
        latest.current.refetch();
        latest.current.onReconnect?.();
      },
      onStatus: setStatus,
      onStop: (reason) => latest.current.onStop(reason),
    });
    return () => {
      refetchSoon.cancel();
      conn.close();
    };
    // `after` only matters for the first connect: the connection keeps its own cursor from then on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameId, token, started]);

  return status;
}
