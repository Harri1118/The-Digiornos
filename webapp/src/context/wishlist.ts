import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import type { Property } from "@/entities/property/property";
import { loadWishlist, pruneWishlist, saveWishlist, toggleWishlist, wishlistKey, wishlistProperties } from "@/game/wishlist";
import { useOnline } from "@/online/onlineContext";
import { useGame } from "./gameContext";

// The wishlist (game/wishlist.ts) for both modes: dev games (GameProvider) and online games
// (OnlineGameProvider). A small store over localStorage, so every component calling useWishlist()
// (the left panel's rows and section, the right panel's star) sees the same list without a provider.

const cache = new Map<string, number[]>(); // storage key → ids (a stable array per change)
const listeners = new Set<() => void>();

const read = (key: string) => {
    let ids = cache.get(key);
    if (!ids) cache.set(key, (ids = loadWishlist(key)));
    return ids;
};
const write = (key: string, ids: number[]) => {
    cache.set(key, ids);
    saveWishlist(key, ids);
    listeners.forEach((l) => l());
};
const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
};

export function useWishlist() {
    const { me, properties, loadingProperties } = useGame();
    // Dev games: "dev" + my id (a new dev game prunes the last one's ids).
    const key = wishlistKey(useOnline()?.gameId ?? "dev", me.id);
    const ids = useSyncExternalStore(subscribe, () => read(key), () => read(key));

    // A listing that left the market (bought, auctioned, foreclosed, refreshed off) drops out and the
    // stored list follows. Not while a dev game's properties are still loading (all ids would look unknown).
    useEffect(() => {
        if (loadingProperties) return;
        const kept = pruneWishlist(ids, properties);
        if (kept !== ids) write(key, kept);
    }, [key, ids, properties, loadingProperties]);

    const has = useCallback((id: number) => ids.includes(id), [ids]);
    const toggle = useCallback((property: Property) => write(key, toggleWishlist(read(key), property)), [key]);
    const listed = useMemo(() => wishlistProperties(ids, properties), [ids, properties]);
    return { has, toggle, properties: listed };
}
