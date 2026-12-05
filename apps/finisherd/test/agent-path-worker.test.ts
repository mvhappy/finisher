// The path worker (#288, `path-worker.ts`; spec agent §8.6.4): the CLI-home guard, its
// `inventoryWritable` folder and the plan/Q3a write check run in a worker thread with a deadline,
// failing closed, so a path that never answers cannot block finisherd's event loop. A mount that
// does not answer is a FIFO here: opening it for reading blocks in the kernel until a writer comes
// (`support/path-worker-fifo.ts`, the real job behind that one blocking step: a request naming a
// `fifo-*` file). Each timed step prewarms the worker first: a job's deadline counts its load too.
// The queue's bounds (#576) are timed on one thread (`poolMax: 1`, the `client` default); the pool
// itself (#530) is tested with its own size.
import { execFileSync, spawn } from "node:child_process";
import { closeSync, constants, existsSync, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { deadline } from "./support/hang-guard.ts";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { hostEnv } from "../src/agent/cli-paths.ts";
import { guardJob, LATE, type PathJob } from "../src/agent/path-job.ts";
import { GUARD_DEADLINE_MS, PathWorker, POOL_MAX, QUEUE_MS, STUCK_MAX } from "../src/agent/path-worker.ts";
import { type ProviderRequest, providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";

const HOST = process.platform;
const FIFO_ENTRY = new URL("./support/path-worker-fifo.ts", import.meta.url);
const ECHO_ENTRY = new URL("./support/path-worker-echo.ts", import.meta.url);
const SILENT_ENTRY = new URL("./support/path-worker-silent.ts", import.meta.url);
const LATE_ENTRY = new URL("./support/path-worker-late.ts", import.meta.url);
const BLOCKED_START_ENTRY = new URL("./support/path-worker-blocked-start.ts", import.meta.url);
const allowAll: Rule = { id: "r1", effect: "allow", command: "tool:*", layer: "local", source: "test", createdAt: 0 };
const source: RuleSource = { layers: () => ({ rules: [allowAll], projects: new Map() }) };
const session = { id: "S1", projectId: "P1", mode: "auto", role: "editor", provider: "claudeCode" } as unknown as Session;

let tmp: string;
let home: string;
let ws: string;
let fifos: string[];
let clients: PathWorker[];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-path-worker-")));
  home = join(tmp, "home");
  ws = join(tmp, "P", "workspace", "S1");
  mkdirSync(join(home, ".claude", "skills"), { recursive: true });
  mkdirSync(ws, { recursive: true });
  writeFileSync(join(ws, "a.txt"), "a");
  fifos = [];
  clients = [];
});
afterEach(async () => {
  // Every stuck worker is let go (its FIFO gets a writer) and waited for, so none outlives the test.
  // Under load a worker's exit may take long: the floor is the hook's own timeout (`hang-guard.ts`).
  const end = deadline(10_000);
  while (clients.some((c) => c.stuck > 0) && Date.now() < end) {
    for (const f of fifos) release(f);
    await new Promise((r) => setTimeout(r, 20));
  }
  expect(clients.map((c) => c.stuck)).toEqual(clients.map(() => 0));
  rmSync(tmp, { recursive: true, force: true });
});

/** A FIFO that blocks whoever opens it for reading. */
function fifo(name = `fifo-${fifos.length}`): string {
  const p = join(tmp, name);
  execFileSync("mkfifo", [p]);
  fifos.push(p);
  return p;
}
/** Lets the readers blocked on `f` go (a writer opens it); false while none waits yet. */
function release(f: string): boolean {
  try {
    closeSync(openSync(f, constants.O_WRONLY | constants.O_NONBLOCK));
    return true;
  } catch {
    return false;
  }
}
const client = (o: ConstructorParameters<typeof PathWorker>[0] = {}) => {
  // A load is not what these tests time: on a busy host it may take longer than their deadlines.
  const c = new PathWorker({ entry: FIFO_ENTRY, startMs: 20_000, poolMax: 1, ...o });
  clients.push(c);
  return c;
};
async function rule(): Promise<CliHomeRule> {
  return cliHomeRule((await resolveCliHome("claudeCode", HOST, { HOME: home, USERPROFILE: home }))!, ws, HOST);
}
const read = (r: CliHomeRule, input: Record<string, unknown>): ProviderRequest => ({ tool: "Read", input, cliHome: r, workspace: { real: ws, given: ws } });
const blocked = (r: CliHomeRule, f: string) => read(r, { file_path: f });
const ordinary = (r: CliHomeRule) => read(r, { file_path: join(ws, "a.txt") });
/**
 * Waits until `ok()` answers true, asserting the answer it saw. Never asks once more: a look may act
 * (`release` lets a FIFO's reader go, and a second look then finds none waiting, ENXIO).
 */
