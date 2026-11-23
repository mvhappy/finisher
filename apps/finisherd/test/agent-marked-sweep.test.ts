// The marked sweep (issue #478, `sandbox/marked-sweep.ts`): at a sandbox's close, the processes
// still carrying its marker are killed by pid, each re-checked first; another sandbox's, the
// unmarked, a recycled pid, `finisherd` and its ancestors are spared. The unit cases inject the
// scanner and the kill; the Linux ones run real processes.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { describe, expect, test } from "vitest";
import { assertSessionEnv } from "../src/agent/sandbox-env.ts";
import { type Marked, SCOPE_ENV, scanMarked, selfAndAncestors, sweepMarked } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";

const marker = () => randomBytes(16).toString("hex");

/** A fake process table: pid → its marker and start time. */
function table(rows: Record<number, { marker?: string; start: string }>) {
  const killed: number[] = [];
  return {
    killed,
    deps: {
      platform: "linux" as const,
      scan: async (m: string): Promise<Marked[]> =>
        Object.entries(rows)
          .filter(([pid, r]) => r.marker === m && !killed.includes(Number(pid)))
          .map(([pid, r]) => ({ pid: Number(pid), start: r.start })),
      recheck: async (pid: number, m: string, start: string) => rows[pid]?.marker === m && rows[pid]?.start === start,
      spared: () => new Set([1, 4242]),
      kill: (pid: number) => void killed.push(pid),
    },
  };
}

describe("the marked sweep", () => {
  test("sweep_spares_other_box_and_unmarked", async () => {
    const [mine, theirs] = [marker(), marker()];
    const t = table({ 10: { marker: mine, start: "a" }, 11: { marker: theirs, start: "b" }, 12: { start: "c" }, 13: { marker: mine, start: "d" } });
    expect(await sweepMarked(mine, t.deps)).toEqual([10, 13]);
    expect(t.killed).toEqual([10, 13]);
  });

  test("sweep_skips_recycled_pid", async () => {
    const m = marker();
    // Found with one start time, re-read with another: the pid now names a new process.
    const t = table({ 20: { marker: m, start: "new" } });
    const killed: number[] = [];
    const got = await sweepMarked(m, { ...t.deps, scan: async () => [{ pid: 20, start: "old" }], kill: (p) => void killed.push(p), budgetMs: 300 });
    expect(got).toEqual([]);
    expect(killed).toEqual([]);
  });

  test("sweep_never_kills_self_or_ancestors", async () => {
    const m = marker();
    const killed: number[] = [];
    const self = [...selfAndAncestors()];
    expect(self).toContain(process.pid);
    expect(self).toContain(1);
    if (process.platform === "linux" && process.ppid > 1) expect(self).toContain(process.ppid);
    const all = [...self, 30];
    await sweepMarked(m, {
      platform: "linux",
      scan: async () => all.filter((p) => !killed.includes(p)).map((pid) => ({ pid, start: "s" })),
      recheck: async () => true,
      kill: (p) => void killed.push(p),
    });
    expect(killed).toEqual([30]);
    // Nor a group: a pid ≤ 1 (0, -1, a negative group) never reaches the kill.
    const none: number[] = [];
    await sweepMarked(m, { ...table({}).deps, scan: async () => [0, -1, -30].map((pid) => ({ pid, start: "s" })), kill: (p) => void none.push(p), budgetMs: 200 });
    expect(none).toEqual([]);
  });

  test("sweep_stops_after_its_rounds", async () => {
    const m = marker();
    let scans = 0;
    // A process that keeps reappearing (it never dies) ends the sweep after five scans.
    await sweepMarked(m, { platform: "linux", scan: async () => (scans++, [{ pid: 40, start: "s" }]), recheck: async () => true, spared: () => new Set(), kill: () => {} });
    expect(scans).toBe(5);
    expect(await sweepMarked("not-a-marker", { platform: "linux", scan: async () => [{ pid: 41, start: "s" }], kill: () => expect.fail("killed") })).toEqual([]);
    expect(await sweepMarked(m, { platform: "win32", scan: async () => [{ pid: 41, start: "s" }], kill: () => expect.fail("killed") })).toEqual([]);
  });

  test("the session environment admits the marker only with its shape", () => {
    // Through the shape check alone (no `expect`): the value is held to 32 lowercase hex.
    const fail = (v: string) => {
      try {
        assertSessionEnv({ [SCOPE_ENV]: v }, { id: "01S0000000000000000000000A", harness: "fake" });
        return undefined;
      } catch (e) {
        return (e as { details?: { name?: string; reason?: string } }).details;
      }
    };
    expect(fail("XYZ")).toEqual({ sessionId: "01S0000000000000000000000A", name: SCOPE_ENV, reason: "a wrong value" });
    // A good marker passes its own check and fails later on what the environment lacks.
    expect(fail(marker())?.name).not.toBe(SCOPE_ENV);
  });
});

/** Starts `sh -c 'exec setsid sleep 300'`-like processes carrying `env`; returns the sleeper's pid. */
async function setsidSleep(env: Record<string, string>): Promise<number> {
  const c = spawn("/bin/sh", ["-c", "setsid sh -c 'echo $$; exec sleep 300 >/dev/null' </dev/null 2>/dev/null &"], { env: { PATH: process.env.PATH ?? "/usr/bin:/bin", ...env }, stdio: ["ignore", "pipe", "ignore"] });
  let out = "";
  c.stdout.on("data", (b: Buffer) => (out += b.toString()));
  await new Promise((r) => c.stdout.once("end", r));
  const pid = Number(out.trim());
  // Until it has `exec`ed the sleep (its environment readable, its start time set).
  for (let n = 0; n < 100 && processStart(pid) === null; n++) await new Promise((r) => setTimeout(r, 20));
  return pid;
}

const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return processStart(pid) !== null;
  } catch {
    return false;
  }
};

describe.runIf(process.platform === "linux")("the marked sweep on Linux", () => {
  test("a setsid process carrying the marker is swept; one with another marker survives", async () => {
    const [mine, theirs] = [marker(), marker()];
    const [hit, spared] = [await setsidSleep({ [SCOPE_ENV]: mine }), await setsidSleep({ [SCOPE_ENV]: theirs })];
    try {
      expect(alive(hit) && alive(spared)).toBe(true);
      expect((await scanMarked(mine)).map((m) => m.pid)).toEqual([hit]);
      expect(await sweepMarked(mine)).toEqual([hit]);
      for (let n = 0; n < 250 && alive(hit); n++) await new Promise((r) => setTimeout(r, 20));
      expect(alive(hit)).toBe(false);
      expect(alive(spared)).toBe(true);
      expect(await scanMarked(mine)).toEqual([]);
    } finally {
      for (const p of [hit, spared]) if (alive(p)) process.kill(p, "SIGKILL");
    }
  });
});
