import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { loadProperties, type Property } from "@/entities/property/property";

type PropertiesContextValue = {
    // Every property entry in the game: the single source of truth. Components read entries from
    // here (never keep their own copies), so a change made with updateProperty shows up everywhere.
    properties: Property[];
    getProperty: (id: number) => Property | undefined;
    // Properties owned by the player with this id (Player.id), in catalogue order.
    propertiesOf: (playerId: string) => Property[];
    // Merge changes into one entry, e.g. when the backend reports a new owner, worth or health.
    updateProperty: (id: number, changes: Partial<Omit<Property, "id">>) => void;
};

const PropertiesContext = createContext<PropertiesContextValue | null>(null);
const NONE: Property[] = [];

export function PropertiesProvider({ children }: { children: ReactNode }) {
    // Sample entries for now; the backend's game snapshot replaces this.
    const [properties, setProperties] = useState(loadProperties);

    const updateProperty = useCallback((id: number, changes: Partial<Omit<Property, "id">>) => {
        setProperties((prev) => prev.map((p) => (p.id === id ? { ...p, ...changes } : p)));
    }, []);

    // Lookups are rebuilt only when the entries change.
    const value = useMemo<PropertiesContextValue>(() => {
        const byId = new Map(properties.map((p) => [p.id, p]));
        const byOwner = new Map<string, Property[]>();
        for (const p of properties) {
            if (p.owned_by === null) continue;
            const owned = byOwner.get(p.owned_by);
            if (owned) owned.push(p);
            else byOwner.set(p.owned_by, [p]);
        }
        return {
            properties,
            getProperty: (id) => byId.get(id),
            propertiesOf: (playerId) => byOwner.get(playerId) ?? NONE,
            updateProperty,
        };
    }, [properties, updateProperty]);

    return <PropertiesContext.Provider value={value}>{children}</PropertiesContext.Provider>;
}

export function useProperties(): PropertiesContextValue {
    const context = useContext(PropertiesContext);
    if (!context) throw new Error("useProperties must be used inside <PropertiesProvider>");
    return context;
}
