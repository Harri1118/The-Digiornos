import { devProperties } from "@/data/devProperties";
import { BURN_MARKUP, BURNT_WORTH } from "@/game/rules";

// Kinds of game event; each has its own colour in the news feed.
// Online games add the server's kinds: market (refresh), out (a player left), game_over.
export type NewsKind = "auction" | "sale" | "burn" | "transfer" | "sitdown" | "foreclosure" | "jail" | "crew" | "market" | "out" | "game_over";

export type NewsItem = {
    id: number;
    kind: NewsKind;
    text: string;
    at: number; // when it happened (ms since epoch)
};

// Sample news from before the page opened (minutes ago). Oldest first, like a chat log. The properties are
// the dev game's (data/devProperties.ts): addresses and prices come from there, so they never drift.
const DEV = new Map(devProperties().map((p) => [p.id, p]));
const at = (bbl: number) => DEV.get(bbl)!.address;
const usd = (n: number) => `$${n.toLocaleString("en-US")}`;
// Its market price (market value / 100, before any burn or investment), times `factor`.
const price = (bbl: number, factor = 1) => {
    const p = DEV.get(bbl)!;
    return usd(Math.round((p.details?.curmkttot != null ? p.details.curmkttot / 100 : p.worth) * factor));
};

const INDUSTRIAL = 4024400001; // 70-01 51 AVENUE
const PUBLIC = 5053160001;     // 4236 HYLAN BOULEVARD
const ELEVATOR = 2045500012;   // 2922 BARNES AVENUE
const WALK_UP = 3011660001;    // 361 STERLING PLACE
const PARKING = 3027890003;    // 260 GRAHAM AVENUE
const MIXED = 4007930069;      // 23-15 STEINWAY STREET (the burnt one)
const OPEN_SPACE = 2031690020; // 2096 MORRIS AVENUE
const OFFICE = 1012630011;     // 45 WEST 47 STREET

const RAW_NEWS: (Omit<NewsItem, "at"> & { minutesAgo: number })[] = [
    { id: 1, kind: "sale", text: `Anthony Soprano bought ${at(INDUSTRIAL)} for ${price(INDUSTRIAL)}.`, minutesAgo: 58 },
    { id: 2, kind: "sale", text: `Feech La Manna bought ${at(PUBLIC)} for ${price(PUBLIC)}.`, minutesAgo: 55 },
    { id: 3, kind: "sitdown", text: "Junior Soprano called a sitdown with Phil Leotardo and Feech La Manna.", minutesAgo: 52 },
    { id: 4, kind: "auction", text: `Silvio Dante put ${at(ELEVATOR)} up for auction.`, minutesAgo: 49 },
    { id: 5, kind: "auction", text: `Paulie Walnuts bid ${price(ELEVATOR, 1.02)} on ${at(ELEVATOR)}.`, minutesAgo: 47 },
    { id: 6, kind: "auction", text: `Phil Leotardo bid ${price(ELEVATOR, 1.05)} on ${at(ELEVATOR)}.`, minutesAgo: 45 },
    { id: 7, kind: "sale", text: `Phil Leotardo won ${at(ELEVATOR)} at auction for ${price(ELEVATOR, 1.05)}.`, minutesAgo: 43 },
    { id: 8, kind: "transfer", text: `Silvio Dante transferred ${at(WALK_UP)} to Paulie Walnuts.`, minutesAgo: 40 },
    { id: 9, kind: "burn", text: `Feech La Manna burned ${at(PUBLIC)} and collected ${price(PUBLIC, BURN_MARKUP)} in insurance.`, minutesAgo: 37 },
    { id: 10, kind: "sitdown", text: "Anthony Soprano called a crew sitdown with Christopher Moltisanti and Bobby Baccalieri.", minutesAgo: 34 },
    { id: 11, kind: "sale", text: `Bobby Baccalieri bought ${at(PARKING)} for ${price(PARKING)}.`, minutesAgo: 31 },
    { id: 12, kind: "auction", text: `Junior Soprano put ${at(MIXED)} up for auction.`, minutesAgo: 28 },
    { id: 13, kind: "auction", text: `Anthony Soprano bid ${price(MIXED, 1.02)} on ${at(MIXED)}.`, minutesAgo: 26 },
    { id: 14, kind: "transfer", text: `Paulie Walnuts transferred ${at(WALK_UP)} to Christopher Moltisanti.`, minutesAgo: 23 },
    { id: 15, kind: "sitdown", text: "Phil Leotardo called a sitdown with Anthony Soprano and Junior Soprano.", minutesAgo: 20 },
    { id: 16, kind: "sale", text: `Christopher Moltisanti bought ${at(OPEN_SPACE)} for ${price(OPEN_SPACE)}.`, minutesAgo: 17 },
    { id: 17, kind: "sitdown", text: "Anthony Soprano called a sitdown with Silvio Dante and Paulie Walnuts.", minutesAgo: 14 },
    { id: 18, kind: "auction", text: `Phil Leotardo put ${at(OFFICE)} up for auction.`, minutesAgo: 9 },
    { id: 19, kind: "auction", text: `Feech La Manna bid ${price(OFFICE, 1.03)} on ${at(OFFICE)}.`, minutesAgo: 7 },
    { id: 20, kind: "burn", text: `Junior Soprano burned ${at(MIXED)} and collected ${price(MIXED, BURN_MARKUP)} in insurance.`, minutesAgo: 4 },
    { id: 21, kind: "transfer", text: `Bobby Baccalieri transferred ${at(PARKING)} to Anthony Soprano.`, minutesAgo: 1 },
    { id: 22, kind: "sale", text: `Silvio Dante bought ${at(MIXED)} for ${price(MIXED, BURNT_WORTH)}.`, minutesAgo: 0 },
];

const OPENED_AT = Date.now();
export const SAMPLE_NEWS: NewsItem[] = RAW_NEWS.map(({ minutesAgo, ...item }) => ({ ...item, at: OPENED_AT - minutesAgo * 60_000 }));
