import { useEffect, useRef } from "react";
import { Eraser, Newspaper } from "lucide-react";
import type { NewsItem, NewsKind } from "@/data/sampleNews";

// How many of the newest items the sidebar feed shows; the rest are in the full log.
export const FEED_LIMIT = 15;

const KIND_LABEL: Record<NewsKind, string> = {
    auction: "Auction",
    sale: "Sale",
    burn: "Burn",
    transfer: "Transfer",
    sitdown: "Sitdown",
    foreclosure: "Foreclosure",
    jail: "Jail",
    crew: "Crew",
    market: "Market",
    out: "Out",
    game_over: "Game over",
};

const ago = (at: number) => {
    const m = Math.floor((Date.now() - at) / 60_000);
    return m < 1 ? "just now" : `${m}m ago`;
};

// One event: coloured stripe + kind label (colour coded by event kind), time, and text.
export function NewsEntry({ item }: { item: NewsItem }) {
    return (
        <article className={`news-item news-${item.kind}`}>
            <div className="news-item-meta">
                <span className="news-item-kind">{KIND_LABEL[item.kind] ?? item.kind}</span>
                <span className="news-item-time">{ago(item.at)}</span>
            </div>
            <p className="news-item-text">{item.text}</p>
        </article>
    );
}

type NewsFeedProps = {
    items: NewsItem[];
    // Events with id <= this were cleared from the feed; the full log still has them.
    clearedThrough: number;
    onClear: (throughId: number) => void;
    onViewAll: () => void;
};

// Read-only, chat-style feed of the latest FEED_LIMIT events not yet cleared (items are oldest
// first), plus buttons to open the full log and to clear the feed.
export default function NewsFeed({ items, clearedThrough, onClear, onViewAll }: NewsFeedProps) {
    const logRef = useRef<HTMLDivElement>(null);
    const latest = items.filter((item) => item.id > clearedThrough).slice(-FEED_LIMIT);

    // Start scrolled to the newest item (bottom), like a chat.
    useEffect(() => {
        const log = logRef.current;
        if (log) log.scrollTop = log.scrollHeight;
    }, [items]);

    return (
        <>
            <div className="news-feed" ref={logRef} role="log" aria-label="Recent news" tabIndex={0}>
                {latest.length > 0 ? (
                    latest.map((item) => <NewsEntry key={item.id} item={item} />)
                ) : (
                    <p className="news-feed-empty">You're all caught up. Older events are in View all news.</p>
                )}
            </div>
            <div className="news-actions">
                <button type="button" className="news-action" onClick={onViewAll} aria-haspopup="dialog">
                    <Newspaper size={14} aria-hidden="true" /> View all news ({items.length})
                </button>
                <button
                    type="button"
                    className="news-action"
                    onClick={() => onClear(items.at(-1)?.id ?? 0)}
                    disabled={latest.length === 0}
                    title="Clear the feed (the full log keeps everything)"
                >
                    <Eraser size={14} aria-hidden="true" /> Clear
                </button>
            </div>
        </>
    );
}

// Modal body: every event in the game, newest first.
export function NewsLog({ items }: { items: NewsItem[] }) {
    return (
        <div className="news-log">
            <header>
                <h2 className="news-log-title">
                    <Newspaper size={18} aria-hidden="true" /> All news
                </h2>
                <p className="news-log-subtitle">{items.length} events this game · newest first</p>
            </header>
            <div className="news-log-list" role="log" aria-label="All news">
                {[...items].reverse().map((item) => (
                    <NewsEntry key={item.id} item={item} />
                ))}
            </div>
        </div>
    );
}
