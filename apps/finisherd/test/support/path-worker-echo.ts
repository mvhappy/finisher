// A path worker entry for tests (#288): answers every job allowed, with what the thread saw (its
// `process.env` and the job, as JSON in `folder`), so a test can show what crosses.
import { parentPort } from "node:worker_threads";

const port = parentPort!;
port.on("message", (m: { readonly id: number; readonly job: unknown }) => port.postMessage({ id: m.id, answer: { verdict: false, inside: true, folder: JSON.stringify({ env: process.env, job: m.job }) } }));
port.postMessage({ ready: true });
