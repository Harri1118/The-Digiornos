import { describe, expect, test } from "bun:test";
import { backoffDelay, closeOutcome, debounce, liveUrl, openLive, routeEvent, type LiveFrame, type LiveStatus, type SocketLike } from "./live";

// A fake WebSocket the test drives: open, frames, close.
class FakeSocket implements SocketLike {
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: ((e: { code: number; reason: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  closedWith: number | null = null;
  constructor(readonly url: string) {}
  open() {
    this.onopen?.();
  }
  send(frame: Partial<LiveFrame>) {
    this.onmessage?.({ data: JSON.stringify({ payload: {}, created_at: "2026-11-11T10:00:00Z", ...frame }) });
  }
  event(id: number, type = "property") {
    this.send({ id, type });
  }
  ready(last = 0) {
    this.send({ id: null, type: "ready", payload: { last_event_id: last } });
  }
  drop(code = 1006) {
    this.onclose?.({ code, reason: "" });
  }
  close(code?: number) {
    this.closedWith = code ?? 1000;
  }
}

// Fake timers and clock: run() fires the next timer and moves the clock to it.
function harness(after = 10) {
  const sockets: FakeSocket[] = [];
  const timers: { fn: () => void; at: number; id: number }[] = [];
  let clock = 0;
  let nextId = 1;
  const events: number[] = [];
  const readies: boolean[] = [];
  const statuses: LiveStatus[] = [];
  const stops: string[] = [];
  const conn = openLive({
    url: (a) => `ws://test/live?after=${a}`,
    after,
    connect: (url) => {
      const s = new FakeSocket(url);
      sockets.push(s);
      return s;
    },
    onEvent: (f) => events.push(f.id!),
    onReady: (r) => readies.push(r),
    onStatus: (s) => statuses.push(s),
    onStop: (r) => stops.push(r),
    setTimer: (fn, ms) => {
      const t = { fn, at: clock + ms, id: nextId++ };
      timers.push(t);
      return t.id;
    },
    clearTimer: (id) => {
      const i = timers.findIndex((t) => t.id === id);
      if (i >= 0) timers.splice(i, 1);
    },
    now: () => clock,
    random: () => 0.5, // no jitter
  });
  return {
    conn,
    sockets,
    timers,
    events,
    readies,
    statuses,
    stops,
    last: () => sockets.at(-1)!,
    advance: (ms: number) => {
      clock += ms;
    },
    // Fires the next timer; returns the delay it was set with.
    run: () => {
      timers.sort((a, b) => a.at - b.at);
      const t = timers.shift()!;
      const waited = t.at - clock;
      clock = t.at;
      t.fn();
      return waited;
    },
  };
}

describe("openLive", () => {
  test("first connect: after = the snapshot's last_event_id; replay, then ready; events in order", () => {
    const h = harness(10);
    expect(h.last().url).toBe("ws://test/live?after=10");
    h.last().open();
    h.last().event(11);
    h.last().event(12, "news");
    h.last().ready(12);
    h.last().event(13);
    expect(h.events).toEqual([11, 12, 13]);
    expect(h.readies).toEqual([false]);
    expect(h.statuses).toEqual(["up"]);
    expect(h.conn.lastId()).toBe(13);
  });

  test("an event twice (or one the snapshot already had) is dropped", () => {
    const h = harness(10);
    h.last().event(9);
    h.last().event(10);
    h.last().event(11);
    h.last().event(11);
    h.last().event(12);
    expect(h.events).toEqual([11, 12]);
  });

  test("unknown control frames and garbage are ignored", () => {
    const h = harness();
    h.last().send({ id: null, type: "hello" });
    h.last().onmessage?.({ data: "not json" });
    h.last().event(11);
    expect(h.events).toEqual([11]);
    expect(h.readies).toEqual([]);
  });

  test("dropped: down, reconnects from the last processed id; ready again = a reconnect", () => {
    const h = harness(10);
    h.last().open();
    h.last().ready();
    h.last().event(11);
    h.last().drop(1006);
    expect(h.statuses).toEqual(["up", "down"]);
    expect(h.run()).toBe(500);
    expect(h.sockets).toHaveLength(2);
    expect(h.last().url).toBe("ws://test/live?after=11");
    h.last().event(11); // replayed again by mistake: dropped
    h.last().event(12);
    h.last().ready(12);
    expect(h.events).toEqual([11, 12]);
    expect(h.readies).toEqual([false, true]);
    expect(h.statuses.at(-1)).toBe("up");
  });

  test("back-off 0.5 s, 1, 2, 4, 8, then every 10 s; reset after 30 s up", () => {
    const h = harness();
    const waits: number[] = [];
    for (let i = 0; i < 7; i++) {
      h.last().drop(1001);
      waits.push(h.run());
    }
    expect(waits).toEqual([500, 1000, 2000, 4000, 8000, 10_000, 10_000]);
    // This one stays up 30 s: the next drop starts over at 0.5 s.
    h.last().open();
    h.last().ready();
    h.advance(30_000);
    h.last().drop(1011);
    expect(h.run()).toBe(500);
    // A short-lived one doesn't reset it.
    h.last().open();
    h.advance(1000);
    h.last().drop(1006);
    expect(h.run()).toBe(1000);
  });

  test("jitter: ± 20%", () => {
    expect(backoffDelay(0, () => 0)).toBe(400);
    expect(backoffDelay(0, () => 1)).toBe(600);
    expect(backoffDelay(9, () => 0)).toBe(8000);
    expect(backoffDelay(9, () => 1)).toBe(12_000);
  });

  test.each([
    [4401, "unauthorized"],
    [4403, "forbidden"],
    [4404, "gone"],
  ] as const)("close %i: stop for good (%s), no retry", (code, reason) => {
    const h = harness();
    h.last().open();
    h.last().ready();
    h.last().drop(code);
    expect(h.stops).toEqual([reason]);
    expect(h.statuses.at(-1)).toBe("stopped");
    expect(h.timers).toHaveLength(0);
  });

  test("close(): closes the socket, cancels a pending retry, nothing more happens", () => {
    const h = harness();
    h.last().drop(1006);
    expect(h.timers).toHaveLength(1);
    h.conn.close();
    expect(h.timers).toHaveLength(0);
    const h2 = harness();
    const s = h2.last();
    h2.conn.close();
    expect(s.closedWith).toBe(1000);
    s.drop(1006); // the browser's close event after our close: ignored
    expect(h2.timers).toHaveLength(0);
    expect(h2.statuses).toEqual([]);
  });

  test("closeOutcome", () => {
    expect([1000, 1001, 1006, 1011, 4000].map(closeOutcome)).toEqual(["reconnect", "reconnect", "reconnect", "reconnect", "reconnect"]);
  });
});

test("liveUrl: ws for http, wss for https; token and after in the query", () => {
  expect(liveUrl("http://localhost:8080", "g1", "abc", 7)).toBe("ws://localhost:8080/games/g1/live?token=abc&after=7");
  expect(liveUrl("https://api.example.com", "g1", "a b", 0)).toBe("wss://api.example.com/games/g1/live?token=a+b&after=0");
});

test("routeEvent: handled types run their handler; any other type means refetch", () => {
  const seen: unknown[] = [];
  const handlers = { news: (p: unknown) => void seen.push(p) };
  const frame = (type: string): LiveFrame => ({ id: 1, type, payload: { id: 7 }, created_at: "" });
  expect(routeEvent(frame("news"), handlers)).toBe("handled");
  expect(seen).toEqual([{ id: 7 }]);
  expect(routeEvent(frame("property"), handlers)).toBe("refetch");
  expect(routeEvent(frame("something_new"), handlers)).toBe("refetch");
  // handled in place and the snapshot changed too
  expect(routeEvent(frame("dm_request"), { dm_request: () => "refetch" })).toBe("refetch");
});

test("debounce: a burst of calls runs once, after the last", () => {
  const timers = new Map<number, () => void>();
  let id = 0;
  let calls = 0;
  const d = debounce(
    () => calls++,
    150,
    (fn) => (timers.set(++id, fn), id),
    (t) => timers.delete(t as number),
  );
  d();
  d();
  d();
  expect(timers.size).toBe(1);
  const [firstId, fire] = [...timers.entries()][0]!;
  timers.delete(firstId);
  fire();
  expect(calls).toBe(1);
  d();
  d.cancel();
  expect(timers.size).toBe(0);
});
