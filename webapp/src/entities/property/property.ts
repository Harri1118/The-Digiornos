import { sampleAddresses, type SampleAddress } from "@/data/sampleAddresses";
import type { Player } from "../player/player";

export enum HEALTH {
  INTACT = "Intact",
  ENHANCED = "Enhanced",
  DISREPAIR = "Disrepear",
}
export type Property = {
  id: number,
  address: string;
  rawObj: SampleAddress;
  owned_by: Player | null;
  worth: number;
  status_health: HEALTH;
};

function mapToProperty(a: SampleAddress): Property {
  return {
    id: a.id,
    address: a.address,
    rawObj: a,
    owned_by: null,
    worth: 24000,
    status_health: HEALTH.INTACT,
  };
}

export function loadProperties(): Property[] {
  return sampleAddresses.map(mapToProperty);
}
