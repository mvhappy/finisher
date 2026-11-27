// An analyzer that declares an output it never wrote, for the `analyzer` profile's tests
// (crates/fin-plugin-test/tests/profiles.rs). It speaks the fin-jobs envelope by hand: its one
// analyzer reads the input through `media.pcm`, reports progress and answers an artifact
// `artifact.json` of 2 bytes that is not in `out/`. It honours `cancel` (`JOB_CANCELLED`). Its
// second analyzer, `rereads`, reads artifacts, which the harness does not store: never run.
import { createInterface } from "node:readline";

let seq = 0;
const send = (t, fields, then) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...fields })}\n`, then);

let nextId = 0;
const pending = new Map();
const call = (method, params) =>
  new Promise((resolve) => {
    const id = ++nextId;
    pending.set(id, resolve);
    send("call", { id, method, params });
  });
let cancelled = false;
let ended = false;

function end(job, fields) {
  if (ended) return;
  ended = true;
  if (fields.error !== undefined) send("error", { job: job.id, error: fields.error });
  else send("result", { job: job.id, value: fields.value });
  send("alive", {}, () => process.exit(0));
}

const cancelError = { code: "JOB_CANCELLED", message: "cancelled", details: {} };

async function run(job) {
  const { input } = job.params;
  await call("media.pcm", { fingerprint: input.fingerprint, range: { fromMs: 0, toMs: input.durationMs }, rate: 16000, channels: 1 });
  if (cancelled) return end(job, { error: cancelError });
  send("progress", { job: job.id, done: 1, total: 1, unit: "items", phase: "echo" });
  const hash = "0".repeat(64);
  return end(job, { value: { artifacts: [{ kind: "transcript", file: "artifact.json", bytes: 2, contentBlake3: hash }] } });
}

let current;
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "reply") {
    const resolve = pending.get(m.id);
    pending.delete(m.id);
    resolve?.(m);
  } else if (m.t === "start") {
    current = m.job;
    void run(m.job);
  } else if (m.t === "cancel") {
    cancelled = true;
    if (current) end(current, { error: cancelError });
  } else if (m.t === "shutdown") {
    process.exit(0);
  }
});
rl.on("close", () => process.exit(70));

send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.analyze", version: 1 }] });
