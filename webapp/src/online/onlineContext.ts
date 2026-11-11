import { createContext, useContext } from "react";
import type { Auction, Card, CrewInvite, DmRequest, Penalties, ServerChatMessage, ServerNewsItem, Sitdown } from "./api";
import type { Channel, SocialState } from "./social";

// The online-only part of a game, next to the shared GameContext: what the server has that a dev game
// doesn't (DM threads, sitdowns, invites, auctions, penalties) and the calls behind each window.
// Provided by OnlineGameProvider; `useOnline()` is null in a dev game, so components branch on it.

// Every call answers like a game action (the server's message or error text), plus its data.
export type OnlineResult<T = undefined> = { ok: true; message: string; data: T } | { ok: false; error: string };

export type OnlineApi = {
  meId: string;
  social: SocialState;
  // From the snapshot.
  invites: { crews: CrewInvite[]; sitdowns: Sitdown[]; dms: DmRequest[] };
  mySitdowns: Sitdown[]; // live sitdowns I've joined (incl. the ones I called)
  auctions: Auction[]; // live auctions, as I may see them
  myAuctionInvites: string[]; // auction ids
  penalties: Penalties | null;

  dm: {
    request: (playerId: string, pitch: string) => Promise<OnlineResult>;
    answer: (playerId: string, answer: "accept" | "decline") => Promise<OnlineResult>;
    send: (playerId: string, kind: "text" | "sticker", body: string) => Promise<OnlineResult>;
  };
  sitdown: {
    answer: (sitdownId: string, answer: "accept" | "decline") => Promise<OnlineResult>;
    leave: (sitdownId: string) => Promise<OnlineResult>;
    salute: (sitdownId: string) => Promise<OnlineResult>;
    send: (sitdownId: string, kind: "text" | "sticker", body: string) => Promise<OnlineResult>;
  };
  // A conversation's history: the newest page, then older ones ("older" = the next page back).
  loadHistory: (channel: Channel, older?: boolean) => Promise<OnlineResult>;
  // A conversation window opened or closed (open ones count as read).
  setOpen: (channel: Channel, open: boolean) => void;
  answerCrewInvite: (inviteId: string, answer: "accept" | "decline") => Promise<OnlineResult>;
  auction: {
    start: (bbl: number, visibility: "public" | "private", invitePlayerIds: string[]) => Promise<OnlineResult<Auction>>;
    invite: (auctionId: string, playerIds: string[]) => Promise<OnlineResult<Auction>>;
    bid: (auctionId: string, amount: number) => Promise<OnlineResult<Auction>>;
    pass: (auctionId: string) => Promise<OnlineResult<Auction>>;
    get: (auctionId: string) => Promise<OnlineResult<Auction>>;
  };
  // "View all news": a page of the whole log, newest page first (`before` = the previous page's cursor).
  newsPage: (before?: number) => Promise<OnlineResult<{ news: ServerNewsItem[]; nextBefore: number | null }>>;
  // /status: a server-built card; shared into this chat when `share` is set (it then arrives as a message).
  statusCard: (target: { player_id: string } | { bbl: number }, share?: Channel) => Promise<OnlineResult<{ card: Card; message: ServerChatMessage | null }>>;
};

export const OnlineContext = createContext<OnlineApi | null>(null);
export const useOnline = () => useContext(OnlineContext);
