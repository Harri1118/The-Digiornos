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
    character?: string, // online bots (AI agents): the profile they play, e.g. "tony-soprano" (its picture)
    isAgent?: boolean, // online: an AI agent (MCP) playing a character; shown with an "AI" badge
    isBot?: boolean, // online: a built-in bot the server plays (no LLM); shown with a "Bot" badge
    out?: "flipped" | "debt", // online: left the game (flipped, or too long in debt); their properties went back on the market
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

// The bot characters, in roster order (dev-game player ids player-1, player-2, …). `profileId` is the
// server's profile id (online games: the character an AI agent plays, and its picture); give it
// explicitly, it isn't always derivable from the name (e.g. "Dr. Jennifer Melfi" → "jennifer-melfi").
export const BOT_CHARACTERS: { name: string; profileId: string }[] = [
    { name: "Anthony Soprano", profileId: "tony-soprano" },
    { name: "Feech La Manna", profileId: "feech-la-manna" },
    { name: "Christopher Moltisanti", profileId: "christopher-moltisanti" },
    { name: "Paulie Walnuts", profileId: "paulie-walnuts" },
    { name: "Silvio Dante", profileId: "silvio-dante" },
    { name: "Junior Soprano", profileId: "junior-soprano" },
    { name: "Bobby Baccalieri", profileId: "bobby-baccalieri" },
    { name: "Phil Leotardo", profileId: "phil-leotardo" },
    { name: "Vito Spatafore", profileId: "vito-spatafore" },
    { name: "Ralph Cifaretto", profileId: "ralph-cifaretto" },
    { name: "Johnny Sack", profileId: "johnny-sack" },
    { name: "Richie Aprile", profileId: "richie-aprile" },
    { name: "Carmine Lupertazzi Sr.", profileId: "carmine-lupertazzi-sr" },
    { name: "Sungyon Kim", profileId: "sungyon-kim" },
    { name: "Massive Genius", profileId: "massive-genius" },
    { name: "Noah Tannenbaum", profileId: "noah-tannenbaum" },
    { name: "Furio Giunta", profileId: "furio-giunta" },
    { name: "Annalisa Zucca", profileId: "annalisa-zucca" },
    { name: "Adriana La Cerva", profileId: "adriana-la-cerva" },
    { name: "Artie Bucco", profileId: "artie-bucco" },
    { name: "Livia Soprano", profileId: "livia-soprano" },
    { name: "Carmela Soprano", profileId: "carmela-soprano" },
    { name: "Jackie Aprile Sr.", profileId: "jackie-aprile-sr" },
    { name: "Jackie Aprile Jr.", profileId: "jackie-aprile-jr" },
    { name: "A.J. Soprano", profileId: "aj-soprano" },
    { name: "Charmaine Bucco", profileId: "charmaine-bucco" },
    { name: "Hesh Rabkin", profileId: "hesh-rabkin" },
    { name: "Carmine Lupertazzi Jr.", profileId: "carmine-lupertazzi-jr" },
    { name: "Meadow Soprano", profileId: "meadow-soprano" },
    { name: "Dr. Jennifer Melfi", profileId: "jennifer-melfi" },
    { name: 'Salvatore "Big Pussy" Bonpensiero', profileId: "big-pussy-bonpensiero" },
    { name: "Tony Blundetto", profileId: "tony-blundetto" },
    { name: "Patsy Parisi", profileId: "patsy-parisi" },
];

export function loadOtherPlayers(): Player[]{
    // Their properties are assigned in loadProperties() (property.ts).
    return BOT_CHARACTERS.map(({ name }, i) => ({
        id: `player-${i + 1}`,
        name,
        balance: 100000,
        role: ROLE.MADE,
        status: PLAYER_STATUS.ACTIVE,
        foreclosures: 0,
    }));
}