import { checkIfLinkIsCsv } from "./helpers";
import { downloadCsv } from "./injest/CSV";
import { downloadZip } from "./injest/ZIP";
import { prepareDb } from "./prepareDB/preparedb";
import * as fs from "fs";
import { resolve } from "node:path";
import { setupDb } from "./setupDb";
//Parcels - ZIP file: MapPLUTO 26v2 shapefile (NYC Department of City Planning)
const AddressZIPLink = process.env.ZIP_LINK;
// Property Valuation and Assessment Data Tax Classes 1,2,3,4", NYC Department of Finance
const TaxAddressLink = process.env.CSV_ZIP_LINK ?? process.env.CSV_RAW_LINK;

// Resolved from this file (src/), so it is datacollection/db/ wherever the process starts.
const dbPath = resolve(import.meta.dir, "../db/locations.sqlite");

console.log("Address link: " + AddressZIPLink + "\n");
console.log("------------------------------------------");
console.log("Tax address link: " + TaxAddressLink + "\n");

if (!fs.existsSync(dbPath)) {
  console.log("No db detected, begin initialization script...");

  if (AddressZIPLink === undefined) {
    throw new Error("HTTPS Address for parcel data is needed!");
  }

  if (TaxAddressLink === undefined) {
    throw new Error("HTTPS Address for pricing data is needed!");
  }
  // Setup DB Script
  await setupDb(dbPath, AddressZIPLink, TaxAddressLink);
} else {
  console.log("Db already present.");
}

// Step 7. Construct API to call it.
