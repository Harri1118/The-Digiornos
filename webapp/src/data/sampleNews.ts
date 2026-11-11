// Kinds of game event; each has its own colour in the news feed.
// Online games add the server's kinds: market (refresh), out (a player left), game_over.
export type NewsKind = "auction" | "sale" | "burn" | "transfer" | "sitdown" | "foreclosure" | "jail" | "crew" | "market" | "out" | "game_over";

export type NewsItem = {
    id: number;
    kind: NewsKind;
    text: string;
    at: number; // when it happened (ms since epoch)
};

// Sample news from before the page opened (minutes ago). Oldest first, like a chat log.
const RAW_NEWS: (Omit<NewsItem, "at"> & { minutesAgo: number })[] = [
    { id: 1, kind: "sale", text: "Anthony Soprano bought 4768 Euclid Rd Ste 104 for $24,500.", minutesAgo: 58 },
    { id: 2, kind: "sale", text: "Feech La Manna bought 8255 Craig St for $24,500.", minutesAgo: 55 },
    { id: 3, kind: "sitdown", text: "Junior Soprano called a sitdown with Phil Leotardo and Feech La Manna.", minutesAgo: 52 },
    { id: 4, kind: "auction", text: "Silvio Dante put 2929 Covington Ct up for auction.", minutesAgo: 49 },
    { id: 5, kind: "auction", text: "Paulie Walnuts bid $25,000 on 2929 Covington Ct.", minutesAgo: 47 },
    { id: 6, kind: "auction", text: "Phil Leotardo bid $25,800 on 2929 Covington Ct.", minutesAgo: 45 },
    { id: 7, kind: "sale", text: "Phil Leotardo won 2929 Covington Ct at auction for $25,800.", minutesAgo: 43 },
    { id: 8, kind: "transfer", text: "Silvio Dante transferred 300 Linden St Apt 4 to Paulie Walnuts.", minutesAgo: 40 },
    { id: 9, kind: "burn", text: "Feech La Manna burned 8255 Craig St and collected $1,850 in insurance.", minutesAgo: 37 },
    { id: 10, kind: "sitdown", text: "Anthony Soprano called a crew sitdown with Christopher Moltisanti and Bobby Baccalieri.", minutesAgo: 34 },
    { id: 11, kind: "sale", text: "Bobby Baccalieri bought 24321 County Road 96 for $24,500.", minutesAgo: 31 },
    { id: 12, kind: "auction", text: "Junior Soprano put 1608 W Sherwin Ave up for auction.", minutesAgo: 28 },
    { id: 13, kind: "auction", text: "Anthony Soprano bid $24,900 on 1608 W Sherwin Ave.", minutesAgo: 26 },
    { id: 14, kind: "transfer", text: "Paulie Walnuts transferred 300 Linden St Apt 4 to Christopher Moltisanti.", minutesAgo: 23 },
    { id: 15, kind: "sitdown", text: "Phil Leotardo called a sitdown with Anthony Soprano and Junior Soprano.", minutesAgo: 20 },
    { id: 16, kind: "sale", text: "Christopher Moltisanti bought 509 Roosevelt Blvd for $24,500.", minutesAgo: 17 },
    { id: 17, kind: "sitdown", text: "Anthony Soprano called a sitdown with Silvio Dante and Paulie Walnuts.", minutesAgo: 14 },
    { id: 18, kind: "auction", text: "Phil Leotardo put 6886 US Highway 129 up for auction.", minutesAgo: 9 },
    { id: 19, kind: "auction", text: "Feech La Manna bid $26,000 on 6886 US Highway 129.", minutesAgo: 7 },
    { id: 20, kind: "burn", text: "Junior Soprano burned 1608 W Sherwin Ave and collected $1,850 in insurance.", minutesAgo: 4 },
    { id: 21, kind: "transfer", text: "Bobby Baccalieri transferred 24321 County Road 96 to Anthony Soprano.", minutesAgo: 1 },
    { id: 22, kind: "sale", text: "Silvio Dante bought 1608 W Sherwin Ave for $24,500.", minutesAgo: 0 },
];

const OPENED_AT = Date.now();
export const SAMPLE_NEWS: NewsItem[] = RAW_NEWS.map(({ minutesAgo, ...item }) => ({ ...item, at: OPENED_AT - minutesAgo * 60_000 }));
