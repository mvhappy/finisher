// The marked sweep (issue #478, `sandbox/marked-sweep.ts`): at a sandbox's close, the processes
// still carrying its marker are killed by pid, each re-checked first; another sandbox's, the
// unmarked, a recycled pid, `finisherd` and its ancestors are spared; the sweep keeps its deadline
// (no signal after it; a hit the scan's share confirmed still gets its signal) and a read that
// fails for want of descriptors is scanned again, never read as "no marker". Linux (in finisherd's
// own pid namespace) and macOS (issue #527: environments read through fin-node, never argv). The
// unit cases inject the process table, the re-check and the kill; the last ones run real processes.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { processEnvironment } from "@finisher/fin-node";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, onTestFinished, test } from "vitest";
import { assertSessionEnv } from "../src/agent/sandbox-env.ts";
import { type Marked, procIsOurs, SCAN_SHARE, SCOPE_ENV, type Scan, scanMarked, selfAndAncestors, startOf, sweepMarked } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";

const LINUX = process.platform === "linux";
// A host whose /proc passes the guard (review r4 O3: an older kernel or an inherited /proc skips, correctly).
const SWEEPS = LINUX && procIsOurs();
const marker = () => randomBytes(16).toString("hex");
const done = async (hits: Marked[]): Promise<Scan> => ({ hits, complete: true });
/** Linux, its `/proc` taken as finisherd's own (the namespace check has its own case). */
const LIN = { platform: "linux" as const, ownProc: () => true };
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
      ...LIN,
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
    expect(await sweepMarked(mine, t.deps)).toEqual({ outcome: "swept", killed: [10, 13] });
    expect(t.killed).toEqual([10, 13]);
  });

  test("sweep_skips_recycled_pid", async () => {
    const m = marker();
    // Found with one start time, re-read with another: the pid now names a new process.
    const t = table({ 20: { marker: m, start: "new" } });
    expect(await sweepMarked(m, { ...t.deps, scan: () => done([{ pid: 20, start: "old" }]), budgetMs: 300 })).toEqual({ outcome: "incomplete:deadline", killed: [] });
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
      ...LIN,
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
    expect(await sweepMarked(m, { ...t.deps, scan: () => done([{ pid: 31, start: "s" }]), recheck: () => true, spared: () => ({ pids: new Set([1]), complete: false }), budgetMs: 200 })).toEqual({ outcome: "incomplete:ancestors", killed: [] });
    expect(t.killed).toEqual([]);
  });

  test("sweep_stops_after_its_rounds and only on Linux and macOS", async () => {
    const m = marker();
    let scans = 0;
    // A process that keeps reappearing (it never dies) ends the sweep after five scans.
    expect((await sweepMarked(m, { ...LIN, scan: () => (scans++, done([{ pid: 40, start: "s" }])), recheck: () => true, spared: SAFE, kill: () => {} })).outcome).toBe("incomplete:deadline");
    expect(scans).toBe(5);
    const calls: number[] = [];
    const never = { scan: () => done([{ pid: 41, start: "s" }]), recheck: () => true, spared: SAFE, kill: (p: number) => void calls.push(p) };
    expect(await sweepMarked("not-a-marker", { ...LIN, ...never })).toEqual({ outcome: "none", killed: [] });
    // Nothing marked: a complete empty scan at once.
    expect(await sweepMarked(m, { ...table({}).deps })).toEqual({ outcome: "none", killed: [] });
    expect(await sweepMarked(m, { platform: "win32", ...never })).toEqual({ outcome: "none", killed: [] });
    expect(await scanMarked(m, "win32", { list: () => [41], read: () => `${SCOPE_ENV}=${m}`, start: () => "s" })).toEqual({ hits: [], complete: true });
    expect(calls).toEqual([]);
    // macOS sweeps (issue #527), with no pid-namespace check.
    const ownProc = () => {
      throw new Error("no namespaces on macOS");
    };
    expect(await sweepMarked(m, { platform: "darwin", ownProc, ...never, scan: async () => (calls.length > 0 ? done([]) : done([{ pid: 41, start: "s" }])) })).toEqual({ outcome: "swept", killed: [41] });
    expect(await scanMarked(m, "darwin", { list: () => [41], read: () => `${SCOPE_ENV}=${m}`, start: () => "s" })).toEqual({ hits: [{ pid: 41, start: "s" }], complete: true });
  });

  test("macOS: a process not ours to read (null) is a skip, a marked one with no start no hit", async () => {
    const m = marker();
    const read = (pid: number) => (pid === 60 ? null : `A=1\0${SCOPE_ENV}=${m}`);
    expect(await scanMarked(m, "darwin", { list: () => [60, 61, 62], read, start: (pid) => (pid === 61 ? null : "s") })).toEqual({ hits: [{ pid: 62, start: "s" }], complete: true });
    // A failure other than "not ours" (a thrown read) is no miss: scanned again.
    const fails = () => {
      throw new Error("the process environment cannot be read: ENOMEM");
    };
    expect(await scanMarked(m, "darwin", { list: () => [63], read: fails, start: () => "s" })).toEqual({ hits: [], complete: false });
  });

  test("a slow read keeps the hits before it and reports the scan incomplete", async () => {
    const m = marker();
    const killed: number[] = [];
    // A killed process is gone from the table. The read of 61 takes 80 ms of the sweep's clock (#1026).
    let clock = 0;
    const now = () => clock;
    const deps = { list: () => [60, 61, 62], read: (pid: number) => (pid === 61 ? ((clock += 80), "") : pid === 60 && !killed.includes(60) ? `${SCOPE_ENV}=${m}` : ""), start: () => "s", now };
    expect(await scanMarked(m, "linux", { ...deps, deadline: 40 })).toEqual({ hits: [{ pid: 60, start: "s" }], complete: false, next: 62 });
    // Within a budget that has room, the marked pid is killed.
    await sweepMarked(m, { ...LIN, now, scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: SAFE, kill: (p) => void killed.push(p), budgetMs: 1_000 });
    expect(killed).toEqual([60]);
  });

  test("a hit within the scan's share is still killed after a slow read ends the scan", async () => {
    const m = marker();
    const killed: number[] = [];
    const budgetMs = 200;
    // The read of 81 outlasts the scan's share (120 ms) but not the budget: 80 still gets its signal.
    let clock = 0;
    const now = () => clock;
    const deps = { list: () => [80, 81, 82], read: (pid: number) => (pid === 81 ? ((clock += SCAN_SHARE * budgetMs + 10), "") : pid === 80 && !killed.includes(80) ? `${SCOPE_ENV}=${m}` : ""), start: () => "s", now };
    await sweepMarked(m, { ...LIN, now, scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: SAFE, kill: (p) => void killed.push(p), budgetMs });
    expect(killed).toEqual([80]);
  });

  test("a scan that ends after its deadline is incomplete; the scan yields between reads", async () => {
    const m = marker();
    // The last read ends past the deadline (on the scan's clock, #1026): no "complete" from a late scan.
    let clock = 0;
    expect(await scanMarked(m, "linux", { list: () => [90], read: () => ((clock += 40), ""), start: () => "s", deadline: 20, now: () => clock })).toEqual({ hits: [], complete: false });
    // A timer due during a long scan fires before the scan ends: the scan yields to the event loop.
    let fired = false;
    setTimeout(() => (fired = true), 0);
    let firedDuring = false;
    const pids = Array.from({ length: 64 * 20 }, (_, n) => 1000 + n);
    const last = pids.at(-1)!;
    await scanMarked(m, "linux", {
      list: () => pids,
      read: (pid) => {
        if (fired && pid < last) firedDuring = true;
        if (pid % 64 === 0) busy(2);
        return "";
      },
      start: () => "s",
    });
    expect(firedDuring).toBe(true);
  });

  test("a /proc of another pid namespace is never scanned", async () => {
    const root = mkdtempSync(join(tmpdir(), "marked-proc-"));
    onTestFinished(() => rmSync(root, { recursive: true, force: true }));
    // Its `self` names another pid than finisherd's.
    symlinkOrSkip(String(process.pid + 1), join(root, "self"), false);
    mkdirSync(join(root, String(process.pid)));
    expect(procIsOurs(root)).toBe(false);
    // Unreadable: not ours either.
    expect(procIsOurs(join(root, "missing"))).toBe(false);
    if (SWEEPS) expect(procIsOurs()).toBe(true);
    let scans = 0;
    const calls: number[] = [];
    const got = await sweepMarked(marker(), { platform: "linux", root, scan: async () => (scans++, done([{ pid: 95, start: "s" }])), recheck: () => true, spared: SAFE, kill: (p) => void calls.push(p) });
    expect([got, scans, calls]).toEqual([{ outcome: "skipped:notOurNamespace", killed: [] }, 0, []]);
  });

  test("a nested namespace whose pid equals finisherd's is not ours (NStgid)", async () => {
    // `self` is finisherd's pid and the namespace links agree, but `NStgid` shows two levels.
    const fake = (nstgid: string) => {
      const root = mkdtempSync(join(tmpdir(), "marked-proc-"));
      onTestFinished(() => rmSync(root, { recursive: true, force: true }));
      const own = join(root, String(process.pid));
      mkdirSync(join(own, "ns"), { recursive: true });
      symlinkOrSkip(String(process.pid), join(root, "self"), false);
      symlinkOrSkip("pid:[4026531836]", join(own, "ns", "pid"), false);
      writeFileSync(join(own, "status"), `Name:\tnode\nTgid:\t${process.pid}\n${nstgid}`);
      return root;
    };
    const nested = fake(`NStgid:\t${process.pid}\t${process.pid}\n`);
    expect(procIsOurs(nested)).toBe(false);
    // No `NStgid` (a kernel before 4.1): not ours either; one level that is finisherd's: ours.
    expect(procIsOurs(fake(""))).toBe(false);
    expect(procIsOurs(fake(`NStgid:\t${process.pid}\n`))).toBe(true);
    let scans = 0;
    const calls: number[] = [];
    const got = await sweepMarked(marker(), { platform: "linux", root: nested, scan: async () => (scans++, done([{ pid: 103, start: "s" }])), recheck: () => true, spared: SAFE, kill: (p) => void calls.push(p) });
    expect([got, scans, calls]).toEqual([{ outcome: "skipped:notOurNamespace", killed: [] }, 0, []]);
  });

  test("a retry resumes where the last scan was cut off: a slow prefix does not hide a marked pid", async () => {
    const m = marker();
    const killed: number[] = [];
    // Ten slow pids (40 ms each, on the sweep's own clock: #1026, never the host's) before the
    // marked one: the first scan's share (360 ms of 600) ends at 109; the retry starts at the cut,
    // finds 110 at once, and still has time to kill.
    let clock = 0;
    const now = () => clock;
    const deps = {
      list: () => [100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110],
      read: (pid: number) => (pid === 110 ? (killed.includes(110) ? "" : `${SCOPE_ENV}=${m}`) : ((clock += 40), "")),
      start: () => "s",
      now,
    };
    const froms: Array<number | undefined> = [];
    const got = await sweepMarked(m, {
      ...LIN,
      now,
      scan: (mm, deadline, from) => (froms.push(from), scanMarked(mm, "linux", { ...deps, deadline, ...(from === undefined ? {} : { from }) })),
      recheck: () => true,
      spared: SAFE,
      kill: (p) => void killed.push(p),
      budgetMs: 600,
    });
    expect(killed).toEqual([110]);
    expect(got.killed).toEqual([110]);
    expect(froms.slice(0, 2)).toEqual([undefined, 109]);
    // The resumed order wraps around.
    const order: number[] = [];
    await scanMarked(m, "linux", { list: () => [1, 2, 3, 4], read: (pid) => (order.push(pid), ""), start: () => "s", from: 3 });
    expect(order).toEqual([3, 4, 1, 2]);
    // In numeric order, whatever order /proc lists in (review r4 O1: [1, 10, 2] from 2 visits 2 next).
    const unsorted: number[] = [];
    await scanMarked(m, "linux", { list: () => [1, 10, 2], read: (pid) => (unsorted.push(pid), ""), start: () => "s", from: 2 });
    expect(unsorted).toEqual([2, 10, 1]);
  });

  test("a re-check that overruns the budget sends no signal", async () => {
    const calls: number[] = [];
    expect((await sweepMarked(marker(), { ...LIN, scan: () => done([{ pid: 70, start: "s" }]), recheck: () => (busy(70), true), spared: SAFE, kill: (p) => void calls.push(p), budgetMs: 30 })).outcome).toBe("incomplete:deadline");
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
      expect(await scanMarked(m, "linux", deps), at).toEqual({ hits: [], complete: false });
      first = true;
      await sweepMarked(m, { ...LIN, scan: (mm, deadline) => scanMarked(mm, "linux", { ...deps, deadline }), recheck: () => true, spared: SAFE, kill: (p) => void killed.push(p) });
      expect(killed, at).toEqual([51]);
    }
    // `stat` refused once `environ` matched (`EACCES` too) is scanned again; `environ` refused is a skip.
    const eacces = () => {
      throw errno("EACCES");
    };
    expect(await scanMarked(m, "linux", { list: () => [53], read: () => `${SCOPE_ENV}=${m}`, start: eacces })).toEqual({ hits: [], complete: false });
    // Gone or another user's is no reason to scan again.
    for (const code of ["ENOENT", "ESRCH", "EACCES"]) {
      const read = () => {
        throw errno(code);
      };
      expect(await scanMarked(m, "linux", { list: () => [52], read, start: () => "s" })).toEqual({ hits: [], complete: true });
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

describe.runIf(SWEEPS)("the marked sweep on Linux", () => {
  test("a setsid process carrying the marker is swept; one with another marker survives", async () => {
    const [mine, theirs] = [marker(), marker()];
    const hit = await setsidSleep({ [SCOPE_ENV]: mine });
    const spared = await setsidSleep({ [SCOPE_ENV]: theirs });
    expect(alive(hit.pid, hit.start) && alive(spared.pid, spared.start)).toBe(true);
    expect(startOf(hit.pid)).toBe(hit.start);
    expect((await scanMarked(mine)).hits.map((m) => m.pid)).toEqual([hit.pid]);
    expect(await sweepMarked(mine)).toEqual({ outcome: "swept", killed: [hit.pid] });
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
    expect(alive(spared.pid, spared.start)).toBe(true);
    expect((await scanMarked(mine)).hits).toEqual([]);
  });
});

/**
 * A `setsid` node (a third-party binary: macOS 27 hides a platform binary's environment) with
 * `env` and `args`: its pid and start time, killed after the test if it is still that process.
 */
async function setsidNode(env: Record<string, string>, args: readonly string[] = []): Promise<{ pid: number; start: string }> {
  const fork = "use POSIX; my $p = fork(); if (!$p) { POSIX::setsid(); open STDIN, '<', '/dev/null'; open STDOUT, '>', '/dev/null'; open STDERR, '>', '/dev/null'; exec @ARGV; exit 127 } print \"$p\\n\";";
  const c = spawn("/usr/bin/perl", ["-e", fork, process.execPath, "-e", "setTimeout(() => {}, 300000)", ...args], { env: { PATH: "/usr/bin:/bin", FIN_TEST_READY: "1", ...env }, stdio: ["ignore", "pipe", "ignore"] });
  let out = "";
  c.stdout.on("data", (b: Buffer) => (out += b.toString()));
  await new Promise((r) => c.stdout.once("end", r));
  const pid = Number(out.trim());
  expect(Number.isInteger(pid) && pid > 1).toBe(true);
  // Until it has `exec`ed node (perl's own environment is a platform binary's: hidden). A read
  // mid-exec may fail (the kernel's EIO): not yet.
  const ready = (): boolean => {
    try {
      return (processEnvironment(pid) ?? []).includes("FIN_TEST_READY=1");
    } catch {
      return false;
    }
  };
  for (let n = 0; n < 250 && !ready(); n++) await wait(20);
  const start = processStart(pid);
  onTestFinished(() => {
    if (start !== null && alive(pid, start)) process.kill(pid, "SIGKILL");
  });
  expect(start).not.toBeNull();
  expect(ready()).toBe(true);
  return { pid, start: start! };
}

describe.runIf(process.platform === "darwin")("the marked sweep on macOS", () => {
  test("a setsid escapee whose environment carries the marker is swept; the marker as an argument is not", async () => {
    const [mine, theirs] = [marker(), marker()];
    const hit = await setsidNode({ [SCOPE_ENV]: mine });
    // The marker's entry as its argument only, and another sandbox's in its environment.
    const argOnly = await setsidNode({ [SCOPE_ENV]: theirs }, [`${SCOPE_ENV}=${mine}`]);
    const plain = await setsidNode({}, [`${SCOPE_ENV}=${mine}`]);
    expect(processEnvironment(argOnly.pid)).not.toContain(`${SCOPE_ENV}=${mine}`);
    expect((await scanMarked(mine)).hits.map((m) => m.pid)).toEqual([hit.pid]);
    expect(await sweepMarked(mine)).toEqual({ outcome: "swept", killed: [hit.pid] });
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
    expect(alive(argOnly.pid, argOnly.start) && alive(plain.pid, plain.start)).toBe(true);
    expect((await scanMarked(mine)).hits).toEqual([]);
    expect((await scanMarked(theirs)).hits.map((m) => m.pid)).toEqual([argOnly.pid]);
  });
});
