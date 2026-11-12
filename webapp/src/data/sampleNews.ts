// Kinds of game event; each has its own colour in the news feed.
// Online games add the server's kinds: market (refresh), out (a player left), game_over.
export type NewsKind = "auction" | "sale" | "burn" | "transfer" | "sitdown" | "foreclosure" | "jail" | "crew" | "market" | "out" | "game_over";

export type NewsItem = {
    id: number;
    kind: NewsKind;
    text: string;
    at: number; // when it happened (ms since epoch)
};

// Sample news from before the page opened (minutes ago), oldest first like a chat log. Only sitdowns:
// a dev game's properties are random (fetched when it starts), so no news names an address.
const RAW_NEWS: (Omit<NewsItem, "at"> & { minutesAgo: number })[] = [
    { id: 1, kind: "sitdown", text: "Junior Soprano called a sitdown with Phil Leotardo and Feech La Manna.", minutesAgo: 52 },
    { id: 2, kind: "sitdown", text: "Anthony Soprano called a crew sitdown with Christopher Moltisanti and Bobby Baccalieri.", minutesAgo: 34 },
    { id: 3, kind: "sitdown", text: "Phil Leotardo called a sitdown with Anthony Soprano and Junior Soprano.", minutesAgo: 20 },
    { id: 4, kind: "sitdown", text: "Anthony Soprano called a sitdown with Silvio Dante and Paulie Walnuts.", minutesAgo: 14 },
];

const OPENED_AT = Date.now();
export const SAMPLE_NEWS: NewsItem[] = RAW_NEWS.map(({ minutesAgo, ...item }) => ({ ...item, at: OPENED_AT - minutesAgo * 60_000 }));