const until = async (ok: () => boolean) => {
  const end = Date.now() + 10_000;
  let seen = ok();
  while (!seen && Date.now() < end) {
    await new Promise((r) => setTimeout(r, 10));
    seen = ok();
  }
  expect(seen).toBe(true);
};

describe.skipIf(HOST === "win32")("the path worker (#288)", () => {
  test("a guard job past its deadline denies cliHome.unresolvable and the loop keeps turning", async () => {
    const r = await rule();
    const paths = client();
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    const t0 = Date.now();
    try {
      const e = await Effect.runPromise(perms.explain(session, blocked(r, fifo())));
      expect(e).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.unresolvable", layer: "managed" });
      expect(Date.now() - t0).toBeGreaterThanOrEqual(GUARD_DEADLINE_MS - 20);
    } finally {
      clearInterval(tick);
    }
    // The main thread's timers kept firing while the worker sat in `open`.
    expect(ticks).toBeGreaterThan(GUARD_DEADLINE_MS / 10 / 4);
    expect(paths.stuck).toBe(1);
  });

  test("a stuck worker is replaced; the next decision is answered", async () => {
    const r = await rule();
    const paths = client({ deadlineMs: 300 });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    expect(await Effect.runPromise(perms.explain(session, blocked(r, fifo())))).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(paths.stuck).toBe(1);
    expect(await paths.prewarm()).toBe(true);
    // A fresh worker answers the next request, which the guard allows.
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // And a request into the home is still judged by it, not by the deadline.
    expect(await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "settings.json") })))).toMatchObject({ decision: "deny", rule: "cliHome" });
    expect(paths.stuck).toBe(1);
  });

  test("at the stuck cap every guarded request denies at once", async () => {
    const r = await rule();
    const deadlineMs = 300;
    const paths = client({ deadlineMs });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    const each = Array.from({ length: STUCK_MAX }, () => fifo());
    for (const f of each) {
      expect(await paths.prewarm()).toBe(true);
      expect(await Effect.runPromise(perms.explain(session, blocked(r, f)))).toMatchObject({ rule: "cliHome.unresolvable" });
      expect(existsSync(`${f}.entered`)).toBe(true);
    }
    expect(paths.stuck).toBe(STUCK_MAX);
    // No worker is asked: denied before any deadline could pass, a write check's request too.
    const t0 = Date.now();
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    const plan = { ...session, mode: "plan" } as Session;
    expect(await Effect.runPromise(perms.explain(plan, { tool: "Write", input: { file_path: join(ws, "b.txt") }, workspace: { real: ws, given: ws } }))).toMatchObject({ decision: "deny", reason: "mode" });
    expect(Date.now() - t0).toBeLessThan(deadlineMs);
    // Once one of them exits, requests are answered again. (Under load a job can be cut between its
    // marker and its `open`: that thread exits on its own, so any blocked one is let go.)
    await until(() => each.some((f) => release(f)));
    await until(() => paths.stuck < STUCK_MAX);
    expect(await paths.prewarm()).toBe(true);
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow" });
  });

  test("a pool: a job stuck on a dead mount holds one thread, the healthy jobs run beside it (#530)", async () => {
    const r = await rule();
    // A wide run bound: the order is what is tested, never the time another thread takes to load.
    const paths = client({ poolMax: POOL_MAX, deadlineMs: 5_000 });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const f = fifo();
    let settled = false;
    const stuck = Effect.runPromise(perms.explain(session, blocked(r, f))).finally(() => (settled = true));
    await until(() => existsSync(`${f}.entered`));
    // Healthy jobs behind it are answered by another thread while it still waits.
    const healthy = await Promise.all(Array.from({ length: 3 }, () => Effect.runPromise(perms.explain(session, ordinary(r)))));
    for (const e of healthy) expect(e).toMatchObject({ decision: "allow" });
    expect(settled).toBe(false);
    // Let go, the stuck one finishes its own job.
    await until(() => release(f));
    expect(await stuck).not.toMatchObject({ rule: "cliHome.unresolvable" });
    expect(paths.stuck).toBe(0);
  });

  test("inventoryWritable names its folder through the worker", async () => {
    const backing = join(ws, "store");
    mkdirSync(backing);
    linkOrSkip(backing, join(home, ".claude", "unknown-folder"), true);
    writeFileSync(join(home, ".claude", "skills", "ordinary"), "x");
    // The roots as given (`writableNow` resolves nothing on the main thread): the worker spells them.
    const r = { ...(await rule()), writableNow: () => [ws] };
    // The real job (the FIFO entry runs it for any other path).
    const paths = client();
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const e = await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "skills", "ordinary") })));
    expect(e).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.inventoryWritable" });
    expect(e.folder).toContain("unknown-folder");
    // A list that cannot be enumerated in full refuses, naming no folder (before: the same).
    const failing = { ...r, writableNow: () => { throw new Error("workspaceUnlisted"); } };
    const f = await Effect.runPromise(perms.explain(session, read(failing, { file_path: join(home, ".claude", "skills", "ordinary") })));
    expect(f).toMatchObject({ decision: "deny", rule: "cliHome.incomplete" });
    expect(f.folder).toBeUndefined();
  });

  test("an injected PathEnv runs in-process", async () => {
    const r = await rule();
    // An entry that cannot load: any job sent to a thread would be denied.
    const paths = client({ entry: new URL("./support/no-such-path-worker.ts", import.meta.url) });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: hostEnv(), paths });
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    expect(await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "settings.json") })))).toMatchObject({ decision: "deny", rule: "cliHome" });
  });

  test("a reply that arrives past its deadline is refused, before the timer runs (monotonic clock)", async () => {
    const r = await rule();
    let skew = 0;
    // A real timer far away; the injected clock jumps past the deadline while the job runs.
    const paths = client({ deadlineMs: 10_000, now: () => performance.now() + skew });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const slow = join(tmp, "slow-1");
    const t0 = Date.now();
    const decided = Effect.runPromise(perms.explain(session, read(r, { file_path: slow })));
    await until(() => existsSync(`${slow}.entered`));
    skew = 20_000;
    expect(await decided).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(Date.now() - t0).toBeLessThan(5_000);
    // It answered, so it is not stuck; and on time the same request is allowed.
    expect(paths.stuck).toBe(0);
    skew = 0;
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow" });
  });

  test("a job waiting for a worker's load is bounded by the start bound, then by its own deadline", async () => {
    const r = await rule();
    // A load (400 ms) far past the deadline (50 ms): the job waits under the start bound, and its
    // 50 ms run from when the worker is ready.
    const paths = client({ entry: LATE_ENTRY, workerData: { ms: 400 }, deadlineMs: 50 });
    const t0 = Date.now();
    const job = { workspace: { real: ws, given: ws }, platform: HOST, guard: guardJob(ruleFor(r, false), "Read", { file_path: join(ws, "a.txt") }) };
    expect(await paths.run(job)).toEqual({ verdict: false });
    expect(Date.now() - t0).toBeGreaterThanOrEqual(390);
    // The start bound still holds: a worker slower to load than it is stuck, its job denied.
    const slower = client({ entry: LATE_ENTRY, workerData: { ms: 5_000 }, deadlineMs: 50, startMs: 300 });
    const t1 = Date.now();
    expect(await slower.run(job)).toEqual({ verdict: "unresolvable", inside: false });
    expect(Date.now() - t1).toBeLessThan(2_000);
  });

  test("a ready that arrives past the start bound is a stuck load: its queue is denied", async () => {
    const r = await rule();
    let skew = 0;
    // The real start timer is out of reach (10 min): only the ready can end this load. The clock
    // jumps past the start bound while the worker loads (400 ms), so its ready is a stuck load.
    // How long the load takes on a busy host changes nothing (#1117).
    const startMs = 600_000;
    const paths = client({ entry: LATE_ENTRY, workerData: { ms: 400 }, startMs, now: () => performance.now() + skew });
    const job = { workspace: { real: ws, given: ws }, platform: HOST, guard: guardJob(ruleFor(r, false), "Read", { file_path: join(ws, "a.txt") }) };
    const warm = paths.prewarm();
    const answer = paths.run(job);
    skew = 10 * startMs;
    expect(await warm).toBe(false);
    // `LATE` by identity: a load that crashed would answer the deep-equal `DENIED`.
    expect(await answer).toBe(LATE);
  });

  test("a replacement's start never revives a queued job already past its deadline", async () => {
    const r = await rule();
    let skew = 0;
    const paths = client({ deadlineMs: 300, now: () => performance.now() + skew });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const f = fifo();
    // A blocks; B waits behind it. A's deadline and B's queue bound pass (the clock jumps) before A's timer runs.
    const a = Effect.runPromise(perms.explain(session, blocked(r, f)));
    const b = Effect.runPromise(perms.explain(session, ordinary(r)));
    await until(() => existsSync(`${f}.entered`));
    skew = 2 * QUEUE_MS;
    expect(await a).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(await b).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
  });

  test("the permission engine prewarms the worker when it is built with a real platform", async () => {
    const r = await rule();
    const paths = client();
    let warmed = 0;
    const warm = paths.prewarm.bind(paths);
    paths.prewarm = () => (warmed++, warm());
    providerPermissions({ rules: source, dirOf: () => undefined, platform: hostEnv(), paths });
    expect(warmed, "an injected PathEnv runs in-process: nothing to warm").toBe(0);
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(warmed).toBe(1);
    expect(await warm()).toBe(true);
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow" });
  });

  test("a worker that never says it is ready denies within the deadline, and is replaced", async () => {
    const r = await rule();
    const deadlineMs = 300;
    const paths = client({ entry: SILENT_ENTRY, deadlineMs, startMs: deadlineMs });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    for (let i = 0; i < 2; i++) {
      const t0 = Date.now();
      expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
      expect(Date.now() - t0).toBeLessThan(deadlineMs + 1_000);
      // Terminated (it was only loading), it exits; the next request starts another, bounded alike.
      await until(() => paths.stuck === 0);
    }
  });

  test("a burst of healthy jobs queued behind each other is answered: the deadline counts the run, not the wait (#576)", async () => {
    const r = await rule();
    // Each job takes 300 ms in the worker (`pace-*`); six asked at once wait up to 1.5 s in the queue.
    const paths = client();
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const t0 = Date.now();
    const all = await Promise.all(Array.from({ length: 6 }, (_, i) => Effect.runPromise(perms.explain(session, read(r, { file_path: join(tmp, `pace-${i}`) })))));
    expect(Date.now() - t0).toBeGreaterThan(GUARD_DEADLINE_MS);
    for (const e of all) expect(e).not.toMatchObject({ rule: "cliHome.unresolvable" });
    expect(paths.stuck).toBe(0);
  });

  test("a stuck job is still denied at its deadline from when it starts running (#576)", async () => {
    const r = await rule();
    const paths = client();
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const f = fifo();
    const t0 = Date.now();
    const at = (p: Promise<unknown>) => p.then((e) => ({ e, ms: Date.now() - t0 }));
    // A healthy 300 ms job runs first; the stuck one starts after it and is denied 1 s later.
    const [a, b] = await Promise.all([at(Effect.runPromise(perms.explain(session, read(r, { file_path: join(tmp, "pace-a") })))), at(Effect.runPromise(perms.explain(session, blocked(r, f))))]);
    expect(a.e).not.toMatchObject({ rule: "cliHome.unresolvable" });
    expect(b.e).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(b.ms).toBeGreaterThanOrEqual(a.ms + GUARD_DEADLINE_MS - 20);
    expect(b.ms).toBeLessThan(a.ms + GUARD_DEADLINE_MS + 1_000);
    expect(paths.stuck).toBe(1);
  });

  test("a job that waits in the queue past the queue bound is denied there (#576)", async () => {
    const r = await rule();
    // Three 300 ms jobs at once, a 500 ms queue bound: the third waits at least 600 ms and is denied.
    const queueMs = 500;
    const paths = client({ queueMs });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const t0 = Date.now();
    const at = (p: Promise<unknown>) => p.then((e) => ({ e, ms: Date.now() - t0 }));
    const [a, , c] = await Promise.all(["pace-a", "pace-b", "pace-c"].map((n) => at(Effect.runPromise(perms.explain(session, read(r, { file_path: join(tmp, n) }))))));
    expect(a!.e).not.toMatchObject({ rule: "cliHome.unresolvable" });
    expect(c!.e).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(c!.ms).toBeLessThan(queueMs + 1_500);
    // Never sent to the worker: it was denied while it waited.
    expect(existsSync(join(tmp, "pace-c.entered"))).toBe(false);
    expect(paths.stuck).toBe(0);
  });

  test("a replacement worker never restarts a queued job's bound: a slow home's burst ends at its queue bound (#576 review)", async () => {
    const r = await rule();
    // Each job sleeps 2 s (`drag-*`), past its 200 ms run bound: cut, its worker replaced, again and
    // again (the stuck cap out of the way). The burst's tail is denied by when it was asked.
    const queueMs = 700;
    const paths = client({ deadlineMs: 200, queueMs, stuckMax: 100 });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const t0 = Date.now();
    const all = await Promise.all(Array.from({ length: 8 }, (_, i) => Effect.runPromise(perms.explain(session, read(r, { file_path: join(tmp, `drag-${i}`) }))).then((e) => ({ e, ms: Date.now() - t0 }))));
    for (const x of all) expect(x.e).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(Math.max(...all.map((x) => x.ms))).toBeLessThan(queueMs + 600);
    // The tail never reached a worker.
    expect(existsSync(join(tmp, "drag-7.entered"))).toBe(false);
  });

  test("a full queue denies a new job at once (#576 review)", async () => {
    const r = await rule();
    const paths = client({ queueMax: 2 });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    const ask = (n: string) => Effect.runPromise(perms.explain(session, read(r, { file_path: join(tmp, n) })));
    // One runs, two wait: the queue is full.
    const running = [ask("pace-a"), ask("pace-b"), ask("pace-c")];
    await until(() => existsSync(join(tmp, "pace-a.entered")));
    const t0 = Date.now();
    expect(await ask("pace-d")).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(Date.now() - t0).toBeLessThan(250);
    expect(existsSync(join(tmp, "pace-d.entered"))).toBe(false);
    for (const e of await Promise.all(running)) expect(e).not.toMatchObject({ rule: "cliHome.unresolvable" });
  });

  test("a queued job its caller gives up on leaves the queue (#576 review)", async () => {
    const r = await rule();
    const paths = client();
    expect(await paths.prewarm()).toBe(true);
    const job = (n: string) => ({ workspace: { real: ws, given: ws }, platform: HOST, guard: guardJob(ruleFor(r, false), "Read", { file_path: join(tmp, n) }) });
    const a = paths.run(job("pace-a"));
    const stop = new AbortController();
    const b = paths.run(job("pace-b"), HOST, stop.signal);
    const c = paths.run(job("pace-c"));
    stop.abort();
    expect(await b).toEqual({ verdict: "unresolvable", inside: false });
    expect((await a).verdict).not.toBe("unresolvable");
    expect((await c).verdict).not.toBe("unresolvable");
    expect(existsSync(join(tmp, "pace-b.entered"))).toBe(false);
    // An interrupted decision gives its signal up the same way (`permissions.ts`, `Effect.promise`).
    const d = new AbortController();
    d.abort();
    expect(await paths.run(job("pace-e"), HOST, d.signal)).toEqual({ verdict: "unresolvable", inside: false });
    expect(existsSync(join(tmp, "pace-e.entered"))).toBe(false);
  });

  test("a job carries the request's paths, never its content, to a thread with an empty environment", async () => {
    const r = await rule();
    const SECRET = "sk-ant-SECRET-TOKEN";
    const jobs: PathJob[] = [];
    const paths = client({ entry: ECHO_ENTRY });
    const run = paths.run.bind(paths);
    paths.run = (job, platform) => {
      jobs.push(job);
      return run(job, platform);
    };
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    const at = { workspace: { real: ws, given: ws }, cliHome: r, unconfined: true as const };
    const file = join(ws, "a.txt");
    for (const req of [
      { tool: "Write", input: { file_path: file, content: SECRET } },
      { tool: "Edit", input: { file_path: file, old_string: SECRET, new_string: SECRET } },
      { tool: "MultiEdit", input: { file_path: file, edits: [{ old_string: SECRET, new_string: SECRET }] } },
      { tool: "NotebookEdit", input: { notebook_path: file, new_source: SECRET } },
      { tool: "apply_patch", input: { changes: [{ path: file, kind: { type: "update", move_path: join(ws, "b.txt"), unified_diff: SECRET }, diff: SECRET }] } },
      { tool: "Glob", input: { pattern: "*.txt", path: ws, secret: SECRET } },
      { tool: "WebFetch", input: { url: "https://example.com/", prompt: SECRET } },
    ]) {
      expect(await Effect.runPromise(perms.explain(session, { ...req, ...at })), req.tool).toMatchObject({ decision: expect.any(String) });
    }
    expect(jobs).toHaveLength(7);
    expect(JSON.stringify(jobs)).not.toContain(SECRET);
    // The paths themselves do cross: the guard and the write check need them.
    expect(jobs[4]!.guard!.input).toEqual({ changes: [{ path: file, kind: { move_path: join(ws, "b.txt") } }] });
    expect(jobs[0]!.write!.written).toEqual([file]);
    // What the thread sees: an empty environment, and the job without the content.
    const seen = JSON.parse((await paths.run(jobs[0]!)).folder!) as { env: Record<string, string>; job: unknown };
    expect(seen.env).toEqual({});
    expect(JSON.stringify(seen.job)).not.toContain(SECRET);
  });

  test("the real thread entry on the real platform answers a request, nothing stuck (#576)", async () => {
    const r = await rule();
    // The default entry (`path-worker-thread.ts`) and bounds; only its start bound widened for a busy host.
    const paths = new PathWorker({ startMs: 20_000 });
    clients.push(paths);
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await paths.prewarm()).toBe(true);
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // And judged by the guard, not by a bound: a read into the home is denied by name.
    expect(await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "settings.json") })))).toMatchObject({ decision: "deny", rule: "cliHome" });
    expect(paths.stuck).toBe(0);
  });

  test("the thread's job loads no effect and no @finisher/contracts, which slowed its start (#576)", () => {
    // Every module `path-job.ts` (the thread's one import besides node's) resolves, by a resolve hook in a child node.
    const hook = `data:text/javascript,${encodeURIComponent(`import { registerHooks } from "node:module"; import { writeSync } from "node:fs"; registerHooks({ resolve(s, c, next) { const r = next(s, c); writeSync(1, r.url + "\\n"); return r; } });`)}`;
    const job = new URL("../src/agent/path-job.ts", import.meta.url).href;
    const out = execFileSync(process.execPath, ["--import", hook, "--input-type=module", "-e", `await import(${JSON.stringify(job)});`], { encoding: "utf8" });
    const loaded = out.split("\n").filter((u) => u.startsWith("file:"));
    expect(loaded.length).toBeGreaterThan(3);
    expect(loaded.filter((u) => /node_modules|\/packages\/|\/src\/errors\.ts$/.test(u))).toEqual([]);
  });

  test("close during a load stops the loading worker: it counts no longer, and nothing starts again (#615)", async () => {
    const r = await rule();
    const paths = client({ entry: LATE_ENTRY, workerData: { ms: 5_000 } });
    const loading = paths.prewarm();
    paths.close();
    expect(await loading).toBe(false);
    // Told to terminate, the healthy thread exits at once.
    await until(() => paths.stuck === 0);
    expect(await paths.prewarm()).toBe(false);
    const job = { workspace: { real: ws, given: ws }, platform: HOST, guard: guardJob(ruleFor(r, false), "Read", { file_path: join(ws, "a.txt") }) };
    expect(await paths.run(job)).toEqual({ verdict: "unresolvable", inside: false });
    expect(paths.stuck).toBe(0);
  });

  test("close with a job in flight denies it; a thread blocked in a syscall still counts (#615)", async () => {
    const r = await rule();
    const paths = client({ deadlineMs: 60_000 });
    expect(await paths.prewarm()).toBe(true);
    const f = fifo();
    const job = paths.run({ workspace: { real: ws, given: ws }, platform: HOST, guard: guardJob(ruleFor(r, false), "Read", { file_path: f }) });
    await until(() => existsSync(`${f}.entered`));
    paths.close();
    expect(await job).toEqual({ verdict: "unresolvable", inside: false });
    // `terminate()` cannot stop it inside `open`: it stays counted until its FIFO lets it go.
    expect(paths.stuck).toBe(1);
  });

  /** Runs `lines` (an ES module) in a child node, which exits when it has nothing left to do. */
  async function child(name: string, lines: readonly string[]) {
    const file = join(tmp, `${name}.mjs`);
    writeFileSync(file, lines.join("\n"));
    const p = spawn(process.execPath, [file], { stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    p.stdout.on("data", (d: Buffer) => (out += d.toString()));
    p.stderr.on("data", (d: Buffer) => (err += d.toString()));
    const ended = await new Promise<{ code: number | null; signal: NodeJS.Signals | null } | "hung">((resolve) => {
      const t = setTimeout(() => resolve("hung"), 15_000);
      p.once("exit", (code, signal) => {
        clearTimeout(t);
        resolve({ code, signal });
      });
    });
    if (ended === "hung") p.kill("SIGKILL");
    expect(ended, err).not.toBe("hung");
    return { ended, out, err };
  }
  const src = (p: string) => JSON.stringify(new URL(`../src/agent/${p}`, import.meta.url).href);

  test("a process holding a stuck worker exits", async () => {
    const f = fifo();
    // A child that asks one job (blocked on the FIFO, or not) and then has nothing left to do; an
    // `exit` listener registered after the guard's still runs, with the intended code.
    const run = (block: boolean) =>
      child(`worker-${block}`, [
        `import { writeSync } from "node:fs";`,
        `import { PathWorker } from ${src("path-worker.ts")};`,
        `const w = new PathWorker({ entry: new URL(${JSON.stringify(FIFO_ENTRY.href)}), deadlineMs: 300, startMs: 20000 });`,
        `const keep = setInterval(() => {}, 1000);`,
        `await w.prewarm();`,
        `clearInterval(keep);`,
        `const rule = { home: ${JSON.stringify(home)}, roots: [], prefixes: [], read: [], write: [], credentials: [], credentialDirs: [] };`,
        `const input = ${JSON.stringify({ file_path: block ? f : "a.txt" })};`,
        `const a = await w.run({ workspace: ${JSON.stringify(ws)}, platform: process.platform, guard: { rule, tool: "Read", input } });`,
        `writeSync(1, JSON.stringify({ answer: a, stuck: w.stuck }) + "\\n");`,
        `process.on("exit", (c) => writeSync(1, "later listener " + c + "\\n"));`,
        `process.exitCode = 3;`,
      ]);
    // An idle worker never holds the process: it exits with its own code.
    const idle = await run(false);
    expect(idle.ended).toEqual({ code: 3, signal: null });
    expect(JSON.parse(idle.out.split("\n")[0]!)).toMatchObject({ answer: { verdict: false }, stuck: 0 });
    // Node joins every worker thread at exit, so a stuck one would hold the process forever: it
    // ends by SIGKILL instead, after the later listeners, and says which code it meant.
    const stuck = await run(true);
    const [first, later] = stuck.out.split("\n");
    expect(JSON.parse(first!)).toEqual({ answer: { verdict: "unresolvable", inside: false }, stuck: 1 });
    expect(later).toBe("later listener 3");
    expect(stuck.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(stuck.err).toContain("instead of exit code 3");
    expect(existsSync(`${f}.entered`)).toBe(true);
  }, 45_000);

  test("process.exit during an in-flight job blocked in a syscall ends by SIGKILL, before any deadline", async () => {
    const f = fifo();
    const r = await child("in-flight", [
      `import { existsSync, writeSync } from "node:fs";`,
      `import { PathWorker } from ${src("path-worker.ts")};`,
      `const w = new PathWorker({ entry: new URL(${JSON.stringify(FIFO_ENTRY.href)}), deadlineMs: 60000 });`,
      `const rule = { home: ${JSON.stringify(home)}, roots: [], prefixes: [], read: [], write: [], credentials: [], credentialDirs: [] };`,
      `void w.run({ workspace: ${JSON.stringify(ws)}, platform: process.platform, guard: { rule, tool: "Read", input: { file_path: ${JSON.stringify(f)} } } });`,
      // The handshake: the job is inside the FIFO's open before the exit.
      `while (!existsSync(${JSON.stringify(`${f}.entered`)})) await new Promise((r) => setTimeout(r, 5));`,
      `writeSync(1, "entered " + w.stuck);`,
      `process.exit(3);`,
    ]);
    expect(r.out).toBe("entered 0");
    expect(r.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(r.err).toContain("instead of exit code 3");
  }, 30_000);

  test("process.exit while the worker is blocked loading, a request queued, ends by SIGKILL", async () => {
    const f = fifo();
    const r = await child("loading", [
      `import { existsSync, writeSync } from "node:fs";`,
      `import { PathWorker } from ${src("path-worker.ts")};`,
      `const w = new PathWorker({ entry: new URL(${JSON.stringify(BLOCKED_START_ENTRY.href)}), workerData: { fifo: ${JSON.stringify(f)} }, startMs: 60000 });`,
      `const rule = { home: ${JSON.stringify(home)}, roots: [], prefixes: [], read: [], write: [], credentials: [], credentialDirs: [] };`,
      `void w.run({ workspace: ${JSON.stringify(ws)}, platform: process.platform, guard: { rule, tool: "Read", input: { file_path: "a.txt" } } });`,
      // The handshake: the worker is inside the FIFO's open, before its ready.
      `while (!existsSync(${JSON.stringify(`${f}.entered`)})) await new Promise((r) => setTimeout(r, 5));`,
      `writeSync(1, "loading");`,
      `process.exit(0);`,
    ]);
    expect(r.out).toBe("loading");
    expect(r.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(r.err).toContain("instead of exit code 0");
  }, 30_000);

  test("a process holding a stuck rule-folder resolution exits by SIGKILL, not a hang", async () => {
    const f = fifo();
    // The resolution's `realpath` sits in a libuv pool thread's `open` of the FIFO, which Node joins
    // at exit. Its pending request also keeps the loop alive, so the child exits as finisherd does on
    // a signal or a failure (`runMain`: `process.exit(code)`); a drained loop never comes (`.work`).
    const r = await child("probe", [
      `import { writeSync } from "node:fs";`,
      `import { open } from "node:fs/promises";`,
      `import { hostEnv } from ${src("cli-paths.ts")};`,
      `import { resolveFolders } from ${src("path-folders.ts")};`,
      `const env = { ...hostEnv(), realpathAsync: async (p) => { await (await open(${JSON.stringify(f)}, "r")).close(); return p; } };`,
      `const dir = ${JSON.stringify(ws)};`,
      `writeSync(1, JSON.stringify({ answered: (await resolveFolders(new Set([dir]), env)).get(dir) !== undefined }));`,
      `process.exit(3);`,
    ]);
    expect(JSON.parse(r.out)).toEqual({ answered: false });
    expect(r.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(r.err).toContain("instead of exit code 3");
  }, 30_000);

  test("a graceful exit while the worker loads exits with its code (#615)", async () => {
    // As finisherd's teardown: `quiesce`, then exit. Without it the loading thread counts and the
    // guard ends the process by SIGKILL.
    const r = await child("quiesce-loading", [
      `import { writeSync } from "node:fs";`,
      `import { quiesce } from ${src("exit-guard.ts")};`,
      `import { PathWorker } from ${src("path-worker.ts")};`,
      `const w = new PathWorker({ entry: new URL(${JSON.stringify(LATE_ENTRY.href)}), workerData: { ms: 5000 } });`,
      `void w.prewarm();`,
      `writeSync(1, JSON.stringify({ quiet: await quiesce(), stuck: w.stuck }));`,
      `process.exit(3);`,
    ]);
    expect(JSON.parse(r.out)).toEqual({ quiet: true, stuck: 0 });
    expect(r.ended).toEqual({ code: 3, signal: null });
    expect(r.err).toBe("");
  }, 30_000);

  test("a graceful exit while the worker is blocked loading waits its bound, then ends by SIGKILL (#615)", async () => {
    const f = fifo();
    const r = await child("quiesce-blocked", [
      `import { existsSync, writeSync } from "node:fs";`,
      `import { quiesce } from ${src("exit-guard.ts")};`,
      `import { PathWorker } from ${src("path-worker.ts")};`,
      `const w = new PathWorker({ entry: new URL(${JSON.stringify(BLOCKED_START_ENTRY.href)}), workerData: { fifo: ${JSON.stringify(f)} }, startMs: 60000 });`,
      `void w.prewarm();`,
      `while (!existsSync(${JSON.stringify(`${f}.entered`)})) await new Promise((r) => setTimeout(r, 5));`,
      `const t0 = performance.now();`,
      `const quiet = await quiesce(50);`,
      `writeSync(1, JSON.stringify({ quiet, waited: performance.now() - t0 >= 45, stuck: w.stuck }));`,
      `process.exit(0);`,
    ]);
    expect(JSON.parse(r.out)).toEqual({ quiet: false, waited: true, stuck: 1 });
    expect(r.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(r.err).toContain("instead of exit code 0");
  }, 30_000);

  test("finisherd's teardown stops a path worker still loading: the exit keeps its code (#615)", async () => {
    // `run-serve.ts` `start` with a server that ends at once, right after the prewarm (the real
    // thread entry, which takes tens of milliseconds to load): the teardown quiesces before it
    // exits, so the loading thread never turns exit code 0 into the guard's SIGKILL.
    const r = await child("teardown", [
      `import { Effect } from ${JSON.stringify(import.meta.resolve("effect"))};`,
      `import { pathWorker } from ${src("path-worker.ts")};`,
      `import { start } from ${JSON.stringify(new URL("../src/run-serve.ts", import.meta.url).href)};`,
      `void pathWorker().prewarm();`,
      `start(Effect.void);`,
    ]);
    expect(r.ended, r.err).toEqual({ code: 0, signal: null });
    expect(r.err).not.toContain("SIGKILL");
  }, 30_000);

  test("a graceful exit waits for a healthy running rule-folder resolution (#615)", async () => {
    const r = await child("quiesce-probe", [
      `import { writeSync } from "node:fs";`,
      `import { quiesce } from ${src("exit-guard.ts")};`,
      `import { hostEnv } from ${src("cli-paths.ts")};`,
      `import { resolveFolders } from ${src("path-folders.ts")};`,
      `const env = { ...hostEnv(), realpathAsync: async (p) => { await new Promise((r) => setTimeout(r, 30)); return p; } };`,
      `void resolveFolders(new Set([${JSON.stringify(ws)}]), env);`,
      `writeSync(1, JSON.stringify({ quiet: await quiesce() }));`,
      `process.exit(3);`,
    ]);
    expect(JSON.parse(r.out)).toEqual({ quiet: true });
    expect(r.ended).toEqual({ code: 3, signal: null });
  }, 30_000);
});
