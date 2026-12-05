// A test-only plugin process (sp8b Task 4's tests; the SDKs come in Tasks 12 and 13): it speaks
// 5C's `fin-jobs` envelope by hand (NDJSON on stdin/stdout, `seq` from 1) as a worker of the
// `plugin` family, and serves `test.echo` jobs whose `params.value.op` says what to report or
// try (`command`: a `plugin.command` run's answer). `kinds.json` beside it, when present, replaces the kinds its `hello` names.
// `plugin.hook` jobs (7F Task 10) are served when `hooks.json` is beside it (its `hello` then
// names `plugin.hook` v1): `{handlers: {<handler>: {reply?, sleepMs?, fail?, calls?, fullErrors?, crashOn?,
// lineHolds?}}}`, read at each job (the package is readable to the process; a test sees what a
// handler got in its job). `crashOn`: the process exits (a crash) when the request's JSON holds
// that text, as a handler an agent's crafted input breaks would. `lineHolds`: a context of
// whether the job's raw `start` line (what the plugin read on stdin) holds each text, in order.
// Cold jobs (8C Task 15): an `analyze` job (and a `test.echo` whose op is `cold`) is served by
// `cold()`, driven by `params.params.probe` (an analyze run) or `params.value` (`test.echo`);
// a `plugin.file` job (8L Task 4) by `file()`, driven by `params.args.probe`.
// `plugin.ui` jobs (8K Task 8) are served by `ui()` from `ui.json` beside it, read at each job:
// `{surfaces: {<surface>: {state?, echo?, calls?, sleepMs?, fail?}}}` (`kinds.json` names the kind).
// A `plugin.command` run of a command named `ctx` (8K Task 10) answers its arguments and the run's
// `clientContext` as data.
import { existsSync, readFileSync, watch } from "node:fs";
import { createInterface } from "node:readline";

const warm = process.argv.includes("--warm");
let seq = 0;
/** The `plugin.file` job that answers a cancel with a progress message (`progress`). */
let progressOnCancel;
const send = (m) => process.stdout.write(`${JSON.stringify({ v: 1, ...m, seq: ++seq })}\n`);
const HOOKS = new URL("./hooks.json", import.meta.url);
/** The raw `start` line of the job running now (the `startLine` op answers it). */
let startLine;
let alive;
let served = 0;
/** Open host calls by id (`call` → `reply`). */
const replies = new Map();
let callId = 0;
const call = (method, params) =>
  new Promise((resolve) => {
    const id = ++callId;
    replies.set(id, resolve);
    send({ t: "call", id, method, params });
  });

/** What one attempt at `f` did: `ok`, or the error's code. */
async function attempt(f) {
  try {
    await f();
    return "ok";
  } catch (e) {
    return e?.code ?? String(e);
  }
}

/** The `marker` op's value in this process's memory. */
let memoryMarker;
/** Marks a `run` answer that is the job's error, not its result. */
const FAIL = Symbol("fail");

/**
 * A `plugin.hook` job: waits `sleepMs`, then answers the handler's `fail` (a `JobError`)
 * or `reply` (as given: a `modify` too), or with `calls` a context of each host call's
 * answer (`{value}` or `{error: code}`); `allow` by default.
 */
async function hook(job) {
  const cfg = JSON.parse(readFileSync(HOOKS, "utf8"));
  const h = cfg.handlers?.[job.params.handler] ?? {};
  if (h.crashOn && JSON.stringify(job.params.request).includes(h.crashOn)) {
    process.stderr.write(`handler ${job.params.handler} crashed on crafted input\n`);
    process.exit(3);
  }
  if (h.sleepMs) await new Promise((r) => setTimeout(r, h.sleepMs));
  if (h.fail) return { [FAIL]: h.fail };
  if (h.lineHolds) return { reply: "context", text: JSON.stringify(h.lineHolds.map((t) => startLine.includes(t))) };
  if (h.calls) {
    const out = [];
    for (const c of h.calls) {
      const r = await call(c.method, c.params ?? {});
      out.push(r.error === undefined ? { value: r.value === undefined ? null : "ok" } : h.fullErrors ? { error: r.error.code, message: r.error.message } : { error: r.error.code });
    }
    return { reply: "context", text: JSON.stringify(out) };
  }
  return h.reply ?? { reply: "allow" };
}

