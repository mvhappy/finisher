// Imports `workerData.module` inside a worker that looks like a browser worker
// (`globalThis instanceof WorkerGlobalScope`), then reports whether the import installed a message
// handler on the global scope (6F Task 10 review S3: the host module must be side-effect free).
import { parentPort, workerData } from "node:worker_threads";

function WorkerGlobalScope() {}
Object.defineProperty(WorkerGlobalScope, Symbol.hasInstance, { value: () => true });
const g = globalThis as Record<string, unknown>;
g.WorkerGlobalScope = WorkerGlobalScope;
g.onmessage = null;
g.postMessage = () => {};
await import((workerData as { module: string }).module);
parentPort?.postMessage({ onmessage: typeof g.onmessage });
