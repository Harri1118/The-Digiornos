import { expect, mock, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GameContext, type GameContextValue } from "@/context/gameContext";
import { UiActionsContext, type UiActions } from "@/context/uiActions";
import { defaultPlayer, type Player } from "@/entities/player/player";
import type { DmThread, ServerChatMessage } from "@/online/api";
import { OnlineContext, type OnlineApi } from "@/online/onlineContext";
import { emptySocial, type SocialState } from "@/online/social";

// The avatar reads the roster store (no server snapshot): not what's under test here.
mock.module("../playerAvatar", () => ({ AvatarContent: () => null }));
const { default: OnlineDmWindow, enterSends } = await import("./dmWindow");

const me: Player = { ...defaultPlayer(), id: "me", name: "admin" };
const johnny: Player = { ...defaultPlayer(), id: "johnny", name: "Johnny Sack" };
const KEY = "dm:johnny";
const thread: DmThread = {
  id: "t1", player_id: "johnny", requested_by: "johnny", status: "accepted", pitch: "Table has a lot of mouths.",
  requested_at: "2026-11-11T10:00:01Z", answered_at: "2026-11-11T10:00:02Z", last_message: null,
};
const msg = (id: string, sender: string, at: string, body = id): ServerChatMessage => ({ id, sender_player_id: sender, kind: "text", body, card: null, sent_at: `2026-11-11T10:00:${at}Z` });

// `older` present = the newest page of history is in (null: nothing older).
const render = (social: Partial<SocialState>) => {
  const game = { mode: "online", me, others: [johnny], properties: [], actions: {}, over: null, getPlayer: (id: string) => [me, johnny].find((p) => p.id === id) } as unknown as GameContextValue;
  const online = { meId: "me", social: { ...emptySocial, ...social }, loadHistory: () => new Promise(() => {}), setOpen: () => {} } as unknown as OnlineApi;
  return renderToStaticMarkup(
    <GameContext.Provider value={game}>
      <OnlineContext.Provider value={online}>
        <UiActionsContext.Provider value={{ openPlayerStats: () => {} } as unknown as UiActions}>
          <OnlineDmWindow playerId="johnny" visible onClose={() => {}} />
        </UiActionsContext.Provider>
      </OnlineContext.Provider>
    </GameContext.Provider>,
  );
};
// The chat log's contents.
const log = (html: string) => html.slice(html.indexOf('class="chatbox-log"'), html.indexOf("chatbox-input-area"));

test("an accepted thread with only a pitch shows the pitch (not a blank window)", () => {
  const html = log(render({ threads: { johnny: thread }, messages: {}, older: { [KEY]: null } }));
  expect(html).toContain("Table has a lot of mouths.");
  expect(html).not.toContain("Say something");
});

test("the pitch, then every message since, in order", () => {
  const html = log(render({ threads: { johnny: thread }, messages: { [KEY]: [msg("m1", "me", "05", "Go on."), msg("m2", "johnny", "07", "Ritchie.")] }, older: { [KEY]: null } }));
  const at = (s: string) => html.indexOf(s);
  expect(at("Table has a lot of mouths.")).toBeGreaterThan(-1);
  expect(at("Table has a lot of mouths.")).toBeLessThan(at("Go on."));
  expect(at("Go on.")).toBeLessThan(at("Ritchie."));
});

test("an empty thread (no pitch, no messages) shows the placeholder", () => {
  expect(log(render({ threads: { johnny: { ...thread, pitch: "" } }, older: { [KEY]: null } }))).toContain("Say something to start the conversation.");
});

test("while the history loads: a loading line under the pitch, never blank", () => {
  const html = log(render({ threads: { johnny: thread } }));
  expect(html).toContain("Table has a lot of mouths.");
  expect(html).toContain("Loading messages…");
  expect(log(render({ threads: { johnny: { ...thread, pitch: "" } } }))).toContain("Loading messages…");
});

test("in the DM request's pitch box, Enter sends; Shift+Enter and IME composition don't", () => {
  expect(enterSends({ key: "Enter", shiftKey: false })).toBe(true);
  expect(enterSends({ key: "Enter", shiftKey: true })).toBe(false);
  expect(enterSends({ key: "Enter", shiftKey: false, isComposing: true })).toBe(false);
  expect(enterSends({ key: "a", shiftKey: false })).toBe(false);
});
