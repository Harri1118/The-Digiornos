import adrianaLaCerva from "@/assets/players/adriana-la-cerva.jpg";
import ajSoprano from "@/assets/players/aj-soprano.jpg";
import annalisaZucca from "@/assets/players/annalisa-zucca.jpg";
import artieBucco from "@/assets/players/artie-bucco.jpg";
import bigPussyBonpensiero from "@/assets/players/big-pussy-bonpensiero.jpg";
import bobbyBaccalieri from "@/assets/players/bobby-baccalieri.jpg";
import carmelaSoprano from "@/assets/players/carmela-soprano.jpg";
import carmineLupertazziJr from "@/assets/players/carmine-lupertazzi-jr.jpg";
import carmineLupertazziSr from "@/assets/players/carmine-lupertazzi-sr.jpg";
import charmaineBucco from "@/assets/players/charmaine-bucco.jpg";
import christopherMoltisanti from "@/assets/players/christopher-moltisanti.jpg";
import feechLaManna from "@/assets/players/feech-la-manna.jpg";
import furioGiunta from "@/assets/players/furio-giunta.jpg";
import heshRabkin from "@/assets/players/hesh-rabkin.jpg";
import jackieAprileJr from "@/assets/players/jackie-aprile-jr.jpg";
import jackieAprileSr from "@/assets/players/jackie-aprile-sr.jpg";
import jenniferMelfi from "@/assets/players/jennifer-melfi.jpg";
import johnnySack from "@/assets/players/johnny-sack.jpg";
import juniorSoprano from "@/assets/players/junior-soprano.jpg";
import liviaSoprano from "@/assets/players/livia-soprano.jpg";
import massiveGenius from "@/assets/players/massive-genius.jpg";
import meadowSoprano from "@/assets/players/meadow-soprano.jpg";
import noahTannenbaum from "@/assets/players/noah-tannenbaum.jpg";
import patsyParisi from "@/assets/players/patsy-parisi.jpg";
import paulieWalnuts from "@/assets/players/paulie-walnuts.jpg";
import philLeotardo from "@/assets/players/phil-leotardo.jpg";
import ralphCifaretto from "@/assets/players/ralph-cifaretto.jpg";
import richieAprile from "@/assets/players/richie-aprile.jpg";
import silvioDante from "@/assets/players/silvio-dante.jpg";
import sungyonKim from "@/assets/players/sungyon-kim.jpg";
import tonyBlundetto from "@/assets/players/tony-blundetto.jpg";
import tonySoprano from "@/assets/players/tony-soprano.jpg";
import vitoSpatafore from "@/assets/players/vito-spatafore.jpg";

// Profile pictures by player id (Player.id); players without one show their initials.
// To add one: save the image in src/assets/players/, import it here, and add `"<player id>": image`.
// Images you add are committed and served with the site, so only use ones you have the right to use.
export const PLAYER_AVATARS: Partial<Record<string, string>> = {
  "player-1": tonySoprano, // Anthony Soprano
  "player-2": feechLaManna, // Feech La Manna
  "player-3": christopherMoltisanti, // Christopher Moltisanti
  "player-4": paulieWalnuts, // Paulie Walnuts
  "player-5": silvioDante, // Silvio Dante
  "player-6": juniorSoprano, // Junior Soprano
  "player-7": bobbyBaccalieri, // Bobby Baccalieri
  "player-8": philLeotardo, // Phil Leotardo
  "player-9": vitoSpatafore, // Vito Spatafore
  "player-10": ralphCifaretto, // Ralph Cifaretto
  "player-11": johnnySack, // Johnny Sack
  "player-12": richieAprile, // Richie Aprile
  "player-13": carmineLupertazziSr, // Carmine Lupertazzi Sr.
  "player-14": sungyonKim, // Sungyon Kim
  "player-15": massiveGenius, // Massive Genius
  "player-16": noahTannenbaum, // Noah Tannenbaum
  "player-17": furioGiunta, // Furio Giunta
  "player-18": annalisaZucca, // Annalisa Zucca
  "player-19": adrianaLaCerva, // Adriana La Cerva
  "player-20": artieBucco, // Artie Bucco
  "player-21": liviaSoprano, // Livia Soprano
  "player-22": carmelaSoprano, // Carmela Soprano
  "player-23": jackieAprileSr, // Jackie Aprile Sr.
  "player-24": jackieAprileJr, // Jackie Aprile Jr.
  "player-25": ajSoprano, // A.J. Soprano
  "player-26": charmaineBucco, // Charmaine Bucco
  "player-27": heshRabkin, // Hesh Rabkin
  "player-28": carmineLupertazziJr, // Carmine Lupertazzi Jr.
  "player-29": meadowSoprano, // Meadow Soprano
  "player-30": jenniferMelfi, // Dr. Jennifer Melfi
  "player-31": bigPussyBonpensiero, // Salvatore "Big Pussy" Bonpensiero
  "player-32": tonyBlundetto, // Tony Blundetto
  "player-33": patsyParisi, // Patsy Parisi
};

// The same pictures by profile id (the backend's character / profile id, e.g. "tony-soprano"; the
// ids are BOT_CHARACTERS' profileId in player.ts, not always derivable from the name), for
// online games, where bots are AI agents playing a profile and player ids are the server's.
export const PROFILE_PICTURES: Partial<Record<string, string>> = {
  "tony-soprano": tonySoprano,
  "feech-la-manna": feechLaManna,
  "christopher-moltisanti": christopherMoltisanti,
  "paulie-walnuts": paulieWalnuts,
  "silvio-dante": silvioDante,
  "junior-soprano": juniorSoprano,
  "bobby-baccalieri": bobbyBaccalieri,
  "phil-leotardo": philLeotardo,
  "vito-spatafore": vitoSpatafore,
  "ralph-cifaretto": ralphCifaretto,
  "johnny-sack": johnnySack,
  "richie-aprile": richieAprile,
  "carmine-lupertazzi-sr": carmineLupertazziSr,
  "sungyon-kim": sungyonKim,
  "massive-genius": massiveGenius,
  "noah-tannenbaum": noahTannenbaum,
  "furio-giunta": furioGiunta,
  "annalisa-zucca": annalisaZucca,
  "adriana-la-cerva": adrianaLaCerva,
  "artie-bucco": artieBucco,
  "livia-soprano": liviaSoprano,
  "carmela-soprano": carmelaSoprano,
  "jackie-aprile-sr": jackieAprileSr,
  "jackie-aprile-jr": jackieAprileJr,
  "aj-soprano": ajSoprano,
  "charmaine-bucco": charmaineBucco,
  "hesh-rabkin": heshRabkin,
  "carmine-lupertazzi-jr": carmineLupertazziJr,
  "meadow-soprano": meadowSoprano,
  "jennifer-melfi": jenniferMelfi,
  "big-pussy-bonpensiero": bigPussyBonpensiero,
  "tony-blundetto": tonyBlundetto,
  "patsy-parisi": patsyParisi,
};
