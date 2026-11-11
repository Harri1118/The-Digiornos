// Runs the (CPU-heavy) preparation off the server's event loop so /api/status
// keeps answering while the database is built.
// One worker per file: it downloads `url` to `target` and posts every progress update
// (pending -> downloading -> ready, or error) back to the main thread.
import { parentPort, workerData } from "node:worker_threads";
import { downloadLink } from "./injest.js";

const { url, target, label } = workerData as { url: string; target: string; label: string };

try {
  await downloadLink(url, target, label, (progress) => parentPort!.postMessage(progress));
} catch (error) {
  parentPort!.postMessage({
    state: "error",
    done: 0,
    total: 0,
    message: error instanceof Error ? error.message : String(error),
  });
}
