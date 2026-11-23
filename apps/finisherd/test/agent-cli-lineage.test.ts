// Does a process descend from a live agent session's CLI process (plan 7D/7E auto modes, Task
// AM-Q6, AM-16)? `agentProcessOf` over a fake process table: the parent walk, the recorded start
// time, a recycled pid, the session's PID namespace (Linux); and the provider records it reads.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type AgentMatch, agentMatchOf, agentProcessOf, cliLineage, type LineageDeps, MAX_WALK } from "../src/agent/cli-lineage.ts";
import { forgetProcess, liveRecords, recordLives, recordProcess } from "../src/agent/provider-pid.ts";
import { processStart } from "../src/sandbox/process-start.ts";

interface Proc {
  readonly ppid: number;
  readonly start: bigint;
  /** The record's format (`processStart`); default `t:<start>`. */
  readonly recorded?: string;
  readonly ns?: string;
}

/** A process table: pid → its parent and start time; the records name sessions' CLI processes. */
function table(procs: Record<number, Proc>, records: Array<{ session: string; pid: number; start: string | null }>, ns?: { own: string; children?: Record<number, string> }) {
  let walked = 0;
  const deps: LineageDeps = {
    records: () => records,
    info: (pid) => {
      walked++;
      const p = procs[pid];
      return p === undefined ? undefined : { ppid: p.ppid, start: p.start };
    },
    startOf: (pid) => {
      const p = procs[pid];
      return p === undefined ? null : (p.recorded ?? `t:${p.start}`);
    },
    ...(ns === undefined
      ? {}
      : { ownNs: ns.own, pidNs: (pid: number) => procs[pid]?.ns ?? ns.own, childNs: (pid: number) => ns.children?.[pid] ?? procs[pid]?.ns ?? ns.own }),
  };
  return { deps, walked: () => walked };
}

// init (1) → finisherd (100) → the CLI (200) → bash (300) → node (400); an unrelated shell (500).
const TREE: Record<number, Proc> = {
  1: { ppid: 0, start: 1n },
  100: { ppid: 1, start: 10n },
  200: { ppid: 100, start: 20n },
  300: { ppid: 200, start: 30n },
  400: { ppid: 300, start: 40n },
  500: { ppid: 1, start: 50n },
};
const CLI = { session: "S1", pid: 200, start: "t:20" };

