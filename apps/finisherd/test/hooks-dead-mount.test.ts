// A trusted project's hooks on a mount that does not answer (#781): a dispatch reads the
// project's hooks file and the files its hooks name in the path worker, never on the event loop
// (`hooks/project-read.ts`). Not read in time, a blocking event is refused `HOOK_BLOCKED {reason:
// late}`, an observe event runs without the project's hooks (logged once), and a later dispatch
// under the same stuck mount is refused at once; the session start's hooks warning reads the
// project the same way, and a slow project's observe events never drop another's. The mount is `support/path-worker-dead.ts`'s: any
// call under it blocks on a FIFO (a real syscall), as an offline NFS server's would.
import { execFileSync } from "node:child_process";
import { closeSync, constants, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { auditDetailsValid, type HookEvent, type Principal, type Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { AuditInput } from "../src/control/audit.ts";
import { LATE } from "../src/agent/path-job.ts";
import { PathWorker } from "../src/agent/path-worker.ts";
import type { ProjectTrust } from "../src/agent/rule-store.ts";
import { HookConfig } from "../src/hooks/config.ts";
import { type HookAt, hookBlockedError, type HookEngineDeps, type HookEngineImpl, makeHookEngine } from "../src/hooks/engine.ts";
import { HookSlots } from "../src/hooks/process.ts";

const FAKE = join(import.meta.dirname, "fixtures", "hooks", "fake-hook.mjs");
const DIRECT = () => ({ ...sandboxStatus(), hook: { kind: "disabled" as const, reason: "profileNotReady" as const } });
/** Ids as the audit log takes them (`auditDetailsValid`). */
const P1 = "01m6yfjx51brn5wdjt6gsrsq7g";
const P2 = "01m6yfjx51brn5wdjt6gsrsq7h";
const S1 = "01m6yfjx51brn5wdjt6gsrsq7j";
const AGENT: Principal = { kind: "agent", id: S1, scopes: [], projects: "*", branches: "*", human: false };
const PERSON: Principal = { kind: "local", id: "local", scopes: [], projects: "*", branches: "*", human: true };
const SESSION = { id: S1, projectId: P1, harness: "fake", role: "editor", mode: "draft", rootBranch: "b1" } as unknown as Session;
const at: HookAt = { projectId: P1, principal: AGENT, session: SESSION };
/** A read's bound in these tests (ms). */
const LATE_MS = 400;

const hook = (id: string, event: HookEvent, args: readonly string[], more: Record<string, unknown> = {}) => ({ id, event, run: ["node", "fake-hook.mjs", ...args], file: "fake-hook.mjs", ...more });
const mark = (marker: string) => ["--write", marker];

let tmp: string;
const cleanups: Array<() => Promise<void> | void> = [];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "hooks-dead-")));
});
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

interface Fixture {
  readonly serverData: string;
  readonly dir: string;
  readonly audits: AuditInput[];
  readonly logs: string[];
  readonly config: HookConfig;
  readonly engine: HookEngineImpl;
}

/** Server data, a project folder `P` whose `hooks` are trusted (unless `trust` is false), the user layer's `user`, a config reading through `worker`; `p2` is an untrusted project `Q`. */
function fixture(worker: PathWorker, hooks: unknown[], user: unknown[], over: Partial<HookEngineDeps> = {}, trust = true): Fixture {
  const serverData = join(tmp, "server-data");
  const dir = join(tmp, "nas", "P");
  mkdirSync(join(serverData, "projects", P1), { recursive: true });
  mkdirSync(dir, { recursive: true });
  mkdirSync(join(tmp, "Q"), { recursive: true });
  copyFileSync(FAKE, join(dir, "fake-hook.mjs"));
  copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks: user }));
  writeFileSync(join(dir, "finisher.hooks.json"), JSON.stringify({ hooks }));
  const trusts = new Map<string, ProjectTrust>();
  const config = new HookConfig({ serverData, trustOf: (id) => trusts.get(id), dirOf: (id) => (id === P1 ? dir : id === P2 ? join(tmp, "Q") : undefined), worker, lateMs: LATE_MS });
  // Trusted as listed (read here, on this thread: the mount is dead only to the worker).
  const hooksHash = config.list(P1).hooksHash;
  if (hooksHash === undefined) throw new Error("not trustable");
  if (trust) trusts.set(P1, { projectId: P1, rulesHash: "none", hooksHash, trustedAt: 0, by: "console:owner" });
  const audits: AuditInput[] = [];
  const logs: string[] = [];
  const engine = makeHookEngine({ config, serverData, audit: { append: (a) => void audits.push(a) }, process: { status: DIRECT }, log: (m) => void logs.push(m), ...over });
  cleanups.push(() => engine.close());
  return { serverData, dir, audits, logs, config, engine };
}