/**
 * A cold job (8C Task 15). `observe`: writes `observed-<job>.json` into the key's temp (the `tmp`
 * handle's root, read back by the test) with the argv, the handles the context lists, every
 * `FIN_PLUGIN_ROOT_*` variable's name and value, the raw `start` line and, for each of `read` and
 * `write` (`{handle, path}` or an absolute host path), what one attempt did. `sleepMs`: waits,
 * ending early once `release` (a file name beside the probe, written by the test) exists: a job
 * held to be caught running, whose next run need not wait. `release` without `sleepMs` holds the
 * job until that file exists, however long the host takes to act on it (#1028).
 * `crash`: exits 3. `calls` (`[{method, params}]`, 8C Task 17-run): each host call is made in
 * turn; a refused one is the job's error (its code, message and details). Otherwise writes
 * `text` to `out/<writeAs ?? file>`, answers `AnalyzeResult {artifacts}` declaring `file`,
 * `bytes` and `blake3` (and `extra` artifacts as given), then writes `rewrite` there before it exits.
 */
async function cold(job, v) {
  const fs = await import("node:fs");
  const { join } = await import("node:path");
  const root = (h) => process.env[h === "in" ? "FIN_PLUGIN_ROOT_IN" : h === "out" ? "FIN_PLUGIN_ROOT_OUT" : h === "tmp" ? "FIN_PLUGIN_ROOT_TMP" : `FIN_PLUGIN_ROOT_${h.split(":")[0].toUpperCase()}_${Buffer.from(h.slice(h.indexOf(":") + 1)).toString("hex").toUpperCase()}`];
  const at = (f) => (typeof f === "string" ? f : join(root(f.handle) ?? "/nonexistent-root", f.path));
  const name = (f) => (typeof f === "string" ? f : `${f.handle}/${f.path}`);
  if (v.observe) {
    const reads = {};
    for (const f of v.read ?? []) reads[name(f)] = await attempt(() => fs.readFileSync(at(f)));
    const writes = {};
    for (const f of v.write ?? []) writes[name(f)] = await attempt(() => fs.writeFileSync(at(f), "x"));
    const roots = Object.fromEntries(Object.entries(process.env).filter(([k]) => k.startsWith("FIN_PLUGIN_ROOT_")));
    const seen = { pid: process.pid, argv: process.argv, handles: job.extra?.handles ?? null, runtimes: job.extra?.runtimes ?? null, roots, reads, writes, startLine };
    fs.writeFileSync(join(process.env.FIN_PLUGIN_ROOT_TMP, `observed-${job.id}.json`), JSON.stringify(seen));
  }
  if (v.sleepMs || v.release !== undefined) await held(v.sleepMs, v.release);
  // An analyzer's own failure, as it answers it (8C Task 29: a model it was not given).
  if (v.fail) return { [FAIL]: v.fail };
  for (const c of v.calls ?? []) {
    const r = await call(c.method, c.params ?? {});
    if (r.error !== undefined) return { [FAIL]: r.error };
  }
  if (v.crash) {
    process.exitCode = 3;
    process.exit(3);
  }
  if (v.text === undefined) return job.kind.endsWith("analyze") ? { artifacts: [] } : { pid: process.pid };
  const out = process.env.FIN_PLUGIN_ROOT_OUT;
  const file = v.file ?? "artifact.json";
  fs.writeFileSync(join(out, v.writeAs ?? file), v.text);
  return { [AFTER]: v.rewrite === undefined ? undefined : () => fs.writeFileSync(join(out, v.writeAs ?? file), v.rewrite), value: { artifacts: [{ kind: v.kind ?? "transcript", file, bytes: v.bytes ?? Buffer.byteLength(v.text), contentBlake3: v.blake3 }, ...(v.extra ?? [])] } };
}