describe("agentProcessOf", () => {
  test("direct_child_matches", () => {
    expect(agentProcessOf(300, table(TREE, [CLI]).deps)).toBe("S1");
    // The CLI process itself too.
    expect(agentProcessOf(200, table(TREE, [CLI]).deps)).toBe("S1");
  });

  test("grandchild_matches", () => {
    expect(agentProcessOf(400, table(TREE, [CLI]).deps)).toBe("S1");
    // Deeper still, within the walk's bound.
    const deep: Record<number, Proc> = { ...TREE };
    for (let i = 0; i < MAX_WALK - 3; i++) deep[1000 + i] = { ppid: i === 0 ? 400 : 1000 + i - 1, start: 100n + BigInt(i) };
    expect(agentProcessOf(1000 + MAX_WALK - 4, table(deep, [CLI]).deps)).toBe("S1");
  });

  test("unrelated_process_does_not_match", () => {
    expect(agentProcessOf(500, table(TREE, [CLI]).deps)).toBeUndefined();
    // finisherd itself, and the CLI's parent, are not its descendants.
    expect(agentProcessOf(100, table(TREE, [CLI]).deps)).toBeUndefined();
    // No record at all: no walk either.
    const none = table(TREE, []);
    expect(agentProcessOf(400, none.deps)).toBeUndefined();
    expect(none.walked()).toBe(0);
    // A process that is gone.
    expect(agentProcessOf(999, table(TREE, [CLI]).deps)).toBeUndefined();
  });

  test("recycled_pid_does_not_match", () => {
    // The record's process ended and pid 200 now belongs to another process (another start).
    expect(agentProcessOf(400, table(TREE, [{ ...CLI, start: "t:19" }]).deps)).toBeUndefined();
    // A record without a start time is never trusted.
    expect(agentProcessOf(400, table(TREE, [{ ...CLI, start: null }]).deps)).toBeUndefined();
  });

  test("parent_younger_than_child_stops_walk", () => {
    // 600's parent pid 200 was recycled: today's 200 (the CLI) started after 600 did, so it is
    // not 600's parent, and the walk stops there.
    const t = table({ ...TREE, 600: { ppid: 200, start: 15n } }, [CLI]);
    expect(agentProcessOf(600, t.deps)).toBeUndefined();
    // Started in the same tick as its parent: still its child.
    expect(agentProcessOf(700, table({ ...TREE, 700: { ppid: 200, start: 20n } }, [CLI]).deps)).toBe("S1");
  });

  test("the walk is bounded, and a walk that runs out fails closed", () => {
    // Review B2: a chain deeper than the bound is not cleared as unrelated; it counts as an
    // agent's while any session's record lives (the bound only caps the cost).
    const deep: Record<number, Proc> = { ...TREE };
    for (let i = 0; i < MAX_WALK + 5; i++) deep[1000 + i] = { ppid: i === 0 ? 400 : 1000 + i - 1, start: 100n + BigInt(i) };
    const t = table(deep, [CLI]);
    expect(agentMatchOf(1000 + MAX_WALK + 4, t.deps)).toEqual({ unverified: "walkTooDeep" });
    // One walk reads at most `MAX_WALK` processes.
    expect(t.walked()).toBeLessThanOrEqual(MAX_WALK);
    expect(agentProcessOf(1000 + MAX_WALK + 4, t.deps)).toBeUndefined();
    // A loop in a corrupt table ends too, the same way.
    const loop = table({ ...TREE, 10: { ppid: 11, start: 5n }, 11: { ppid: 10, start: 5n } }, [CLI]);
    expect(agentMatchOf(10, loop.deps)).toEqual({ unverified: "walkTooDeep" });
    // With no session recorded, nothing is walked and nothing is refused.
    const none = table(deep, []);
    expect(agentMatchOf(1000 + MAX_WALK + 4, none.deps)).toBeUndefined();
    expect(none.walked()).toBe(0);
  });

  test("peer_gone_fails_closed", () => {
    // Review B1: the process that connected has exited (it may have handed its socket on), or
    // its pid now names another process: its connection is not cleared while a record lives.
    expect(agentMatchOf(999, table(TREE, [CLI]).deps)).toEqual({ unverified: "peerGone" });
    // The start pinned when the connection was accepted: another start, or none read then.
    expect(agentMatchOf(500, table(TREE, [CLI]).deps, 49n)).toEqual({ unverified: "peerGone" });
    expect(agentMatchOf(500, table(TREE, [CLI]).deps, null)).toEqual({ unverified: "peerGone" });
    // The pinned start and the process agree: walked as usual.
    expect(agentMatchOf(500, table(TREE, [CLI]).deps, 50n)).toBeUndefined();
    expect(agentMatchOf(400, table(TREE, [CLI]).deps, 40n)).toEqual(CLI);
    // No session recorded: nothing to refuse.
    expect(agentMatchOf(999, table(TREE, []).deps)).toBeUndefined();
    expect(agentMatchOf(500, table(TREE, []).deps, null)).toBeUndefined();
  });

  test("a walk that runs out still matches by namespace", () => {
    // #252: the namespace fallback comes before `walkTooDeep`, for a chain past the bound and
    // for a loop alike: a peer in the session's PID namespace is that session's.
    const deep: Record<number, Proc> = { ...TREE };
    for (let i = 0; i < MAX_WALK + 5; i++) deep[1000 + i] = { ppid: i === 0 ? 1 : 1000 + i - 1, start: 100n + BigInt(i), ns: "pid:[42]" };
    const ns = { own: "pid:[1]", children: { 200: "pid:[42]" } };
    expect(agentMatchOf(1000 + MAX_WALK + 4, table(deep, [CLI], ns).deps)).toEqual(CLI);
    const loop = { ...TREE, 10: { ppid: 11, start: 5n, ns: "pid:[42]" }, 11: { ppid: 10, start: 5n, ns: "pid:[42]" } };
    expect(agentMatchOf(10, table(loop, [CLI], ns).deps)).toEqual(CLI);
    // Outside the session's namespace the same walks are not cleared.
    expect(agentMatchOf(10, table(loop, [CLI], { own: "pid:[1]", children: { 200: "pid:[43]" } }).deps)).toEqual({ unverified: "walkTooDeep" });
  });

  test("records whose process died refuse nothing", () => {
    // #252: `liveRecords` lists a record until the sweep removes it; a record whose process
    // ended (gone, or its pid another process now) does not make an unverified peer refused.
    const dead = [{ session: "S9", pid: 900, start: "t:90" }];
    expect(agentMatchOf(999, table(TREE, dead).deps)).toBeUndefined();
    expect(agentMatchOf(500, table(TREE, [{ ...CLI, start: "t:19" }]).deps, null)).toBeUndefined();
    const deep: Record<number, Proc> = { ...TREE };
    for (let i = 0; i < MAX_WALK + 5; i++) deep[1000 + i] = { ppid: i === 0 ? 1 : 1000 + i - 1, start: 100n + BigInt(i) };
    expect(agentMatchOf(1000 + MAX_WALK + 4, table(deep, dead).deps)).toBeUndefined();
    // One live record among dead ones is enough to refuse.
    expect(agentMatchOf(999, table(TREE, [...dead, CLI]).deps)).toEqual({ unverified: "peerGone" });
    expect(agentMatchOf(1000 + MAX_WALK + 4, table(deep, [...dead, CLI]).deps)).toEqual({ unverified: "walkTooDeep" });
  });

  test("reparented_parent_is_followed", () => {
    // Review should-fix 1: 300's parent 250 ends during the walk and 300 is re-parented to the
    // CLI (a subreaper, as the Linux launcher is): the walk reads 300 again and follows.
    const procs: Record<number, Proc> = { ...TREE, 250: { ppid: 200, start: 25n }, 300: { ppid: 250, start: 30n } };
    const reads = new Map<number, number>();
    const t = table(procs, [CLI]);
    const deps: LineageDeps = {
      ...t.deps,
      info: (pid) => {
        reads.set(pid, (reads.get(pid) ?? 0) + 1);
        if (pid === 250) return undefined;
        if (pid === 300 && reads.get(300)! > 1) return { ppid: 200, start: 30n };
        return t.deps.info(pid);
      },
    };
    expect(agentProcessOf(400, deps)).toBe("S1");
    // A parent gone with the child not re-parented (yet): the walk ends there, no match.
    const gone: LineageDeps = { ...t.deps, info: (pid) => (pid === 250 ? undefined : t.deps.info(pid)) };
    expect(agentMatchOf(400, gone)).toBeUndefined();
    // #252: the child read again is another process (its pid reused, another start): its
    // parent is not followed.
    const seen = new Map<number, number>();
    const reused: LineageDeps = {
      ...t.deps,
      info: (pid) => {
        seen.set(pid, (seen.get(pid) ?? 0) + 1);
        if (pid === 250) return undefined;
        if (pid === 300 && seen.get(300)! > 1) return { ppid: 200, start: 31n };
        return t.deps.info(pid);
      },
    };
    expect(agentMatchOf(400, reused)).toBeUndefined();
  });

  test("ended_session_no_longer_matches", () => {
    const records = [CLI];
    const t = table(TREE, records);
    const m = agentMatchOf(400, t.deps);
    expect(m).toEqual({ session: "S1", pid: 200, start: "t:20" });
    records.length = 0;
    expect(agentProcessOf(400, t.deps)).toBeUndefined();
  });

  test("pid_namespace_match_linux", () => {
    // 800 left the tree (re-parented to init) but runs in the session's PID namespace.
    const procs = { ...TREE, 800: { ppid: 1, start: 80n, ns: "pid:[42]" } };
    const t = table(procs, [CLI], { own: "pid:[1]", children: { 200: "pid:[42]" } });
    expect(agentProcessOf(800, t.deps)).toBe("S1");
    // A process in finisherd's own namespace is never matched by namespace, even when the
    // session's children share it (no namespace of its own).
    const shared = table({ ...TREE, 800: { ppid: 1, start: 80n } }, [CLI], { own: "pid:[1]" });
    expect(agentProcessOf(800, shared.deps)).toBeUndefined();
    // A record whose process is not the recorded one any more lends no namespace.
    const stale = table(procs, [{ ...CLI, start: "t:19" }], { own: "pid:[1]", children: { 200: "pid:[42]" } });
    expect(agentProcessOf(800, stale.deps)).toBeUndefined();
  });
});

