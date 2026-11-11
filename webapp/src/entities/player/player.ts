export enum PLAYER_STATUS{
    ACTIVE = "Active",
    DISCONNECTED = "Disconnected",
    WON = "Won",
    DEFEATED = "Defeated",
    // Too many foreclosures: can only buy, invest and sell for the rest of the game (see game/rules.ts).
    JAILED = "Jailed",
}

export enum ROLE{
    CAPO = "Capo",
    CONSIGLIERE = "Consigliere",
    MADE = "Made Man",
}
export type Player = {
    id: string, // stable player id; the backend will issue these
    name: string,
    balance: number,
    role: ROLE,
    status: PLAYER_STATUS,
    foreclosures: number, // properties the bank has seized from this player
    icon?: string, // humans: their profile icon id (data/profileIcons.ts); bots show their picture instead
}

export function defaultPlayer(): Player{
    let p: Player = {
      id: "player-0",
      name: "Antonio Alto",
      balance: 100000,
      role: ROLE.CAPO,
      status: PLAYER_STATUS.ACTIVE,
      foreclosures: 0,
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
    // Their properties are assigned in loadProperties() (property.ts).
    return OTHER_PLAYER_NAMES.map((name, i) => ({
        id: `player-${i + 1}`,
        name,
        balance: 100000,
        role: ROLE.MADE,
        status: PLAYER_STATUS.ACTIVE,
        foreclosures: 0,
    }));
}