/**
 * A `plugin.file` job (8L Task 4), driven by `params.args.probe`: writes `observed-<job>.json`
 * into the key's temp with what `in/` holds, the staged input's length and SHA-256, its
 * context's `limits`, and each of `calls` (`{rev}` of an answer, or `{error: {code, details}}`;
 * a `{waitFor: <file>}` entry waits until that file exists beside the probe); writes each of
 * `outputs` (`{name, text}`) into `out/` (8L Task 6) before the observation; then `gate` (a
 * file name) holds it until that file exists beside the probe, `sleepMs` waits, `crash` exits 3, else it answers `answer` (a `FileResult`), or the JSON of
 * the file `answerFrom` beside the probe (read once the gate opened: an answer the test makes
 * after the submit), by default an empty answer of the run's direction. `rewrite` (`{name,
 * text}`) writes `out/<name>` again once the answer is sent, before the process exits.
 * `progress` sends one progress message before the gate (the test's sign that the worker runs);
 * a cancel from the host is not heeded, so an answer opened after it is still sent.
 */
async function file(job, v) {
  const fs = await import("node:fs");
  const { join } = await import("node:path");
  const { createHash } = await import("node:crypto");
  const dir = process.env.FIN_PLUGIN_ROOT_IN;
  const seen = { pid: process.pid, entries: fs.readdirSync(dir).sort(), input: null, limits: job.extra?.limits ?? null, calls: [] };
  const name = job.params.input?.name;
  if (name !== undefined) {
    const bytes = fs.readFileSync(join(dir, name));
    seen.input = { bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
  }
  for (const c of v.calls ?? []) {
    if (c.waitFor !== undefined) {
      await held(60_000, c.waitFor);
      continue;
    }
    const r = await call(c.method, c.params ?? {});
    seen.calls.push(r.error === undefined ? { rev: r.value?.rev ?? null } : { error: { code: r.error.code, details: r.error.details } });
  }
  for (const o of v.outputs ?? []) fs.writeFileSync(join(process.env.FIN_PLUGIN_ROOT_OUT, o.name), o.text);
  fs.writeFileSync(join(process.env.FIN_PLUGIN_ROOT_TMP, `observed-${job.id}.json`), JSON.stringify(seen));
  // `progress`: one progress message, the test's sign that the worker runs (an event, not a file to poll).
  if (v.progress) {
    send({ t: "progress", job: job.id, done: 0, unit: "items" });
    progressOnCancel = job.id;
  }
  // A gate the test opens (a file beside the probe): the run is held until then, however slow the runner.
  if (v.gate) await held(600_000, v.gate);
  if (v.sleepMs) await new Promise((r) => setTimeout(r, v.sleepMs));
  if (v.crash) process.exit(3);
  if (v.fail) return { [FAIL]: v.fail };
  const after = v.rewrite === undefined ? undefined : () => fs.writeFileSync(join(process.env.FIN_PLUGIN_ROOT_OUT, v.rewrite.name), v.rewrite.text);
  if (v.answer !== undefined) return after === undefined ? v.answer : { [AFTER]: after, value: v.answer };
  if (v.answerFrom !== undefined) return JSON.parse(fs.readFileSync(new URL(`./${v.answerFrom}`, import.meta.url), "utf8"));
  const d = job.params.direction;
  return d === "import" ? { direction: d, tx: { ops: [] } } : d === "export" ? { direction: d, files: [] } : { direction: d, receipt: {} };
}

/**
 * Waits `ms` (the run time the caller asked for), or until the test creates the file `release`
 * beside the probe, whichever comes first; with no `ms`, until that file exists. Checks for the
 * file before and after arming `fs.watch`, and on watcher setup failure (e.g. `ENOSPC`) or a
 * later watcher `error` event falls back to checking the marker and cleans up (#1028).
 */
export async function held(ms, release, { dir = new URL(".", import.meta.url), watchDir = watch, exists = existsSync } = {}) {
  if (release === undefined) return new Promise((r) => setTimeout(r, ms));
  const file = new URL(`./${release}`, dir);
  if (exists(file)) return;
  const stop = new AbortController();
  let settled = false;
  let watcher;
  let poll;
  const closeWatcher = () => {
    stop.abort();
    const w = watcher;
    watcher = undefined;
    try {
      w?.close?.();
    } catch {}
  };
  const cleanup = () => {
    settled = true;
    closeWatcher();
    if (poll !== undefined) {
      clearInterval(poll);
      poll = undefined;
    }
  };
  const released = new Promise((resolve) => {
    const done = () => {
      if (settled) return;
      settled = true;
      resolve();
    };
    const fallback = () => {
      if (settled) return;
      if (exists(file)) return done();
      if (poll !== undefined) return;
      poll = setInterval(() => {
        if (exists(file)) done();
      }, 25);
    };
    try {
      watcher = watchDir(dir, { signal: stop.signal }, () => {
        if (exists(file)) done();
      });
      watcher.on("error", () => {
        if (settled || stop.signal.aborted) return;
        closeWatcher();
        fallback();
      });
    } catch {
      fallback();
    }
    if (exists(file)) done();
  });
  let timer;
  const ran = ms ? new Promise((r) => (timer = setTimeout(r, ms))) : new Promise(() => {});
  await Promise.race([released, ran]);
  clearTimeout(timer);
  cleanup();
}

/** Marks a cold answer: `value`, then `[AFTER]()` once it is sent. */
const AFTER = Symbol("after");

/**
 * A `plugin.ui` job (`ui.render {surface, context}`): waits `sleepMs`, then answers the surface's
 * `fail` (a `JobError`), or `{state}`: its `state`, or with `echo` `{text}` of what the render was
 * given (`{surface, context, project, branch}`), or with `calls` `{text}` of each host call's answer
 * (`{value: "ok"}` or `{error: code, reason}`), or its `state` after the calls if it has one.
 */
async function ui(job) {
  const cfg = JSON.parse(readFileSync(new URL("./ui.json", import.meta.url), "utf8"));
  const s = cfg.surfaces?.[job.params.surface] ?? {};
  if (s.sleepMs) await new Promise((r) => setTimeout(r, s.sleepMs));
  if (s.fail) return { [FAIL]: s.fail };
  if (s.echo) return { state: { text: JSON.stringify(job.params) } };
  if (s.calls) {
    const out = [];
    for (const c of s.calls) {
      const r = await call(c.method, c.params ?? {});
      out.push(r.error === undefined ? { value: "ok" } : { error: r.error.code, reason: r.error.details?.reason ?? null });
    }
    return { state: s.state !== undefined ? s.state : { text: JSON.stringify(out) } };
  }
  return { state: s.state ?? null };
}

async function run(job) {
  if (job.kind === "plugin.hook") return hook(job);
  if (job.kind === "plugin.ui") return ui(job);
  if (job.kind.endsWith("analyze")) return cold(job, job.params?.params?.probe ?? {});
  // `args.script` (a JSON string) is the probe for a file command installed through manifest validation, whose argument schema cannot hold an open object.
  if (job.kind === "plugin.file") return file(job, job.params?.args?.probe ?? (typeof job.params?.args?.script === "string" ? JSON.parse(job.params.args.script) : {}));
  if (job.params?.value?.op === "cold") return cold(job, job.params.value);
  // `ctx`: its arguments, `clientContext`, and the names of the params the plugin was given.
  if (job.kind === "plugin.command" && job.params?.command === "ctx") return { kind: "data", value: { args: job.params.args ?? {}, clientContext: job.params.clientContext ?? null, params: Object.keys(job.params).sort() } };
  // `test.echo` carries the op in `value`, a `plugin.command` in its `args`.
  const v = job.params?.value ?? job.params?.args ?? {};
  switch (v.op) {
    case "env":
      return { pid: process.pid, env: process.env, argv: process.argv, execArgv: process.execArgv, cwd: process.cwd(), served: ++served };
    case "probe": {
      const fs = await import("node:fs");
      const out = {};
      for (const p of v.read ?? []) out[`read ${p}`] = await attempt(() => fs.readFileSync(p));
      for (const p of v.write ?? []) out[`write ${p}`] = await attempt(() => fs.writeFileSync(p, "x"));
      out.spawn = await attempt(async () => (await import("node:child_process")).spawnSync(process.execPath, ["-e", "0"]));
      out.worker = await attempt(async () => {
        const { Worker } = await import("node:worker_threads");
        await new Worker("0", { eval: true }).terminate();
      });
      return out;
    }
    case "peek": {
      // Reads each of `read` (another caller's files, sp8b Task 16): what each attempt gave.
      const fs = await import("node:fs");
      const value = {};
      for (const p of v.read ?? []) value[p] = await attempt(() => fs.readFileSync(p));
      return { kind: "data", value };
    }
    case "connect": {
      // A TCP connection to `port` on loopback (sp8b Task 16): Node 26's permission model refuses
      // sockets (`ERR_ACCESS_DENIED`), and so does the OS sandbox; under Node 24 it did not.
      const net = await import("node:net");
      return await new Promise((resolve) => {
        const s = net.connect(v.port, "127.0.0.1");
        s.on("connect", () => {
          s.destroy();
          resolve({ connected: true });
        });
        s.on("error", (e) => resolve({ connected: false, error: e.code }));
      });
    }
    case "calls": {
      // Each `{method, params}` in turn (after `pauseMs` from the one before); the replies.
      const out = [];
      for (const [i, c] of (v.calls ?? []).entries()) {
        if (i > 0 && v.pauseMs) await new Promise((r) => setTimeout(r, v.pauseMs));
        const r = await call(c.method, c.params);
        // `digest`: a page's bytes as their length and SHA-256 (a result is one 1 MiB line too).
        if (v.digest && typeof r.value?.bytesB64 === "string") {
          const bytes = Buffer.from(r.value.bytesB64, "base64");
          const { createHash } = await import("node:crypto");
          const { bytesB64: _, ...rest } = r.value;
          out.push({ value: { ...rest, length: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") } });
          continue;
        }
        out.push(r.error === undefined ? { value: r.value } : { error: r.error });
      }
      return { pid: process.pid, replies: out };
    }
    case "stderr":
      for (const l of v.lines ?? []) process.stderr.write(`${l}\n`);
      return { pid: process.pid };
    case "command": {
      // A command run (Task 9): waits for `waitFor` in its temp directory, reads the snapshot
      // when `read`, sleeps `sleepMs`, then answers `out` (a `CommandOut` as JSON) with `$REV`
      // replaced by the rev it read.
      if (v.waitFor) {
        const { existsSync } = await import("node:fs");
        const { join } = await import("node:path");
        // The key's temp, the `tmp` handle's root (arch D46; in a Windows container `TMPDIR` is
        // its `AC\Temp` below it, #444), else `TMPDIR`.
        const dir = process.env.FIN_PLUGIN_ROOT_TMP ?? process.env.TMPDIR;
        while (!existsSync(join(dir, v.waitFor))) await new Promise((r) => setTimeout(r, 20));
      }
      let rev = -1;
      if (v.read) rev = (await call("project.snapshot", {})).value?.rev ?? -2;
      if (v.sleepMs) await new Promise((r) => setTimeout(r, v.sleepMs));
      // `fail`: a `JobError` as JSON, sent as the job's error (the SDKs' wire form: `fix` in `details`).
      if (v.fail) return { [FAIL]: JSON.parse(v.fail) };
      // `calls`: each host call in turn (a JSON string: an argument schema holds no open object),
      // answered as data: a fetch's status or the error's code (8K Task 8).
      if (v.calls) {
        const out = [];
        for (const c of JSON.parse(v.calls)) {
          const r = await call(c.method, c.params ?? {});
          out.push(r.error === undefined ? { status: r.value?.status ?? null } : { error: r.error.code });
        }
        return { kind: "data", value: out };
      }
      // `big`: data whose one string is that many `y`s (8J Task 3: the spill and the 1 MiB limit).
      if (v.big) return { kind: "data", value: { rows: "y".repeat(v.big) } };
      return JSON.parse((v.out ?? '{"kind":"data","value":null}').replaceAll("$REV", String(rev)));
    }
    case "startLine":
      // The `start` line as this process read it (arch D46: it holds no server-data path).
      return { kind: "data", value: { line: startLine } };
    case "marker": {
      // Authority isolation (Task 18): what this caller's process sees of a marker in memory, in
      // its temp directory (`TMPDIR`) and in its `pluginData` (the `data` handle, listed in
      // `PluginContext.handles`, its root `FIN_PLUGIN_ROOT_DATA`), then,
      // with `set`, stores `set` in all three. `say`: stderr lines first. No path is answered.
      const { existsSync, readFileSync, writeFileSync } = await import("node:fs");
      const { join } = await import("node:path");
      for (const l of v.say ?? []) process.stderr.write(`${l}\n`);
      const data = job.extra?.handles?.data === undefined ? undefined : process.env.FIN_PLUGIN_ROOT_DATA;
      const files = { tmp: join(process.env.TMPDIR, "marker"), ...(data === undefined ? {} : { data: join(data, "marker") }) };
      const read = (f) => (f !== undefined && existsSync(f) ? readFileSync(f, "utf8") : null);
      const seen = { pid: process.pid, memory: memoryMarker ?? null, tmp: read(files.tmp), data: read(files.data), hasData: data !== undefined };
      if (v.set) {
        memoryMarker = v.set;
        for (const f of Object.values(files)) writeFileSync(f, v.set);
      }
      return { kind: "data", value: seen };
    }
    case "echo":
      // A `plugin.command` run's arguments as its data (`fin`'s argument mapping, Task 10).
      return { kind: "data", value: v };
    case "sleep":
      return new Promise((resolve) => setTimeout(() => resolve({ pid: process.pid, slept: v.ms }), v.ms));
    case "crash":
      // `say`: stderr lines first (a crash's `stderrTail`).
      for (const l of v.say ?? []) process.stderr.write(`${l}\n`);
      if (v.say) await new Promise((r) => process.stderr.write("", r));
      process.exit(3);
      break;
    case "hang":
      clearInterval(alive);
      return new Promise(() => {});
    default:
      return { pid: process.pid };
  }
}

if (import.meta.main) {
  let kinds = [
    { kind: "test.echo", version: 1 },
    { kind: "plugin.command", version: 1 },
  ];
  if (existsSync(HOOKS)) kinds.push({ kind: "plugin.hook", version: 1 });
  try {
    kinds = JSON.parse(readFileSync(new URL("./kinds.json", import.meta.url), "utf8"));
  } catch {}
  // Plugin protocol 1.0 (arch D46): the host refuses a plugin hello without it.
  send({ t: "hello", minor: 0, role: "worker", family: "plugin", kinds, warm, pid: process.pid, plugin: { protocol: "1.0" } });
  alive = setInterval(() => send({ t: "alive" }), 500);
  const rl = createInterface({ input: process.stdin });
  // Ends once stdout is flushed: no handle is left (`rl.close()` alone leaves stdin's pipe open
  // while the host keeps its end, so the worker would sit out the host's kill grace).
  const stop = () => {
    clearInterval(alive);
    rl.close();
    process.stdin.destroy();
  };
  rl.on("line", async (line) => {
    const m = JSON.parse(line);
    if (m.t === "shutdown") return stop();
    if (m.t === "reply") {
      replies.get(m.id)?.(m);
      replies.delete(m.id);
      return;
    }
    // A cancel is not heeded; a `progress` job answers it with a progress message (the test's sign
    // that the host asked it to cancel).
    if (m.t === "cancel") {
      if (m.job === progressOnCancel) send({ t: "progress", job: m.job, done: 1, unit: "items" });
      return;
    }
    if (m.t !== "start") return;
    startLine = line;
    let value = await run(m.job);
    let after;
    if (value !== null && typeof value === "object" && AFTER in value) ({ [AFTER]: after, value } = value);
    if (value?.[FAIL] !== undefined) send({ t: "error", job: m.job.id, error: value[FAIL] });
    else send({ t: "result", job: m.job.id, value });
    after?.();
    if (warm) send({ t: "ready" });
    else stop();
  });
  rl.on("close", stop);
}
