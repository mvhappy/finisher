// The marked sweep (issue #478, `sandbox/marked-sweep.ts`): at a sandbox's close, the processes
// still carrying its marker are killed by pid, each re-checked first; another sandbox's, the
// unmarked, a recycled pid, `finisherd` and its ancestors are spared; the sweep keeps its deadline
// (no signal after it) and a read that fails for want of descriptors is scanned again, never read
// as "no marker". Linux only. The unit cases inject the process table, the re-check and the kill;
// the last one runs real processes.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, onTestFinished, test } from "vitest";
import { assertSessionEnv } from "../src/agent/sandbox-env.ts";
import { type Marked, SCOPE_ENV, type Scan, scanMarked, selfAndAncestors, startOf, sweepMarked } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";

const LINUX = process.platform === "linux";
const marker = () => randomBytes(16).toString("hex");
const done = (hits: Marked[]): Scan => ({ hits, complete: true });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Holds the thread for `ms` (a slow synchronous read). */
const busy = (ms: number) => {
  const end = Date.now() + ms;
  while (Date.now() < end);
};
const errno = (code: string) => Object.assign(new Error(code), { code });
const SAFE = () => ({ pids: new Set([1, 4242]), complete: true });

/** A fake process table: pid → its marker and start time. */
function table(rows: Record<number, { marker?: string; start: string }>) {
  const killed: number[] = [];
  return {
    killed,
    deps: {
      platform: "linux" as const,
      scan: (m: string) =>
        done(
          Object.entries(rows)
            .filter(([pid, r]) => r.marker === m && !killed.includes(Number(pid)))
            .map(([pid, r]) => ({ pid: Number(pid), start: r.start })),
        ),
      recheck: (pid: number, m: string, start: string) => rows[pid]?.marker === m && rows[pid]?.start === start,
      spared: SAFE,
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
    expect(await sweepMarked(m, { ...t.deps, scan: () => done([{ pid: 20, start: "old" }]), budgetMs: 300 })).toEqual([]);
    expect(t.killed).toEqual([]);
  });

  test("sweep_never_kills_self_or_ancestors", async () => {
    const m = marker();
    const self = selfAndAncestors();
    expect(self.pids).toContain(process.pid);
    expect(self.pids).toContain(1);
    if (LINUX) {
      expect(self.complete).toBe(true);
      if (process.ppid > 1) expect(self.pids).toContain(process.ppid);
    }
    const killed: number[] = [];
    const all = [...self.pids, 30];
    await sweepMarked(m, {
      platform: "linux",
      scan: () => done(all.filter((p) => !killed.includes(p)).map((pid) => ({ pid, start: "s" }))),
      recheck: () => true,
      spared: () => self,
      kill: (p) => void killed.push(p),
    });
    expect(killed).toEqual(LINUX ? [30] : expect.any(Array));
    // Nor a group: a pid ≤ 1 (0, -1, a negative group) never reaches the kill.
    const none = table({});
    await sweepMarked(m, { ...none.deps, scan: () => done([0, -1, -30].map((pid) => ({ pid, start: "s" }))), budgetMs: 200 });
    expect(none.killed).toEqual([]);
  });

  test("an incomplete ancestor walk sends no signal", async () => {
    // A walk whose read fails, and one that never reaches pid 1, are incomplete.
    expect(selfAndAncestors(() => {
      throw errno("EMFILE");
    }).complete).toBe(process.ppid <= 1);
    expect(selfAndAncestors((pid) => pid + 1).complete).toBe(process.ppid <= 1);
    const t = table({ 31: { marker: "x", start: "s" } });
    const m = marker();
    await sweepMarked(m, { ...t.deps, scan: () => done([{ pid: 31, start: "s" }]), recheck: () => true, spared: () => ({ pids: new Set([1]), complete: false }), budgetMs: 200 });
    expect(t.killed).toEqual([]);
  });

  test("sweep_stops_after_its_rounds and only on Linux", async () => {
    const m = marker();
    let scans = 0;
    // A process that keeps reappearing (it never dies) ends the sweep after five scans.
    await sweepMarked(m, { platform: "linux", scan: () => (scans++, done([{ pid: 40, start: "s" }])), recheck: () => true, spared: SAFE, kill: () => {} });
    expect(scans).toBe(5);
    const calls: number[] = [];
    const never = { scan: () => done([{ pid: 41, start: "s" }]), recheck: () => true, spared: SAFE, kill: (p: number) => void calls.push(p) };
    expect(await sweepMarked("not-a-marker", { platform: "linux", ...never })).toEqual([]);
    for (const platform of ["darwin", "win32"] as const) {
      expect(await sweepMarked(m, { platform, ...never })).toEqual([]);
      expect(scanMarked(m, platform, { list: () => [41], read: () => `${SCOPE_ENV}=${m}`, start: () => "s" })).toEqual({ hits: [], complete: true });
    }
    expect(calls).toEqual([]);
  });

  test("a slow read keeps the hits before it and reports the scan incomplete", () => {
    const m = marker();
    const killed: number[] = [];
    // A killed process is gone from the table.
    const deps = { list: () => [60, 61, 62], read: (pid: number) => (pid === 61 ? (busy(80), "") : pid === 60 && !killed.includes(60) ? `${SCOPE_ENV}=${m}` : ""), start: () => "s" };
    expect(scanMarked(m, "linux", { ...deps, deadline: Date.now() + 40 })).toEqual({ hits: [{ pid: 60, start: "s" }], complete: false });
    // Within a budget that has room, the marked pid is killed.
    return (async () => {
      await sweepMarked(m, { platform: "linux", scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: SAFE, kill: (p) => void killed.push(p), budgetMs: 1_000 });
      expect(killed).toEqual([60]);
    })();
  });

  test("a re-check that overruns the budget sends no signal", async () => {
    const calls: number[] = [];
    await sweepMarked(marker(), { platform: "linux", scan: () => done([{ pid: 70, start: "s" }]), recheck: () => (busy(70), true), spared: SAFE, kill: (p) => void calls.push(p), budgetMs: 30 });
    expect(calls).toEqual([]);
  });

  test("a read refused for want of descriptors is no miss: scanned again within the budget", async () => {
    const m = marker();
    for (const at of ["environ", "stat", "list"] as const) {
      let first = true;
      const killed: number[] = [];
      const fails = (where: typeof at) => {
        if (where === at && first) {
          first = false;
          throw errno(where === "stat" ? "ENFILE" : "EMFILE");
        }
      };
      const deps = {
        list: () => (fails("list"), [50, 51]),
        read: (pid: number) => (pid === 51 && !killed.includes(51) ? (fails("environ"), `A=1\0${SCOPE_ENV}=${m}\0`) : ""),
        start: (pid: number) => (pid === 51 ? (fails("stat"), "s") : "s"),
      };
      expect(scanMarked(m, "linux", deps), at).toEqual({ hits: [], complete: false });
      first = true;
      await sweepMarked(m, { platform: "linux", scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: SAFE, kill: (p) => void killed.push(p) });
      expect(killed, at).toEqual([51]);
    }
    // Gone or another user's is no reason to scan again.
    for (const code of ["ENOENT", "ESRCH", "EACCES"]) {
      const read = () => {
        throw errno(code);
      };
      expect(scanMarked(m, "linux", { list: () => [52], read, start: () => "s" })).toEqual({ hits: [], complete: true });
    }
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
  const now = processStart(pid);
  return now !== null && (start === undefined || now === start);
}

/** A `setsid sleep` carrying `env`: its pid and start time, killed after the test if it is still that process. */
async function setsidSleep(env: Record<string, string>): Promise<{ pid: number; start: string }> {
  const c = spawn("/bin/sh", ["-c", "setsid sh -c 'echo $$; exec sleep 300 >/dev/null' </dev/null 2>/dev/null &"], { env: { PATH: process.env.PATH ?? "/usr/bin:/bin", ...env }, stdio: ["ignore", "pipe", "ignore"] });
  let out = "";
  c.stdout.on("data", (b: Buffer) => (out += b.toString()));
  await new Promise((r) => c.stdout.once("end", r));
  const pid = Number(out.trim());
  const start = processStart(pid);
  onTestFinished(() => {
    if (start !== null && alive(pid, start)) process.kill(pid, "SIGKILL");
  });
  expect(start).not.toBeNull();
  // Until it has `exec`ed the sleep (the command line is the sleep's).
  for (let n = 0; n < 100 && !readFileSync(`/proc/${pid}/cmdline`, "latin1").startsWith("sleep"); n++) await wait(20);
  return { pid, start: start! };
}

describe.runIf(LINUX)("the marked sweep on Linux", () => {
  test("a setsid process carrying the marker is swept; one with another marker survives", async () => {
    const [mine, theirs] = [marker(), marker()];
    const hit = await setsidSleep({ [SCOPE_ENV]: mine });
    const spared = await setsidSleep({ [SCOPE_ENV]: theirs });
    expect(alive(hit.pid, hit.start) && alive(spared.pid, spared.start)).toBe(true);
    expect(startOf(hit.pid)).toBe(hit.start);
    expect(scanMarked(mine).hits.map((m) => m.pid)).toEqual([hit.pid]);
    expect(await sweepMarked(mine)).toEqual([hit.pid]);
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
    expect(alive(spared.pid, spared.start)).toBe(true);
    expect(scanMarked(mine).hits).toEqual([]);
  });
});
