// Nicknames the characters are known by, for matching typed names only (chat commands): "/dm tony"
// finds Anthony Soprano. Lists and suggestions always show the display name, and picking a suggestion
// inserts it. Keyed by the display name (BOT_CHARACTERS in player.ts); kept short and unambiguous
// where possible (a nickname shared by two characters, like "Carmine", is left out).
export const NICKNAMES: Readonly<Record<string, readonly string[]>> = {
    "Anthony Soprano": ["Tony", "Tony Soprano", "T"],
    "A.J. Soprano": ["AJ", "Anthony Jr.", "Anthony Soprano Jr."],
    "Junior Soprano": ["Uncle Junior", "Corrado", "Corrado Soprano"],
    "Christopher Moltisanti": ["Chris", "Christopher", "Chrissy"],
    "Paulie Walnuts": ["Paulie", "Paul Gualtieri"],
    "Silvio Dante": ["Sil", "Silvio"],
    "Bobby Baccalieri": ["Bobby", "Bacala", "Bobby Bacala"],
    "Phil Leotardo": ["Phil", "Philly"],
    "Vito Spatafore": ["Vito"],
    "Ralph Cifaretto": ["Ralphie", "Ralph"],
    "Johnny Sack": ["Johnny", "John Sacrimoni", "Johnny Sacrimoni"],
    "Richie Aprile": ["Richie"],
    "Carmine Lupertazzi Jr.": ["Little Carmine"],
    "Hesh Rabkin": ["Hesh", "Herman Rabkin"],
    "Feech La Manna": ["Feech"],
    "Furio Giunta": ["Furio"],
    "Adriana La Cerva": ["Adriana", "Ade"],
    "Artie Bucco": ["Artie"],
    "Charmaine Bucco": ["Charmaine"],
    "Livia Soprano": ["Livia", "Ma"],
    "Carmela Soprano": ["Carmela"],
    "Meadow Soprano": ["Meadow"],
    "Dr. Jennifer Melfi": ["Melfi", "Dr. Melfi", "Jennifer", "Jennifer Melfi"],
    'Salvatore "Big Pussy" Bonpensiero': ["Big Pussy", "Pussy", "Sal", "Salvatore Bonpensiero", "Sal Bonpensiero"],
    "Tony Blundetto": ["Tony B", "Tony B."],
    "Patsy Parisi": ["Patsy"],
    "Massive Genius": ["Massive"],
    "Noah Tannenbaum": ["Noah"],
    "Sungyon Kim": ["Sungyon"],
    "Annalisa Zucca": ["Annalisa"],
    "Jackie Aprile Sr.": [],
    "Jackie Aprile Jr.": ["Jackie Jr."],
    "Carmine Lupertazzi Sr.": [],
};

export const nicknamesOf = (name: string): readonly string[] => NICKNAMES[name] ?? [];
