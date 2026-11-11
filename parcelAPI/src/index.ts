import { checkIfLinkIsCsv } from "./helpers";
import { downloadCsv } from "./injest/CSV";
import { downloadZip } from "./injest/ZIP";
import { prepareDb, rebuildReason } from "./prepareDB/preparedb";
import * as fs from "fs";
import { resolve } from "node:path";
import { setupDb } from "./setupDb";
import { Database } from "bun:sqlite";
import { propertyRoutes } from "./api/properties/api";
import { checkSource, Health, logSourceReport } from "./health";
//Parcels - ZIP file: MapPLUTO 26v2 shapefile (NYC Department of City Planning)
const AddressZIPLink = process.env.ZIP_LINK;
// Property Valuation and Assessment Data Tax Classes 1,2,3,4", NYC Department of Finance
const TaxAddressLink = process.env.CSV_ZIP_LINK ?? process.env.CSV_RAW_LINK;

// The database is built once (below) and then reused, so keep it on persistent storage: on Railway, a
// volume (e.g. DB_PATH=/data/locations.sqlite with the volume mounted at /data). Default: parcelAPI/db/.
const dbPath = process.env.DB_PATH ?? resolve(import.meta.dir, "../db/locations.sqlite");

// Serve /health right away, so the deploy can be watched while the database is built; the API routes are
// added once it's ready. Railway's health check (railway.json) passes only then, so a failed build never
// replaces a working deployment.
const health = new Health(dbPath);
const server = Bun.serve({
  port: Number(process.env.PORT) || 4000,
  // "::" = every interface, IPv6 and IPv4: Railway's private network (the backend calling
  // http://<service>.railway.internal) is IPv6-only in older environments.
  hostname: "::",
  routes: { "/health": () => health.response() },
  fetch: () => Response.json({ error: "The parcel database isn't ready yet: see /health" }, { status: 503 }),
});
console.log(`Parcel API listening on ${server.url} (GET /health for status)`);

// Check the source links (and that the S3 bucket has the files) and log the result.
health.sources = await Promise.all([checkSource("ZIP_LINK", AddressZIPLink), checkSource(process.env.CSV_ZIP_LINK ? "CSV_ZIP_LINK" : "CSV_RAW_LINK", TaxAddressLink)]);
logSourceReport(health.sources);

try {
  // Build the database when there is none, or when it's from an older schema: on Railway it lives on a
  // persistent volume, so a deploy that changes the table finds the previous deploy's database there.
  const reason = rebuildReason(dbPath);
  if (reason) {
    console.log(`[db] Building ${dbPath}: ${reason}`);
    const broken = health.sources.filter((s) => !s.ok);
    if (broken.length) throw new Error(`can't build the database (${reason}): ${broken.map((s) => `${s.variable} ${s.detail}`).join("; ")}`);
    health.building(reason);
    if (fs.existsSync(dbPath)) {
      // This code can't serve it, and the volume may not hold two databases while the new one is built.
      console.log(`[db] Deleting the outdated database before rebuilding`);
      fs.rmSync(dbPath, { force: true });
    }
    await setupDb(dbPath, AddressZIPLink!, TaxAddressLink!);
  } else {
    console.log(`[db] Using ${dbPath} (current schema)`);
  }

  // Step 7. Serve the API (read-only: the database is built once, above).
  const db = new Database(dbPath, { readonly: true });
  const parcels = (db.query("SELECT COUNT(*) AS n FROM properties").get() as { n: number }).n;
  server.reload({
    routes: { "/health": () => health.response(), ...propertyRoutes(db) },
    fetch: () => Response.json({ error: "Not found" }, { status: 404 }),
  });
  health.ready(parcels);
  console.log(`Parcel API ready: ${parcels.toLocaleString()} parcels`);
} catch (error) {
  // Stay up so /health can say what went wrong (and the health check keeps the previous deployment live).
  health.fail(error instanceof Error ? error.message : String(error));
}
