import { HEALTH, type Property } from "@/entities/property/property";
import data from "./sampleAddresses.json";

export type SampleAddress = (typeof data)[number];

export const sampleAddresses: SampleAddress[] = data;

// Human-readable names for each `category` value in the JSON.
export const CATEGORY_LABELS: Record<string, string> = {
  "empty-or-unparseable": "Empty or unparseable",
  "full-state-name": "Full state name",
  "highway-or-route": "Highway or route",
  "hyphenated-house-number": "Hyphenated house number",
  "intersection-or-landmark": "Intersection or landmark",
  "malformed": "Malformed",
  "missing-locality": "Missing locality",
  "other": "Other",
  "po-box": "PO box",
  "simple-one-line": "Simple one-line",
  "street-only": "Street only",
  "unit-or-suite": "Unit or suite",
  "zip-plus-4": "ZIP+4",
};

export function selectTen(arr: SampleAddress[]): Property[]{
  let i = 0;
  let fin: Property[] = [];
  arr.forEach( (element) => {
    if(i < 10 && element.location != null){
      let newProp: Property = {
        id: element.id,
        address: element.address,
        rawObj: element,
        owned_by: null,
        worth: 24500,
        status_health: HEALTH.INTACT
      };
      fin.push(newProp);
      i++;
    }
    
  }
  );
  return fin;
}