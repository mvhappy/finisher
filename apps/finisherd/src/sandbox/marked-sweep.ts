// The marked sweep (issue #478; plan 7E `native_command_orphan_swept`): every sandbox carries a
// marker of its own in its environment (`SCOPE_ENV`, 32 hex characters per opened sandbox, never
// per session: a replaced instance's sandbox may close after its successor opened), which every
// process it starts inherits, a command a CLI runs for itself among them. Without the launcher
// (`direct`) nothing reaps a process that left its group (`setsid`); at the sandbox's close this
// finds the processes still carrying its marker and kills each by pid. It starts nothing.
// - **Linux only**, and synchronous: `/proc` is in memory, so the scan reads it one descriptor at
//   a time (`readdirSync`, then each pid's `environ`, the exact NUL-delimited entry, and `stat`),
//   a few milliseconds per close, with nothing left in flight after it. A process that is gone
//   (`ENOENT`, `ESRCH`) or another user's (`EACCES`) is not a hit; any other failure (`EMFILE`,
//   `ENFILE`, …) of the listing or of a read makes the scan incomplete, scanned again within the
//   budget, never "no marker".
// - **macOS:** nothing. `ps -E` prints argv and environment in one column, so a process with the
//   marker as an argument would match; direct mode there keeps the escape until a structured
//   environment read exists (`KERN_PROCARGS2` through fin-node).
// - **Windows:** nothing (stream W1 owns Windows: the launcher's job object).
// **The marker is no secret, and grants nothing.** It sits in the Codex app server's argv
// (`shell_environment_policy.set`), readable by any process of the same user. Under direct mode
// every session process is an unconfined process of that user, able to signal any process the
// sweep could reach itself: a copied marker only gets killed a process the copier started (or
// could kill anyway). The sweep cleans up escapees; it is no authority boundary.
// A hit is killed only when, re-read synchronously right before the signal, it still has the
// marker and the same start time, and the deadline (2 s) has not passed after that re-read. That
// narrows a pid recycled in between to the instant between the re-read and `kill`; it does not
// close it: Node has no pidfd (as with `agent/provider-pid.ts`'s sweep). Never signalled:
// `finisherd`'s pid, pid 1 and the ancestors of a complete walk of `finisherd`'s parents (at most
// 64 hops, ending at pid 1); a walk that is incomplete (a read failed, too deep) sends no signal
// that round. Never a group (a negative pid). **Residual:** the deadline is checked before each
// pid, so a single read that blocks (a process in `D` state holding its memory map's lock) holds
// the close for as long as it blocks.
import { readdirSync, readFileSync } from "node:fs";

/** The marker's name in a sandbox's environment. */
export const SCOPE_ENV = "FIN_SANDBOX_SCOPE";

/** A marker's value: 32 lowercase hex characters (`randomBytes(16)`). */
export const SCOPE_VALUE = /^[0-9a-f]{32}$/;

/** One process carrying a marker, with its start time (`startOf`) when it was found. */
export interface Marked {
  readonly pid: number;
  readonly start: string;
}

/** A scan's hits; `complete: false` when some process could not be read (or the deadline passed). */
export interface Scan {
  readonly hits: readonly Marked[];
  readonly complete: boolean;
}

/** The process table a scan reads, each throwing what `/proc` throws (tests inject them). */
export interface ScanDeps {
  readonly deadline?: number;
  readonly list?: () => readonly number[];
  /** `pid`'s environment, NUL-delimited. */
  readonly read?: (pid: number) => string;
  /** `pid`'s start time (`startOf`). */
  readonly start?: (pid: number) => string | null;
}

/** The process is gone or another user's: not a hit, and no reason to scan again. */
const notOurs = (e: unknown) => ["ENOENT", "ESRCH", "EACCES"].includes((e as NodeJS.ErrnoException).code ?? "");

const entryOf = (marker: string) => `${SCOPE_ENV}=${marker}`;
const readEnviron = (pid: number) => readFileSync(`/proc/${pid}/environ`, "latin1");

/**
 * `pid`'s start time from `/proc/<pid>/stat` (the format of `processStart`'s Linux reading),
 * null for a zombie; throws what the read throws (unlike `processStart`, which hides it).
 */
export function startOf(pid: number): string | null {
  const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
  // After the command name (which may hold spaces and parentheses): the state is field 3, the start time field 22.
  const f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
  return f[0] === "Z" || f[0] === "X" || f[19] === undefined ? null : `linux:${f[19]}`;
}

