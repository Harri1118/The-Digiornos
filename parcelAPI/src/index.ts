import { checkIfLinkIsCsv } from "./helpers";
import { downloadCsv } from "./injest/CSV";
import { downloadZip } from "./injest/ZIP";
import { prepareDb } from "./prepareDB/preparedb";
import { resolve } from "node:path";
import { startApp } from "./app";
//Parcels - ZIP file: MapPLUTO 26v2 shapefile (NYC Department of City Planning)
const AddressZIPLink = process.env.ZIP_LINK;
// Property Valuation and Assessment Data Tax Classes 1,2,3,4", NYC Department of Finance
const TaxAddressLink = process.env.CSV_ZIP_LINK ?? process.env.CSV_RAW_LINK;

// The database is built once (in a worker, see app.ts) and then reused, so keep it on persistent storage: on
// Railway, a volume (e.g. DB_PATH=/data/locations.sqlite with the volume mounted at /data). Default: parcelAPI/db/.
const dbPath = process.env.DB_PATH ?? resolve(import.meta.dir, "../db/locations.sqlite");

startApp({
  dbPath,
  port: Number(process.env.PORT) || 4000,
  zipLink: AddressZIPLink,
  csvLink: TaxAddressLink,
  csvVariable: process.env.CSV_ZIP_LINK ? "CSV_ZIP_LINK" : "CSV_RAW_LINK",
});
