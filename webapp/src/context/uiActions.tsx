import { createContext, useContext } from "react";
import type { Player } from "@/entities/player/player";
import type { ActionResult } from "./gameContext";

// Opening the floating windows (and the player stats modal) App manages, for components deep in the tree
// (e.g. chat commands).
export type UiActions = {
    openChat: (playerName: string) => void;
    // Opens the auction window for a property; with `autoStart`, starts it at once (the /bid command).
    openAuction: (propertyId: number, autoStart?: boolean) => void;
    openTransfer: (propertyId: number) => void;
    // Calls a sitdown with these players and opens its group chat (refused e.g. in jail). Online the
    // server calls it (the invitees accept or decline) and its window opens from the snapshot.
    startSitdown: (members: Player[], crewOnly?: boolean) => Promise<ActionResult>;
    // The player stats modal (any player, me included): from a player's ⋯ menu or an avatar in a chat.
    openPlayerStats: (playerId: string) => void;
};

export const UiActionsContext = createContext<UiActions | null>(null);

export function useUiActions(): UiActions {
    const context = useContext(UiActionsContext);
    if (!context) throw new Error("useUiActions must be used inside <UiActionsContext.Provider> (App)");
    return context;
}