/** A path worker whose calls under `dead` block on a FIFO; `mount`: the mount a stuck place is taken as. Released and closed after the test. */
function deadWorker(dead: string, mount: string): PathWorker {
  const fifo = join(tmp, "mount.fifo");
  execFileSync("mkfifo", [fifo]);
  const w = new PathWorker({ entry: new URL("./support/path-worker-dead.ts", import.meta.url), workerData: { dead: [dead], fifo }, mounts: () => [mount], startMs: 20_000 });
  cleanups.push(async () => {
    // The mount answers again: every stuck thread returns and exits.
    const end = Date.now() + 10_000;
    while (w.stuck > 0 && Date.now() < end) {
      try {
        closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
      } catch {
        // No reader waits.
      }
      await new Promise((r) => setTimeout(r, 20));
    }
    w.close();
  });
  return w;
}

const fire = (e: HookEngineImpl, event: HookEvent, a: HookAt = at) => Effect.runPromise(e.fire(event, a, {}));
const hookWarnings = (f: Fixture) => Effect.runPromise(f.config.withWarnings(P1, Effect.succeed({ warnings: [] }))).then((r) => r.warnings);
const LATE_BLOCK = { hook: "project.late", reason: "late", layer: "project", late: true };

describe.skipIf(process.platform === "win32")("a trusted project's hooks on a dead mount (#781)", () => {
  test("the loop keeps turning; a blocking event is refused late, a later one at once; an observe event runs without the project's hooks", { timeout: 30_000 }, async () => {
    const projectRan = join(tmp, "project-ran");
    const userRan = join(tmp, "user-ran");
    const dir = join(tmp, "nas", "P");
    const w = deadWorker(dir, dir);
    const f = fixture(w, [hook("pc", "PreCommand", ["--reply", "allow"]), hook("pj", "JobDone", mark(projectRan))], [hook("uj", "JobDone", mark(userRan))]);
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    cleanups.push(() => clearInterval(tick));
    const out = await fire(f.engine, "PreCommand");
    expect(out).toEqual({ ran: 0, blocked: LATE_BLOCK });
    // The loop turned while the read waited for its bound.
    expect(ticks).toBeGreaterThan(LATE_MS / 10 / 4);
    expect(w.stuck).toBe(1);
    const err = hookBlockedError("PreCommand", out.blocked!);
    expect(err).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "project.late", reason: "late", event: "PreCommand", layer: "project" } });
    expect(err.message).toContain("did not answer in time");
    expect(err.fix).toContain("reachable");
    expect(f.audits).toEqual([expect.objectContaining({ kind: "hook.block", details: expect.objectContaining({ hookId: "project.late", layer: "project", projectId: P1 }) })]);
    // The row as the audit log takes it (never stripped to `{}`).
    expect(auditDetailsValid("hook.block", f.audits[0]!.details ?? {})).toBe(true);
    // Under the same stuck mount: refused at once, no second thread lost.
    const t0 = performance.now();
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
    expect(performance.now() - t0).toBeLessThan(LATE_MS);
    expect(w.stuck).toBe(1);
    // A person's command is not: the project's own hook binds agents only (and its file was never read here).
    expect(await fire(f.engine, "PreCommand", { projectId: P1, principal: PERSON })).toEqual({ ran: 0 });
    // A person's merge is.
    expect(await fire(f.engine, "PreMerge", { projectId: P1, principal: PERSON })).toEqual({ ran: 0, blocked: LATE_BLOCK });
    // A session's start: the hooks warning says the project did not answer; the start stands.
    expect(await hookWarnings(f)).toEqual([expect.objectContaining({ code: "PROJECT_HOOKS_UNTRUSTED", details: { projectId: P1, status: "trusted", reason: "late" } })]);
    // An observe event: the user layer's hook runs, the project's does not; said once.
    f.engine.observe("JobDone", at, {});
    await f.engine.settled();
    expect(existsSync(userRan)).toBe(true);
    expect(existsSync(projectRan)).toBe(false);
    expect(f.logs.filter((l) => l.includes("did not answer in time"))).toHaveLength(1);
  });

  test("a script the hooks name on the dead mount: late too; the next dispatch is refused at once", { timeout: 30_000 }, async () => {
    const dir = join(tmp, "nas", "P");
    const w = deadWorker(join(dir, "fake-hook.mjs"), dir);
    const f = fixture(w, [hook("pc", "PreCommand", ["--reply", "allow"])], []);
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
    expect(w.stuck).toBe(1);
    const t0 = performance.now();
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
    expect(performance.now() - t0).toBeLessThan(LATE_MS);
  });
});

describe.skipIf(process.platform === "win32")("the session start's hooks warning on a dead mount (#781 review)", () => {
  test("an untrusted project's hooks file is read off the loop: late, a warning, the loop turning", { timeout: 30_000 }, async () => {
    const dir = join(tmp, "nas", "P");
    const w = deadWorker(dir, dir);
    const f = fixture(w, [hook("pc", "PreCommand", ["--reply", "allow"])], [], {}, false);
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    cleanups.push(() => clearInterval(tick));
    expect(await hookWarnings(f)).toEqual([expect.objectContaining({ code: "PROJECT_HOOKS_UNTRUSTED", details: { projectId: P1, status: "untrusted", reason: "late" } })]);
    expect(ticks).toBeGreaterThan(LATE_MS / 10 / 4);
  });
});

