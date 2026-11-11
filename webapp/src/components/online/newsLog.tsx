import { useEffect, useState } from "react";
import { Newspaper } from "lucide-react";
import { useOnline } from "@/online/onlineContext";
import { toNews } from "@/online/mapping";
import type { NewsItem } from "@/data/sampleNews";
import { NewsEntry } from "../newsFeed";

// Online "View all news": the game's whole log from the server, a page at a time (newest first; Clear
// doesn't hide anything here).
export default function OnlineNewsLog() {
  const online = useOnline()!;
  const [items, setItems] = useState<NewsItem[]>([]);
  const [next, setNext] = useState<number | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  const load = async (before?: number) => {
    const r = await online.newsPage(before);
    if (!r.ok) return setError(r.error);
    setError(null);
    // Pages come oldest → newest; the log shows newest first.
    setItems((prev) => {
      const ids = new Set(prev.map((n) => n.id));
      return [...prev, ...r.data.news.map(toNews).filter((n) => !ids.has(n.id))].sort((a, b) => b.id - a.id);
    });
    setNext(r.data.nextBefore);
  };
  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="news-log">
      <header>
        <h2 className="news-log-title">
          <Newspaper size={18} aria-hidden="true" /> All news
        </h2>
        <p className="news-log-subtitle">The whole game · newest first</p>
      </header>
      <div className="news-log-list" role="log" aria-label="All news">
        {items.map((item) => (
          <NewsEntry key={item.id} item={item} />
        ))}
        {next === undefined && !error && <p className="news-feed-empty">Loading…</p>}
        {next != null && (
          <button type="button" className="news-action news-log-more" onClick={() => void load(next)}>
            Load older news
          </button>
        )}
        {error && <p className="request-feedback is-error" role="alert">{error}</p>}
      </div>
    </div>
  );
}
