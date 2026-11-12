// The database build, in a Worker (started by app.ts): importing and filling the database runs bun:sqlite
// for minutes, which would block the server's event loop, and /health couldn't answer. Posts BuildMessages.
import { parentPort, workerData } from "node:worker_threads";
import { setupDb } from "./setupDb";
import type { BuildMessage } from "./app";

const { dbPath, zipLink, csvLink } = workerData as { dbPath: string; zipLink: string; csvLink: string };
const post = (message: BuildMessage) => parentPort!.postMessage(message);

try {
  await setupDb(dbPath, zipLink, csvLink, (phase) => post({ phase }));
  post({ done: true });
} catch (error) {
  post({ error: error instanceof Error ? error.message : String(error) });
}