describe("observe events of a slow project (#781 review)", () => {
  test("each project has its own queue and they take turns: a slow one drops only its own events", { timeout: 60_000 }, async () => {
    const real = new PathWorker();
    cleanups.push(() => real.close());
    // A folder that answers, slowly: every read waits 100 ms.
    const worker = { run: (...a: Parameters<PathWorker["run"]>) => new Promise((r) => setTimeout(r, 100)).then(() => real.run(...a)) } as unknown as PathWorker;
    const log = join(tmp, "ran.log");
    const f = fixture(worker, [], [hook("uj", "JobDone", ["--append", log])]);
    for (let i = 0; i < 300; i++) f.engine.observe("JobDone", at, {});
    for (let i = 0; i < 3; i++) f.engine.observe("JobDone", { projectId: P2, principal: AGENT }, {});
    // The slow project's events past its own 256 are dropped; the other project's are not.
    expect(f.engine.stats().dropped).toBe(300 - 1 - 256);
    const ran = () => (existsSync(log) ? readFileSync(log, "utf8").split("\n").filter((l) => l.includes(`"${P2}"`)).length : 0);
    const t0 = Date.now();
    while (ran() < 3 && Date.now() - t0 < 30_000) await new Promise((r) => setTimeout(r, 50));
    expect(ran()).toBe(3);
    // In turn with the slow project, not behind its 256.
    const p1 = readFileSync(log, "utf8").split("\n").filter((l) => l.includes(`"${P1}"`)).length;
    expect(p1).toBeLessThan(10);
  });
});

describe("a late project and a person's command (#781 review)", () => {
  /** A project whose hooks are read live, then late from `late()` on. */
  function lateLater(hooks: unknown[]) {
    const real = new PathWorker();
    cleanups.push(() => real.close());
    let late = false;
    const worker = { run: (...a: Parameters<PathWorker["run"]>) => (late ? Promise.resolve(LATE) : real.run(...a)) } as unknown as PathWorker;
    return { f: fixture(worker, hooks, []), late: () => void (late = true) };
  }

  test("a principals: all PreCommand hook, last read at the same trusted hash: a person's command is refused late", { timeout: 30_000 }, async () => {
    const { f, late } = lateLater([hook("guard", "PreCommand", ["--reply", "allow"], { principals: "all" })]);
    expect(await fire(f.engine, "PreCommand", { projectId: P1, principal: PERSON })).toEqual({ ran: 1 });
    late();
    expect(await fire(f.engine, "PreCommand", { projectId: P1, principal: PERSON })).toEqual({ ran: 0, blocked: { ...LATE_BLOCK } });
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
  });

  test("an agents-only PreCommand hook: a person's command passes, an agent's is refused, a person's merge is refused", { timeout: 30_000 }, async () => {
    const { f, late } = lateLater([hook("guard", "PreCommand", ["--reply", "allow"])]);
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 1 });
    late();
    expect(await fire(f.engine, "PreCommand", { projectId: P1, principal: PERSON })).toEqual({ ran: 0 });
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
    expect(await fire(f.engine, "PreMerge", { projectId: P1, principal: PERSON })).toEqual({ ran: 0, blocked: LATE_BLOCK });
  });
});

describe("a project hook's re-check before its process starts, late (#781)", () => {
  test("a blocking event is refused late; an observe event's project hook is skipped, logged", { timeout: 30_000 }, async () => {
    const real = new PathWorker();
    cleanups.push(() => real.close());
    let late = false;
    // Late from the moment a hook takes a process slot (after the dispatch's own read).
    const worker = { run: (...a: Parameters<PathWorker["run"]>) => (late ? Promise.resolve(LATE) : real.run(...a)) } as unknown as PathWorker;
    class Gate extends HookSlots {
      override acquire(deadline: number, signal?: AbortSignal) {
        late = true;
        return super.acquire(deadline, signal);
      }
    }
    const projectRan = join(tmp, "project-ran");
    const f = fixture(worker, [hook("pc", "PreCommand", ["--reply", "block:no"]), hook("pj", "JobDone", mark(projectRan))], [], { slots: new Gate() });
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: { hook: "pc", reason: "late", layer: "project", late: true } });
    late = false;
    f.engine.observe("JobDone", at, {});
    await f.engine.settled();
    expect(existsSync(projectRan)).toBe(false);
    expect(f.logs).toContainEqual(expect.stringContaining("the JobDone hook pj (project) did not run: the project's hooks did not answer in time"));
    // Live again: the project's hooks decide exactly as before.
    const g = fixture(real, [hook("pc", "PreCommand", ["--reply", "block:no"])], []);
    expect(await fire(g.engine, "PreCommand")).toEqual({ ran: 1, blocked: { hook: "pc", reason: "no", layer: "project" } });
  });
});
