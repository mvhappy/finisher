// Resume (plan 7H Decision 18): a runner killed with SIGKILL at each boundary of a key, then
// resumed, starts each session once, waits for one still running, scores one that ended without
// running it again, and never runs a scored key again. The runner is its own process
// (`drive.fixtures.ts` as a script); its server outlives it, as a real crash leaves it.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { readAttempts } from "./attempts.ts";
import { FIN, FORMAT, killedItself, makeRoot, type ScriptedRun, sessionCount } from "./drive.fixtures.ts";
import { type FakeScriptJson, finCallSteps } from "./harness/fake.ts";
import { readResults } from "./results.ts";
import { runDirOf } from "./server.ts";

const RUNNER = fileURLToPath(new URL("./drive.fixtures.ts", import.meta.url));
const started: string[] = [];

/** Runs the scripted runner once; `crash` names the point it kills itself at. */
function runner(s: ScriptedRun, crash?: string): { status: number | null; signal: string | null; out: string } {
  const file = join(s.root, `opts-${Date.now()}.json`);
  writeFileSync(file, JSON.stringify(s));
  const env = { ...process.env, FIN_TEST_HOOKS: "1", ...(crash ? { FIN_EVAL_TEST_CRASH: crash } : {}) };
  if (!crash) delete env.FIN_EVAL_TEST_CRASH;
  const r = spawnSync(process.execPath, [RUNNER, file], { encoding: "utf8", env, timeout: 150_000 });
  return { status: r.status, signal: r.signal, out: `${r.stdout}${r.stderr}` };
}

/** The run's server pid when it still runs. */
function livePid(runDir: string): number | undefined {
  const file = join(runDir, "server", "server.json");
  if (!existsSync(file)) return undefined;
  const { pid } = JSON.parse(readFileSync(file, "utf8")) as { pid: number };
  try {
    process.kill(pid, 0);
    return pid;
  } catch {
    return undefined;
  }
}

/** A server a killed runner left behind and no resume stopped (a failed test): stop it by its pid. */
function killLeft(runDir: string): void {
  const pid = livePid(runDir);
  if (pid !== undefined) process.kill(pid, "SIGKILL");
}

afterEach(() => {
  for (const runDir of started.splice(0)) if (existsSync(runDir)) killLeft(runDir);
});

function setup(scripts?: Record<string, FakeScriptJson>): ScriptedRun & { cleanup(): void } {
  const { root, cache, tasksDir } = makeRoot([FORMAT]);
  const runDir = runDirOf(root, "2026-11-19", "res");
  started.push(runDir);
  return {
    root,
    cache,
    tasksDir,
    runId: "res",
    runDir,
    tasks: [FORMAT],
    ...(scripts ? { scripts } : {}),
    cleanup: () => {
      killLeft(runDir);
      // Windows releases a stopped server's files a moment after its pid is gone (#488).
      rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    },
  };
}

const results = (s: ScriptedRun) => readResults(join(s.runDir, "runs.jsonl"));
const types = (s: ScriptedRun) => readAttempts(join(s.runDir, "attempts.jsonl")).map((l) => l.type);

describe("a runner that killed itself", () => {
  it("killed_itself_per_os (#488): SIGKILL on POSIX; on Windows no signal and a non-zero exit code", () => {
    expect(killedItself({ status: null, signal: "SIGKILL" }, "linux")).toBe(true);
    expect(killedItself({ status: 0, signal: null }, "linux")).toBe(false);
    expect(killedItself({ status: 1, signal: null }, "linux")).toBe(false);
    expect(killedItself({ status: 1, signal: null }, "win32")).toBe(true);
    expect(killedItself({ status: 0, signal: null }, "win32")).toBe(false);
    expect(killedItself({ status: null, signal: "SIGTERM" }, "win32")).toBe(false);
  });
});

describe("resume after a SIGKILL", () => {
  it("crash_before_start_starts_once: before the start and before its `started` line", async () => {
    for (const point of ["beforeStart", "afterStart"]) {
      const s = setup();
      try {
        const first = runner(s, point);
        expect(killedItself(first), first.out).toBe(true);
        expect(results(s)).toEqual([]);
        expect(types(s)).toEqual(["project", "setup"]);
        const again = runner(s);
        expect(again.status, again.out).toBe(0);
        expect(livePid(s.runDir), "a server left running").toBeUndefined();
        expect(sessionCount(s.runDir), point).toBe(1);
        expect(results(s).map((r) => [r.key, r.score.status, r.score.success])).toEqual([["fake:tiny-format:1", "ok", true]]);
        if (point === "afterStart") expect(again.out).toContain("found its session");
      } finally {
        s.cleanup();
      }
    }
  }, 300_000);

  it("crash_while_running_waits: resume attaches to the live server and waits for the session", async () => {
    // The session sleeps 4 s before its edit: the runner is killed while it runs.
    const slow: FakeScriptJson = {
      name: "slow",
      turns: [[{ returnHeld: 4000 }, ...finCallSteps(FIN, FORMAT.oracle[0]!, "o1")]],
    };
    const s = setup({ [FORMAT.id]: slow });
    try {
      const first = runner(s, "running");
      expect(killedItself(first), first.out).toBe(true);
      expect(types(s)).toEqual(["project", "setup", "started"]);
      const again = runner(s);
      expect(again.status, again.out).toBe(0);
        expect(livePid(s.runDir), "a server left running").toBeUndefined();
      expect(again.out).toContain("attached to the running server");
      expect(sessionCount(s.runDir)).toBe(1);
      expect(results(s).map((r) => [r.key, r.score.status, r.score.success])).toEqual([["fake:tiny-format:1", "ok", true]]);
    } finally {
      s.cleanup();
    }
  }, 300_000);

  it("crash_after_end_scores_without_rerun", async () => {
    const s = setup();
    try {
      const first = runner(s, "afterEnd");
      expect(killedItself(first), first.out).toBe(true);
      expect(results(s)).toEqual([]);
      const again = runner(s);
      expect(again.status, again.out).toBe(0);
        expect(livePid(s.runDir), "a server left running").toBeUndefined();
      expect(sessionCount(s.runDir)).toBe(1);
      expect(results(s).map((r) => [r.key, r.score.success])).toEqual([["fake:tiny-format:1", true]]);
      expect(types(s)).toEqual(["project", "setup", "started", "scored"]);
    } finally {
      s.cleanup();
    }
  }, 300_000);

  it("scored_key_never_rerun: after a full run, and after a crash between the result and its `scored` line", async () => {
    for (const point of [undefined, "afterResult"]) {
      const s = setup();
      try {
        const first = runner(s, point);
        if (point) expect(killedItself(first), first.out).toBe(true);
        else expect(first.status, first.out).toBe(0);
        const before = readFileSync(join(s.runDir, "runs.jsonl"), "utf8");
        const again = runner(s);
        expect(again.status, again.out).toBe(0);
        expect(livePid(s.runDir), "a server left running").toBeUndefined();
        expect(readFileSync(join(s.runDir, "runs.jsonl"), "utf8")).toBe(before);
        expect(sessionCount(s.runDir)).toBe(1);
        expect(types(s).filter((t) => t === "project")).toHaveLength(1);
        // The resume ran nothing, and still stopped the server the killed runner left.
        expect(livePid(s.runDir)).toBeUndefined();
      } finally {
        s.cleanup();
      }
    }
  }, 300_000);
});
