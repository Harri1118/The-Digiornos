import bobbyBaccalieri from "@/assets/players/bobby-baccalieri.jpg";
import christopherMoltisanti from "@/assets/players/christopher-moltisanti.jpg";
import feechLaManna from "@/assets/players/feech-la-manna.jpg";
import juniorSoprano from "@/assets/players/junior-soprano.jpg";
import paulieWalnuts from "@/assets/players/paulie-walnuts.jpg";
import philLeotardo from "@/assets/players/phil-leotardo.jpg";
import silvioDante from "@/assets/players/silvio-dante.jpg";
import tonySoprano from "@/assets/players/tony-soprano.jpg";

// Profile pictures by player id (Player.id); players without one show their initials.
// To add one: save the image in src/assets/players/, import it here, and add `"<player id>": image`.
// Images you add are committed and served with the site, so only use ones you have the right to use.
export const PLAYER_AVATARS: Partial<Record<string, string>> = {
  "player-1": tonySoprano, // Tony Soprano
  "player-2": feechLaManna, // Feech La Manna
  "player-3": christopherMoltisanti, // Christopher Moltisanti
  "player-4": paulieWalnuts, // Paulie Walnuts
  "player-5": silvioDante, // Silvio Dante
  "player-6": juniorSoprano, // Junior Soprano
  "player-7": bobbyBaccalieri, // Bobby Baccalieri
  "player-8": philLeotardo, // Phil Leotardo
};
