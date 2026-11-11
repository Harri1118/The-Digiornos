import { sampleAddresses, selectTen } from "@/data/sampleAddresses";
import type { Property } from "../property/property";

export enum PLAYER_STATUS{
    ACTIVE = "Active",
    DISCONNECTED = "Disconnected",
    WON = "Won",
    DEFEATED = "Defeated"
}

export enum ROLE{
    CAPO = "Capo",
    CONSIGLIERE = "Consigliere",
    MADE = "Made Man",
}
export type Player = {
    name: string,
    balance: number,
    role: ROLE,
    status: PLAYER_STATUS,
    properties: Property[],
}

export function defaultPlayer(): Player{
    let p: Player = {
      name: "Antonio Alto",
      balance: 100000,
      role: ROLE.CAPO,
      status: PLAYER_STATUS.ACTIVE,
      properties: selectTen(sampleAddresses)
    }
    return p
}

const OTHER_PLAYER_NAMES = [
    "Tony Soprano",
    "Feech La Manna",
    "Christopher Moltisanti",
    "Paulie Walnuts",
    "Silvio Dante",
    "Junior Soprano",
    "Bobby Baccalieri",
    "Phil Leotardo",
];

export function loadOtherPlayers(): Player[]{
    // Skip whatever defaultPlayer() owns so no property has two owners.
    const owned = new Set(defaultPlayer().properties.map((p) => p.id));
    const unowned = selectTen(sampleAddresses.filter((a) => !owned.has(a.id)));
    return OTHER_PLAYER_NAMES.map((name, i) => ({
        name,
        balance: 100000,
        role: ROLE.MADE,
        status: PLAYER_STATUS.ACTIVE,
        properties: unowned.slice(i, i + 1),
    }));
}