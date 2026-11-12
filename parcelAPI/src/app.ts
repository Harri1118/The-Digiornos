import { Worker } from "node:worker_threads";
import { Database } from "bun:sqlite";
import { rebuildReason } from "./prepareDB/preparedb";
import { propertyRoutes } from "./api/properties/api";
import { checkSource, Health, logSourceReport } from "./health";

// What the build worker (buildWorker.ts) posts: each step as it starts, then done or an error.
export type BuildMessage = { phase: string } | { done: true } | { error: string };

const BUILD_WORKER = new URL("./buildWorker.ts", import.meta.url);

// Runs a build worker; resolves when it posts done, rejects on an error or if it exits first.
export function buildInWorker(script: URL, workerData: unknown, onPhase: (phase: string) => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(script, { workerData });
    let settled = false;
    const finish = (error?: Error) => {
      if (settled) return;
      settled = true;
      if (error) reject(error);
      else resolve();
    };
    worker.on("message", (m: BuildMessage) => {
      if ("phase" in m) onPhase(m.phase);
      else if ("done" in m) finish();
      else finish(new Error(m.error));
    });
    worker.on("error", (error) => finish(error instanceof Error ? error : new Error(String(error))));
    worker.on("exit", (code) => finish(new Error(`the build worker stopped (exit code ${code}) before finishing`)));
  });
}

export interface AppOptions {
  dbPath: string;
  port: number;
  zipLink: string | undefined;
  csvLink: string | undefined;
  csvVariable: string; // the variable csvLink came from, for the source report
  // Builds the database at dbPath (default: buildWorker.ts in a Worker); tests pass a stub.
  build?: (onPhase: (phase: string) => void) => Promise<void>;
}

// Starts the server and, in the background, gets the database ready. /health answers right away, so the
// deploy can be watched while the database is built; the API routes are added once it's ready. Railway's
// health check (railway.json) passes only then, so a failed build never replaces a working deployment.
// `ready` settles when the API is served or the start failed (then /health says why).
export function startApp(options: AppOptions) {
  const { dbPath, zipLink, csvLink } = options;
  const build = options.build ?? ((onPhase) => buildInWorker(BUILD_WORKER, { dbPath, zipLink, csvLink }, onPhase));
  const health = new Health(dbPath);
  const server = Bun.serve({
    port: options.port,
    // "::" = every interface, IPv6 and IPv4: Railway's private network (the backend calling
    // http://<service>.railway.internal) is IPv6-only in older environments.
    hostname: "::",
    routes: { "/health": () => health.response() },
    fetch: () => Response.json({ error: "The parcel database isn't ready yet: see /health" }, { status: 503 }),
  });
  console.log(`Parcel API listening on ${server.url} (GET /health for status)`);

  const ready = (async () => {
    // Check the source links (and that the S3 bucket has the files) and log the result.
    health.sources = await Promise.all([checkSource("ZIP_LINK", zipLink), checkSource(options.csvVariable, csvLink)]);
    logSourceReport(health.sources);
    try {
      // Build the database when there is none, or when it's from an older schema: on Railway it lives on a
      // persistent volume, so a deploy that changes the table finds the previous deploy's database there.
      // The build runs in a worker and only replaces the file at dbPath once it's complete (setupDb.ts);
      // until then nothing here opens dbPath.
      const reason = rebuildReason(dbPath);
      if (reason) {
        console.log(`[db] Building ${dbPath}: ${reason}`);
        const broken = health.sources.filter((s) => !s.ok);
        if (broken.length) throw new Error(`can't build the database (${reason}): ${broken.map((s) => `${s.variable} ${s.detail}`).join("; ")}`);
        health.building(reason);
        const started = performance.now();
        await build((phase) => {
          console.log(`[db] Build phase: ${phase}`);
          health.setPhase(phase);
        });
        console.log(`[db] Database built in ${((performance.now() - started) / 1000).toFixed(0)} s`);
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
  })();

  return { server, health, ready };
}
