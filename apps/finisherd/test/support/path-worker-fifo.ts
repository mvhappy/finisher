// A path worker entry for tests (#288, `agent-path-worker.test.ts`): the real one's protocol and
// job, except that a guard job whose input has `block: <fifo>` first opens that FIFO for reading,
// a real syscall that blocks until a writer opens it (a mount that does not answer).
import { closeSync, openSync } from "node:fs";
import { parentPort } from "node:worker_threads";
import { type PathJob, runPathJob } from "../../src/agent/path-job.ts";

const port = parentPort!;
port.on("message", (m: { readonly id: number; readonly job: PathJob }) => {
  const block = (m.job.guard?.input as { block?: unknown } | undefined)?.block;
  if (typeof block === "string") closeSync(openSync(block, "r"));
  port.postMessage({ id: m.id, answer: runPathJob(m.job) });
});
port.postMessage({ ready: true });
