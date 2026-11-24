// A path worker entry for tests (#288, `agent-path-worker.test.ts`): the real one's protocol and
// job, except that a guard job whose path (`file_path`) is a file named `fifo-*` first leaves a
// `<path>.entered` marker and opens that FIFO for reading, a real syscall that blocks until a writer
// opens it (a mount that does not answer); one named `slow-*` leaves the marker and sleeps 800 ms,
// one named `pace-*` leaves it and sleeps 300 ms (a healthy but busy home, #576), one named
// `drag-*` leaves it and sleeps 2 s (a slow but alive home, past any run bound the tests set).
// No control data rides in the job: the request's own path is the dead mount.
import { closeSync, openSync, writeFileSync } from "node:fs";
import { basename } from "node:path";
import { parentPort } from "node:worker_threads";
import { type PathJob, runPathJob } from "../../src/agent/path-job.ts";

const port = parentPort!;
port.on("message", (m: { readonly id: number; readonly job: PathJob }) => {
  const p = (m.job.guard?.input as { file_path?: unknown } | undefined)?.file_path;
  const name = typeof p === "string" ? basename(p) : "";
  if (name.startsWith("fifo-") || name.startsWith("slow-") || name.startsWith("pace-") || name.startsWith("drag-")) writeFileSync(`${p}.entered`, "");
  if (name.startsWith("fifo-")) closeSync(openSync(p as string, "r"));
  if (name.startsWith("slow-")) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 800);
  if (name.startsWith("pace-")) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 300);
  if (name.startsWith("drag-")) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 2_000);
  port.postMessage({ id: m.id, answer: runPathJob(m.job) });
});
port.postMessage({ ready: true });