describe("the records it reads", () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), "fin-lineage-"));
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  test("liveRecords lists every session's recorded processes; recordLives follows one", () => {
    for (const s of ["01s1", "01s2", "01s3"]) mkdirSync(join(root, s));
    recordProcess(join(root, "01s1"), "i1", 11, { start: () => "linux:1" });
    recordProcess(join(root, "01s2"), "i2", 22, { start: () => "linux:2" });
    recordProcess(join(root, "01s2"), "i3", 23, { start: () => "linux:3" });
    expect(liveRecords(root).sort((a, b) => a.pid - b.pid)).toEqual([
      { session: "01s1", pid: 11, start: "linux:1" },
      { session: "01s2", pid: 22, start: "linux:2" },
      { session: "01s2", pid: 23, start: "linux:3" },
    ]);
    expect(recordLives(root, { session: "01s2", pid: 22, start: "linux:2" })).toBe(true);
    forgetProcess(join(root, "01s2"), 22);
    expect(recordLives(root, { session: "01s2", pid: 22, start: "linux:2" })).toBe(false);
    expect(recordLives(root, { session: "01s2", pid: 23, start: "linux:9" })).toBe(false);
    expect(recordLives(root, { session: "../01s1", pid: 11, start: "linux:1" })).toBe(false);
    expect(liveRecords(join(root, "missing"))).toEqual([]);
  });

  test("windows_record_has_start", () => {
    // Windows' start is the process's creation time (fin-node's `processInfo`).
    expect(processStart(31, "win32", () => "133456789012345678")).toBe("win32:133456789012345678");
    expect(processStart(31, "win32", () => null)).toBeNull();
    mkdirSync(join(root, "01w"));
    recordProcess(join(root, "01w"), "i1", 31, { platform: "win32", start: () => "win32:133456789012345678" });
    expect(liveRecords(root)).toEqual([{ session: "01w", pid: 31, start: "win32:133456789012345678" }]);
    // A Windows process whose creation time cannot be read is not recorded (it could never be matched).
    expect(() => recordProcess(join(root, "01w"), "i2", 32, { platform: "win32", start: () => null })).toThrow(/start time/);
  });

  test("cliLineage matches this test's own child through the real process table", async () => {
    if (process.platform !== "linux" && process.platform !== "darwin" && process.platform !== "win32") return;
    const { spawn } = await import("node:child_process");
    const child = spawn(process.execPath, ["-e", "setTimeout(() => {}, 30000)"], { stdio: "ignore" });
    try {
      await new Promise((r) => child.once("spawn", r));
      mkdirSync(join(root, "01real"));
      // This process stands in for the session's CLI; its child is the command.
      recordProcess(join(root, "01real"), "i1", process.pid, { start: () => processStart(process.pid) });
      const lineage = cliLineage(root);
      const m = lineage.match(child.pid!) as AgentMatch | undefined;
      expect(m?.session).toBe("01real");
      expect(lineage.lives(m!)).toBe(true);
      expect(lineage.match(process.ppid)).toBeUndefined();
      // The start pinned at accept must still be the process's (review B1).
      const { processInfo } = await import("@finisher/fin-node");
      expect(lineage.match(child.pid!, processInfo(child.pid!)!.start)).toMatchObject({ session: "01real" });
      expect(lineage.match(child.pid!, "1")).toEqual({ unverified: "peerGone" });
      forgetProcess(join(root, "01real"), process.pid);
      expect(lineage.lives(m!)).toBe(false);
      expect(lineage.match(child.pid!)).toBeUndefined();
    } finally {
      child.kill();
    }
  });
});
