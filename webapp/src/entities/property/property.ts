import { sampleAddresses, type SampleAddress } from "@/data/sampleAddresses";
import { defaultPlayer, loadOtherPlayers } from "../player/player";

export enum HEALTH {
  INTACT = "Intact",
  ENHANCED = "Enhanced",
  DISREPAIR = "Disrepear",
}
export type Property = {
  id: number,
  address: string;
  rawObj: SampleAddress;
  owned_by: string | null; // owner's player id (Player.id); null = unowned
  worth: number;
  status_health: HEALTH;
};

// Sample entries until the backend sends them: every address, with the first ten on the map owned
// by the default player and the next eight by one other player each.
export function loadProperties(): Property[] {
  const owners = [...Array<string>(10).fill(defaultPlayer().id), ...loadOtherPlayers().map((p) => p.id)];
  let mapped = 0;
  return sampleAddresses.map((a) => ({
    id: a.id,
    address: a.address,
    rawObj: a,
    owned_by: a.location != null ? owners[mapped++] ?? null : null,
    worth: 24500,
    status_health: HEALTH.INTACT,
  }));
}
