import { S3Client } from "bun";

// Start-up checks and the /health endpoint. The server answers /health from the first second, while the
// database is still being built, so a deploy can be watched (and Railway's health check only passes once
// the API is really ready).

export type SourceCheck = { variable: string; link: string | null; ok: boolean; detail: string };

const mb = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`;
const env = (...names: string[]) => names.map((n) => process.env[n]).find((v) => v !== undefined && v !== "");

// What Bun's S3 client will use (it reads S3_* and falls back to AWS_*). Secrets are reported as set/missing only.
export function s3Settings() {
  return {
    endpoint: env("S3_ENDPOINT", "AWS_ENDPOINT") ?? "(AWS default)",
    region: env("S3_REGION", "AWS_REGION") ?? "(default)",
    accessKeyId: env("S3_ACCESS_KEY_ID", "AWS_ACCESS_KEY_ID") ? "set" : "missing",
    secretAccessKey: env("S3_SECRET_ACCESS_KEY", "AWS_SECRET_ACCESS_KEY") ? "set" : "missing",
  };
}

// Checks one source-link variable: that it's a usable link and, for s3:// links, that the bucket has the file.
export async function checkSource(variable: string, raw: string | undefined): Promise<SourceCheck> {
  const fail = (detail: string, link: string | null = raw ?? null): SourceCheck => ({ variable, link, ok: false, detail });
  if (!raw || !raw.trim()) return fail("not set", null);
  const link = raw.trim();
  // The usual paste mistake: "ZIP_LINK=s3://..." as the value.
  const prefix = link.match(/^([A-Za-z_][A-Za-z0-9_]*)=/);
  if (prefix) return fail(`the value starts with "${prefix[1]}=": set the value to just the link (s3://… or https://…)`);

  let url: URL;
  try {
    url = new URL(link);
  } catch {
    return fail("not a valid link (expected s3://bucket/key, https://… or file://…)");
  }

  if (url.protocol === "s3:") {
    const settings = s3Settings();
    const missing = [
      settings.accessKeyId === "missing" && "S3_ACCESS_KEY_ID",
      settings.secretAccessKey === "missing" && "S3_SECRET_ACCESS_KEY",
    ].filter(Boolean);
    if (missing.length) return fail(`S3 credentials missing: ${missing.join(", ")}`);
    const bucket = url.host;
    const key = decodeURIComponent(url.pathname.replace(/^\//, ""));
    try {
      const { size } = await new S3Client({ bucket }).file(key).stat();
      return { variable, link, ok: true, detail: `found in bucket "${bucket}" (${mb(size)})` };
    } catch (error) {
      const e = error as { name?: string; code?: string; message?: string };
      return fail(`bucket "${bucket}", key "${key}": ${[e.code, e.message].filter(Boolean).join(": ") || String(error)}`);
    }
  }
  if (url.protocol === "http:" || url.protocol === "https:") {
    try {
      const res = await fetch(url, { method: "HEAD", signal: AbortSignal.timeout(10_000) });
      // Some servers don't answer HEAD (405); the download itself will tell. Only a clear 4xx/5xx is a failure.
      if (res.status >= 400 && res.status !== 405) return fail(`HTTP ${res.status} ${res.statusText}`);
      const length = Number(res.headers.get("content-length"));
      return { variable, link, ok: true, detail: `reachable (HTTP ${res.status}${length ? `, ${mb(length)}` : ""})` };
    } catch (error) {
      return fail(`unreachable: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
  if (url.protocol === "file:") {
    return (await Bun.file(url).exists()) ? { variable, link, ok: true, detail: "file exists" } : fail("file not found");
  }
  return fail(`unsupported link type "${url.protocol}" (use s3://, https:// or file://)`);
}

export function logSourceReport(sources: SourceCheck[]) {
  const s3 = s3Settings();
  if (sources.some((s) => s.link?.startsWith("s3:"))) {
    console.log(`[s3] endpoint ${s3.endpoint}, region ${s3.region}, access key ${s3.accessKeyId}, secret ${s3.secretAccessKey}`);
  }
  for (const s of sources) console.log(`[sources] ${s.ok ? "✓" : "✗"} ${s.variable.padEnd(13)} ${s.link ?? ""}  ${s.detail}`);
}

type Status = "starting" | "building" | "ready" | "error";

// The state /health reports.
export class Health {
  status: Status = "starting";
  readonly startedAt = new Date();
  readyAt: Date | null = null;
  error: string | null = null;
  parcels: number | null = null;
  buildReason: string | null = null; // why the database is being (re)built, e.g. an older schema
  phase: string | null = null;       // the build's current step, e.g. "matching prices"
  phaseSince: Date | null = null;
  sources: SourceCheck[] = [];
  constructor(readonly dbPath: string) {}

  building(reason: string) { this.status = "building"; this.buildReason = reason; }
  setPhase(phase: string) { this.phase = phase; this.phaseSince = new Date(); }
  ready(parcels: number) { this.status = "ready"; this.parcels = parcels; this.readyAt = new Date(); this.phase = null; this.phaseSince = null; }
  fail(message: string) { this.status = "error"; this.error = message; console.error(`[health] error: ${message}`); }

  // 200 only when the API can serve requests; 503 while starting, building or after an error.
  response(): Response {
    return Response.json(
      {
        status: this.status,
        error: this.error,
        startedAt: this.startedAt,
        readyAt: this.readyAt,
        database: { path: this.dbPath, parcels: this.parcels, buildReason: this.buildReason, phase: this.phase, phaseSince: this.phaseSince },
        s3: s3Settings(),
        sources: this.sources,
      },
      { status: this.status === "ready" ? 200 : 503, headers: { "Access-Control-Allow-Origin": "*" } },
    );
  }
}