/** The processes whose environment holds `marker` (module docs); none off Linux. */
export function scanMarked(marker: string, platform: NodeJS.Platform = process.platform, deps: ScanDeps = {}): Scan {
  if (platform !== "linux" || !SCOPE_VALUE.test(marker)) return { hits: [], complete: true };
  const deadline = deps.deadline ?? Number.POSITIVE_INFINITY;
  const list = deps.list ?? (() => readdirSync("/proc").filter((n) => /^\d+$/.test(n)).map(Number));
  const read = deps.read ?? readEnviron;
  const start = deps.start ?? startOf;
  let pids: readonly number[];
  try {
    pids = list();
  } catch {
    return { hits: [], complete: false };
  }
  const entry = entryOf(marker);
  const hits: Marked[] = [];
  let complete = true;
  for (const pid of pids) {
    if (Date.now() >= deadline) return { hits, complete: false };
    try {
      if (!read(pid).split("\0").includes(entry)) continue;
      const s = start(pid);
      if (s !== null) hits.push({ pid, start: s });
    } catch (e) {
      if (!notOurs(e)) complete = false;
    }
  }
  return { hits, complete };
}

/** Whether `pid` still carries `marker` and started at `start` (Linux; any failure: no). */
export function stillMarked(pid: number, marker: string, start: string): boolean {
  try {
    return readEnviron(pid).split("\0").includes(entryOf(marker)) && startOf(pid) === start;
  } catch {
    return false;
  }
}

/** The pids never signalled; `complete: false` when the walk did not reach pid 1. */
export interface Spared {
  readonly pids: ReadonlySet<number>;
  readonly complete: boolean;
}

/** `pid`'s parent from `/proc/<pid>/stat`; throws what the read throws. */
const parentOf = (pid: number) => {
  const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
  return Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]);
};

/**
 * `finisherd`'s pid, pid 1 and the ancestors between them (module docs). Walked per sweep, not
 * once at load: a parent that exits (a daemonizing launcher) reparents `finisherd`.
 */
export function selfAndAncestors(parent: (pid: number) => number = parentOf): Spared {
  const pids = new Set<number>([1, process.pid]);
  let pid = process.ppid;
  for (let n = 0; n < 64; n++) {
    // 0: the parent is outside this pid namespace, the walk's end as pid 1 is.
    if (pid === 1 || pid === 0) return { pids, complete: true };
    if (!Number.isInteger(pid) || pid < 0 || pids.has(pid)) return { pids, complete: false };
    pids.add(pid);
    try {
      pid = parent(pid);
    } catch {
      return { pids, complete: false };
    }
  }
  return { pids, complete: false };
}

/** What the sweep reads and signals (tests inject them). */
export interface SweepDeps {
  readonly platform?: NodeJS.Platform;
  /** The processes carrying `marker`, read by `deadline` (default `scanMarked`). */
  readonly scan?: (marker: string, deadline: number) => Scan;
  /** The synchronous re-check right before the kill (default `stillMarked`). */
  readonly recheck?: (pid: number, marker: string, start: string) => boolean;
  /** The pids never signalled (default `selfAndAncestors`). */
  readonly spared?: () => Spared;
  readonly kill?: (pid: number) => void;
  readonly rounds?: number;
  readonly budgetMs?: number;
}

/**
 * Kills (`SIGKILL`, by pid) every process still carrying `marker`, each re-checked first (module
 * docs), scanning again until a complete scan finds none: at most `rounds` (5) scans, all of it
 * within `budgetMs` (2 s). Linux only. Returns the pids it signalled.
 */
export async function sweepMarked(marker: string, deps: SweepDeps = {}): Promise<number[]> {
  const platform = deps.platform ?? process.platform;
  if (platform !== "linux" || !SCOPE_VALUE.test(marker)) return [];
  const deadline = Date.now() + (deps.budgetMs ?? 2_000);
  const scan = deps.scan ?? ((m: string, d: number) => scanMarked(m, platform, { deadline: d }));
  const recheck = deps.recheck ?? stillMarked;
  const spared = deps.spared ?? (() => selfAndAncestors());
  const kill = deps.kill ?? ((pid: number) => process.kill(pid, "SIGKILL"));
  const killed: number[] = [];
  const late = () => Date.now() >= deadline;
  for (let round = 0; round < (deps.rounds ?? 5) && !late(); round++) {
    if (round > 0) await new Promise((r) => setTimeout(r, Math.min(25, Math.max(0, deadline - Date.now()))));
    const safe = spared();
    // Without the whole exclusion set nothing is safe to signal: walked again next round.
    if (!safe.complete) continue;
    const found = scan(marker, deadline);
    const hits = found.hits.filter((h) => Number.isInteger(h.pid) && h.pid > 1 && !safe.pids.has(h.pid));
    if (hits.length === 0 && found.complete) break;
    for (const h of hits) {
      if (late()) break;
      // No await between the re-check, the deadline and the signal (module docs).
      if (!recheck(h.pid, marker, h.start) || late()) continue;
      try {
        kill(h.pid);
        killed.push(h.pid);
      } catch {
        // Gone since.
      }
    }
  }
  return killed;
}
