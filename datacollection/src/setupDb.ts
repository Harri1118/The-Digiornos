import { checkIfLinkIsCsv } from "./helpers";
import { downloadCsv } from "./injest/CSV";
import { prepare } from "./injest/injest";
import { resolve } from "node:path";
import { rename } from "node:fs/promises";
import { downloadZip, extractCSVLocations, extractZIPLocations } from "./injest/ZIP";
import { constructRows, constructRowsRawCSV } from "./parse/parse";
import { prepareDb } from "./prepareDB/preparedb";

// Resolved from this file (src/), so downloads land in datacollection/data/ wherever the process starts.
const locations_path_zip = resolve(import.meta.dir, "../data/locations.zip");
const prices_path_zip = resolve(import.meta.dir, "../data/prices.csv.zip");
const prices_path_csv = resolve(import.meta.dir, "../data/prices.csv");

const args = process.argv.slice(1);

export async function setupDb(dbPath: string, ZipLink: string, csvLink: string): Promise<void>{

// Step 1: Download ZIP
// Call a download method which fetches + downloads the ZIP into data.
await prepare(ZipLink, locations_path_zip);


// Step 2: Download TaxAddressLink csv
// Call a download method which fetches + downloads the CSV file into data
let isCsv = checkIfLinkIsCsv(csvLink);
let csv_path = "";
if(isCsv){
    csv_path = prices_path_csv;
} else{
    csv_path = prices_path_zip;
}
await prepare(csvLink, csv_path);

// Step 3: Prepare the Database, clear tmp and make a new one. define DDL
// Built as <dbPath>.tmp and renamed at the end, so a half-built database is never mistaken for a finished one.
const tmpPath = `${dbPath}.tmp`;
await prepareDb(tmpPath);

// Step 4. Make method which takes in filepaths for both ZIP and CSV. Parse
// ZIP first, create entries. Then parse CSV and match the entries to the DB entries & update.
if(isCsv){
    await constructRowsRawCSV(tmpPath, locations_path_zip, prices_path_csv);
} else{
    await constructRows(tmpPath, locations_path_zip, prices_path_zip);
}
await rename(tmpPath, dbPath);
 console.log("SQlite complete!");
}