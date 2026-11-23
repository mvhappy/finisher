// The path worker's thread (#288, `path-worker.ts`): runs each path job (`path-job.ts`) on its own
// event loop, one at a time, and answers it. It starts no process; its file-system calls are the
// guard's own (`cli-paths.ts` module docs).
// Protocol: `{ ready: true }` once loaded; then `{ id, job }` in, `{ id, answer }` out.
import { parentPort } from "node:worker_threads";
import { type PathJob, runPathJob } from "./path-job.ts";

const port = parentPort!;
port.on("message", (m: { readonly id: number; readonly job: PathJob }) => port.postMessage({ id: m.id, answer: runPathJob(m.job) }));
port.postMessage({ ready: true });
