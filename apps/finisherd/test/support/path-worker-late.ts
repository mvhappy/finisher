// A path worker entry for tests (#288): says it is ready only `workerData.ms` after it loaded (a
// slow load), then answers every job at once, allowed.
import { parentPort, workerData } from "node:worker_threads";

const port = parentPort!;
port.on("message", (m: { readonly id: number }) => port.postMessage({ id: m.id, answer: { verdict: false } }));
setTimeout(() => port.postMessage({ ready: true }), (workerData as { readonly ms: number }).ms);
