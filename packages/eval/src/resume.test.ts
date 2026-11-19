// Resume (plan 7H Decision 18): a runner killed with SIGKILL at each boundary of a key, then
// resumed, starts each session once, waits for one still running, scores one that ended without
// running it again, and never runs a scored key again. The runner is its own process
// (`drive.fixtures.ts` as a script); its server outlives it, as a real crash leaves it.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { readAttempts } from "./attempts.ts";
import { FORMAT, makeRoot, type ScriptedRun, sessionCount } from "./drive.fixtures.ts";
import type { FakeScriptJson } from "./harness/fake.ts";
import { readResults } from "./results.ts";
import { runDirOf } from "./server.ts";

const RUNNER = new URL("./drive.fixtures.ts", import.meta.url).pathname;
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

afterEach(() => {
  // A server a killed runner left behind and no resume stopped (a failed test): stop it by its pid.
  for (const runDir of started.splice(0)) {
    const file = join(runDir, "server", "server.json");
    if (!existsSync(file)) continue;
    try {
      process.kill((JSON.parse(readFileSync(file, "utf8")) as { pid: number }).pid, "SIGKILL");
    } catch {
      // gone
    }
  }
});

function setup(scripts?: Record<string, FakeScriptJson>): ScriptedRun & { cleanup(): void } {
  const { root, cache, tasksDir } = makeRoot([FORMAT]);
  const runDir = runDirOf(root, "2026-11-19", "res");
  started.push(runDir);
  return { root, cache, tasksDir, runId: "res", runDir, tasks: [FORMAT], ...(scripts ? { scripts } : {}), cleanup: () => rmSync(root, { recursive: true, force: true }) };
}

const results = (s: ScriptedRun) => readResults(join(s.runDir, "runs.jsonl"));
const types = (s: ScriptedRun) => readAttempts(join(s.runDir, "attempts.jsonl")).map((l) => l.type);

describe("resume after a SIGKILL", () => {
  it("crash_before_start_starts_once: before the start and before its `started` line", async () => {
    for (const point of ["beforeStart", "afterStart"]) {
      const s = setup();
      try {
        const first = runner(s, point);
        expect(first.signal, first.out).toBe("SIGKILL");
        expect(results(s)).toEqual([]);
        expect(types(s)).toEqual(["project", "setup"]);
        const again = runner(s);
        expect(again.status, again.out).toBe(0);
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
      turns: [[{ returnHeld: 4000 }, { emit: [{ type: "toolStarted", providerId: "o1", tool: "fin", input: { argv: FORMAT.oracle[0] } }] }, { awaitTool: "o1" }]],
    };
    const s = setup({ [FORMAT.id]: slow });
    try {
      const first = runner(s, "running");
      expect(first.signal, first.out).toBe("SIGKILL");
      expect(types(s)).toEqual(["project", "setup", "started"]);
      const again = runner(s);
      expect(again.status, again.out).toBe(0);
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
      expect(first.signal, first.out).toBe("SIGKILL");
      expect(results(s)).toEqual([]);
      const again = runner(s);
      expect(again.status, again.out).toBe(0);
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
        if (point) expect(first.signal, first.out).toBe("SIGKILL");
        else expect(first.status, first.out).toBe(0);
        const before = readFileSync(join(s.runDir, "runs.jsonl"), "utf8");
        const again = runner(s);
        expect(again.status, again.out).toBe(0);
        expect(readFileSync(join(s.runDir, "runs.jsonl"), "utf8")).toBe(before);
        expect(sessionCount(s.runDir)).toBe(1);
        expect(types(s).filter((t) => t === "project")).toHaveLength(1);
      } finally {
        s.cleanup();
      }
    }
  }, 300_000);
});
