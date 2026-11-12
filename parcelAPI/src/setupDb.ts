import { checkIfLinkIsCsv } from "./helpers";
import { downloadCsv } from "./injest/CSV";
import { prepare } from "./injest/injest";
import { dirname, join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { copyFile, mkdir, mkdtemp, open, rename, rm } from "node:fs/promises";
import { downloadZip, extractCSVLocations, extractZIPLocations } from "./injest/ZIP";
import { constructRows, constructRowsRawCSV } from "./parse/parse";
import { prepareDb, rebuildReason } from "./prepareDB/preparedb";
import { Database } from "bun:sqlite";

// Where the source files are downloaded to: DATA_DIR, or parcelAPI/data/ (resolved from this file, so it
// doesn't depend on where the process starts). Links may be https://, file:// or s3://bucket/key
// (Bun's fetch reads S3_ACCESS_KEY_ID / S3_SECRET_ACCESS_KEY / S3_ENDPOINT / S3_REGION for s3://).
const dataDir = process.env.DATA_DIR ?? resolve(import.meta.dir, "../data");
const locations_path_zip = resolve(dataDir, "locations.zip");
const prices_path_zip = resolve(dataDir, "prices.csv.zip");
const prices_path_csv = resolve(dataDir, "prices.csv");

const args = process.argv.slice(1);

const seconds = (since: number) => `${((performance.now() - since) / 1000).toFixed(0)} s`;

// Builds the database and installs it at `dbPath`. Runs in the build worker (buildWorker.ts), off the
// server's thread. The database is built on local disk (os.tmpdir()), not at `dbPath`: on Railway that's a
// network volume, where the build's random reads are slow. `onPhase` is told each step as it starts.
export async function setupDb(dbPath: string, ZipLink: string, csvLink: string, onPhase: (phase: string) => void = () => {}): Promise<void>{
const started = performance.now();

// Step 1: Download ZIP
// Call a download method which fetches + downloads the ZIP into data.
onPhase("downloading the parcel ZIP");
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
onPhase("downloading the prices CSV");
await prepare(csvLink, csv_path);

// Step 3: Prepare the Database, clear tmp and make a new one. define DDL
// Built in a fresh local directory, removed at the end whatever happens.
const workDir = await mkdtemp(join(tmpdir(), "parcel-db-"));
try {
const localPath = join(workDir, "locations.sqlite");
await prepareDb(localPath);

// Step 4. Make method which takes in filepaths for both ZIP and CSV. Parse
// ZIP first, create entries. Then parse CSV and match the entries to the DB entries & update.
if(isCsv){
    await constructRowsRawCSV(localPath, locations_path_zip, prices_path_csv, onPhase);
} else{
    await constructRows(localPath, locations_path_zip, prices_path_zip, onPhase);
}

// Step 5. Compact it (the fill step's dropped index leaves ~40 MB of free pages), then put it at dbPath.
onPhase("compacting");
const db = new Database(localPath);
try { db.run("VACUUM"); } finally { db.close(); }
onPhase("copying the database to its place");
await installDb(localPath, dbPath);
} finally {
    await rm(workDir, { recursive: true, force: true });
}
 console.log(`SQlite complete! Built and installed ${dbPath} in ${seconds(started)}.`);
}

// Replaces the database at `dbPath` with the finished one at `builtPath`, atomically: it's copied next to
// it as <dbPath>.tmp (same file system), flushed to disk, checked, then renamed over `dbPath`. Until the
// rename, `dbPath` is the old database (or none); if anything fails, the .tmp is removed and it stays so.
export async function installDb(builtPath: string, dbPath: string): Promise<void>{
    const tmpPath = `${dbPath}.tmp`;
    // Left by a build that was killed: a half-copied .tmp, or an older deploy's half-built one and its journal.
    const removeTmp = () => Promise.all(["", "-journal", "-wal", "-shm"].map((suffix) => rm(tmpPath + suffix, { force: true })));
    const started = performance.now();
    try {
        await mkdir(dirname(dbPath), { recursive: true });
        await removeTmp();
        await copyFile(builtPath, tmpPath);
        const file = await open(tmpPath, "r+");
        try { await file.sync(); } finally { await file.close(); }
        const problem = rebuildReason(tmpPath);
        if (problem) throw new Error(`the copied database can't be used: ${problem}`);
        await rename(tmpPath, dbPath);
    } catch (error) {
        await removeTmp();
        throw new Error(`installing the database at ${dbPath} failed, kept what was there: ${error instanceof Error ? error.message : String(error)}`);
    }
    console.log(`[db] Installed ${dbPath} in ${seconds(started)}`);
}
