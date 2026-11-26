// A trusted project's hooks on a mount that does not answer (#781): a dispatch reads the
// project's hooks file and the files its hooks name in the path worker, never on the event loop
// (`hooks/project-read.ts`). Not read in time, a blocking event is refused `HOOK_BLOCKED {reason:
// late}`, an observe event runs without the project's hooks (logged once), and a later dispatch
// under the same stuck mount is refused at once. The mount is `support/path-worker-dead.ts`'s: any
// call under it blocks on a FIFO (a real syscall), as an offline NFS server's would.
import { execFileSync } from "node:child_process";
import { closeSync, constants, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { HookEvent, Principal, Session } from "@finisher/contracts";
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
const AGENT: Principal = { kind: "agent", id: "s1", scopes: [], projects: "*", branches: "*", human: false };
const SESSION = { id: "s1", projectId: "p1", harness: "fake", role: "editor", mode: "draft", rootBranch: "b1" } as unknown as Session;
const at: HookAt = { projectId: "p1", principal: AGENT, session: SESSION };
/** A read's bound in these tests (ms). */
const LATE_MS = 400;

const hook = (id: string, event: HookEvent, args: readonly string[]) => ({ id, event, run: ["node", "fake-hook.mjs", ...args], file: "fake-hook.mjs" });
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
  readonly engine: HookEngineImpl;
}

/** Server data, a project folder `P` whose `hooks` are trusted, the user layer's `user`, a config reading through `worker`. */
function fixture(worker: PathWorker, hooks: unknown[], user: unknown[], over: Partial<HookEngineDeps> = {}): Fixture {
  const serverData = join(tmp, "server-data");
  const dir = join(tmp, "nas", "P");
  mkdirSync(join(serverData, "projects", "p1"), { recursive: true });
  mkdirSync(dir, { recursive: true });
  copyFileSync(FAKE, join(dir, "fake-hook.mjs"));
  copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks: user }));
  writeFileSync(join(dir, "finisher.hooks.json"), JSON.stringify({ hooks }));
  const trusts = new Map<string, ProjectTrust>();
  const config = new HookConfig({ serverData, trustOf: (id) => trusts.get(id), dirOf: (id) => (id === "p1" ? dir : undefined), worker, lateMs: LATE_MS });
  // Trusted as listed (read here, on this thread: the mount is dead only to the worker).
  const hooksHash = config.list("p1").hooksHash;
  if (hooksHash === undefined) throw new Error("not trustable");
  trusts.set("p1", { projectId: "p1", rulesHash: "none", hooksHash, trustedAt: 0, by: "console:owner" });
  const audits: AuditInput[] = [];
  const logs: string[] = [];
  const engine = makeHookEngine({ config, serverData, audit: { append: (a) => void audits.push(a) }, process: { status: DIRECT }, log: (m) => void logs.push(m), ...over });
  cleanups.push(() => engine.close());
  return { serverData, dir, audits, logs, engine };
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

const fire = (e: HookEngineImpl, event: HookEvent) => Effect.runPromise(e.fire(event, at, {}));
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
    expect(f.audits).toEqual([expect.objectContaining({ kind: "hook.block", details: expect.objectContaining({ hookId: "project.late", layer: "project", projectId: "p1" }) })]);
    // Under the same stuck mount: refused at once, no second thread lost.
    const t0 = performance.now();
    expect(await fire(f.engine, "PreCommand")).toEqual({ ran: 0, blocked: LATE_BLOCK });
    expect(performance.now() - t0).toBeLessThan(LATE_MS);
    expect(w.stuck).toBe(1);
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
