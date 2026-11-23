// The marked sweep (issue #478, `sandbox/marked-sweep.ts`): at a sandbox's close, the processes
// still carrying its marker are killed by pid, each re-checked first; another sandbox's, the
// unmarked, a recycled pid, `finisherd` and its ancestors are spared; the whole sweep keeps its
// deadline and every sweep shares one descriptor budget. Linux only. The unit cases inject the
// scanner, the process table and the kill; the last one runs real processes.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, onTestFinished, test } from "vitest";
import { assertSessionEnv } from "../src/agent/sandbox-env.ts";
import { FD_LIMIT, type Marked, SCOPE_ENV, type Scan, scanMarked, selfAndAncestors, sweepMarked } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";

const LINUX = process.platform === "linux";
const marker = () => randomBytes(16).toString("hex");
const done = (hits: Marked[]): Scan => ({ hits, complete: true });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** A fake process table: pid → its marker and start time. */
function table(rows: Record<number, { marker?: string; start: string }>) {
  const killed: number[] = [];
  return {
    killed,
    deps: {
      platform: "linux" as const,
      scan: async (m: string) =>
        done(
          Object.entries(rows)
            .filter(([pid, r]) => r.marker === m && !killed.includes(Number(pid)))
            .map(([pid, r]) => ({ pid: Number(pid), start: r.start })),
        ),
      recheck: (pid: number, m: string, start: string) => rows[pid]?.marker === m && rows[pid]?.start === start,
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
    const got = await sweepMarked(m, { ...t.deps, scan: async () => done([{ pid: 20, start: "old" }]), kill: (p) => void killed.push(p), budgetMs: 300 });
    expect(got).toEqual([]);
    expect(killed).toEqual([]);
  });

  test("sweep_never_kills_self_or_ancestors", async () => {
    const m = marker();
    const killed: number[] = [];
    const self = [...selfAndAncestors()];
    expect(self).toContain(process.pid);
    expect(self).toContain(1);
    if (LINUX && process.ppid > 1) expect(self).toContain(process.ppid);
    const all = [...self, 30];
    await sweepMarked(m, {
      platform: "linux",
      scan: async () => done(all.filter((p) => !killed.includes(p)).map((pid) => ({ pid, start: "s" }))),
      recheck: () => true,
      kill: (p) => void killed.push(p),
    });
    expect(killed).toEqual([30]);
    // Nor a group: a pid ≤ 1 (0, -1, a negative group) never reaches the kill.
    const none: number[] = [];
    await sweepMarked(m, { ...table({}).deps, scan: async () => done([0, -1, -30].map((pid) => ({ pid, start: "s" }))), kill: (p) => void none.push(p), budgetMs: 200 });
    expect(none).toEqual([]);
  });

  test("sweep_stops_after_its_rounds and only on Linux", async () => {
    const m = marker();
    let scans = 0;
    // A process that keeps reappearing (it never dies) ends the sweep after five scans.
    await sweepMarked(m, { platform: "linux", scan: async () => (scans++, done([{ pid: 40, start: "s" }])), recheck: () => true, spared: () => new Set(), kill: () => {} });
    expect(scans).toBe(5);
    const never = { scan: async () => done([{ pid: 41, start: "s" }]), recheck: () => true, kill: () => expect.fail("killed") };
    expect(await sweepMarked("not-a-marker", { platform: "linux", ...never })).toEqual([]);
    for (const platform of ["darwin", "win32"] as const) {
      expect(await sweepMarked(m, { platform, ...never })).toEqual([]);
      expect(await scanMarked(m, platform, { list: async () => [41], read: async () => `${SCOPE_ENV}=${m}` })).toEqual({ hits: [], complete: true });
    }
  });

  test("sweep_keeps_its_deadline: a slow scanner is cut off mid-scan", async () => {
    const m = marker();
    const t0 = Date.now();
    // A scanner that never answers.
    expect(await sweepMarked(m, { platform: "linux", scan: () => new Promise<Scan>(() => {}), budgetMs: 200 })).toEqual([]);
    expect(Date.now() - t0).toBeLessThan(1_000);
    // The real scan over a slow table stops reading at the deadline and says it is incomplete.
    let reads = 0;
    const slow = { list: async () => Array.from({ length: 400 }, (_, n) => 1000 + n), read: async () => (reads++, await wait(50), ""), start: () => "s" };
    const t1 = Date.now();
    const scan = await scanMarked(m, "linux", { ...slow, deadline: Date.now() + 150 });
    expect(Date.now() - t1).toBeLessThan(1_000);
    expect(scan.complete).toBe(false);
    expect(reads).toBeLessThan(400);
  });

  test("a read refused for want of descriptors is no miss: scanned again within the budget", async () => {
    const m = marker();
    let first = true;
    const read = async (pid: number) => {
      if (pid === 51 && first) {
        first = false;
        throw Object.assign(new Error("too many open files"), { code: "EMFILE" });
      }
      return pid === 51 ? `A=1\0${SCOPE_ENV}=${m}\0` : "";
    };
    const deps = { list: async () => [50, 51], read, start: () => "s" };
    expect(await scanMarked(m, "linux", deps)).toEqual({ hits: [], complete: false });
    const killed: number[] = [];
    first = true;
    await sweepMarked(m, { platform: "linux", scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: () => new Set(), kill: (p) => void killed.push(p) });
    expect(killed).toEqual([51]);
  });

  test("concurrent sweeps share one descriptor budget", async () => {
    let now = 0;
    let most = 0;
    const read = async () => {
      most = Math.max(most, ++now);
      await wait(2);
      now--;
      return "";
    };
    const deps = { list: async () => Array.from({ length: 300 }, (_, n) => 2000 + n), read, start: () => "s" };
    const sweep = () => sweepMarked(marker(), { platform: "linux", scan: (m, deadline) => scanMarked(m, "linux", { ...deps, deadline }), budgetMs: 10_000 });
    await Promise.all([sweep(), sweep(), sweep()]);
    expect(most).toBeGreaterThan(1);
    expect(most).toBeLessThanOrEqual(FD_LIMIT);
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

/** Not a zombie and still the process that started at `start` (when given). */
function alive(pid: number, start?: string): boolean {
  try {
    process.kill(pid, 0);
  } catch {
    return false;
  }
  if (LINUX) {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
      if (stat.slice(stat.lastIndexOf(")") + 2).startsWith("Z")) return false;
    } catch {
      return false;
    }
  }
  return start === undefined || processStart(pid) === start;
}

/** A `setsid sleep` carrying `env`: its pid and start time, killed after the test if it is still that process. */
async function setsidSleep(env: Record<string, string>): Promise<{ pid: number; start: string }> {
  const c = spawn("/bin/sh", ["-c", "setsid sh -c 'echo $$; exec sleep 300 >/dev/null' </dev/null 2>/dev/null &"], { env: { PATH: process.env.PATH ?? "/usr/bin:/bin", ...env }, stdio: ["ignore", "pipe", "ignore"] });
  let out = "";
  c.stdout.on("data", (b: Buffer) => (out += b.toString()));
  await new Promise((r) => c.stdout.once("end", r));
  const pid = Number(out.trim());
  let start = processStart(pid);
  for (let n = 0; n < 100 && start === null; n++) {
    await wait(20);
    start = processStart(pid);
  }
  expect(start).not.toBeNull();
  onTestFinished(() => {
    if (alive(pid, start!)) process.kill(pid, "SIGKILL");
  });
  // Until it has `exec`ed the sleep (the command line is the sleep's).
  for (let n = 0; n < 100 && !readFileSync(`/proc/${pid}/cmdline`, "latin1").startsWith("sleep"); n++) await wait(20);
  return { pid, start: start! };
}

describe.runIf(LINUX)("the marked sweep on Linux", () => {
  test("a setsid process carrying the marker is swept; one with another marker survives", async () => {
    const [mine, theirs] = [marker(), marker()];
    const hit = await setsidSleep({ [SCOPE_ENV]: mine });
    const spared = await setsidSleep({ [SCOPE_ENV]: theirs });
    expect(alive(hit.pid) && alive(spared.pid)).toBe(true);
    expect((await scanMarked(mine)).hits.map((m) => m.pid)).toEqual([hit.pid]);
    expect(await sweepMarked(mine)).toEqual([hit.pid]);
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
    expect(alive(spared.pid, spared.start)).toBe(true);
    expect((await scanMarked(mine)).hits).toEqual([]);
  });
});
