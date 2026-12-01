// The marked sweep (issue #478; plan 7E `native_command_orphan_swept`): every sandbox carries a
// marker of its own in its environment (`SCOPE_ENV`, 32 hex characters per opened sandbox, never
// per session: a replaced instance's sandbox may close after its successor opened), which every
// process it starts inherits, a command a CLI runs for itself among them. Without the launcher
// (`direct`) nothing reaps a process that left its group (`setsid`); at the sandbox's close this
// finds the processes still carrying its marker and kills each by pid. It starts nothing.
// - **Linux and macOS.** Each `/proc` read is synchronous and opens one descriptor (`readdirSync`, then
//   each pid's `environ`, the exact NUL-delimited entry, and `stat`); the scan yields to the event
//   loop every `YIELD_EVERY` pids, between reads, so no read is in flight across an await and the
//   server keeps answering. A process that is gone (`ENOENT`, `ESRCH`) or another user's (`EACCES`
//   on `environ`) is not a hit; any other failure (`EMFILE`, `ENFILE`, …) of the listing or of a
//   read, and any failure of `stat` once `environ` matched (`EACCES` included), makes the scan
//   incomplete, scanned again within the budget, never "no marker".
// - **Only in finisherd's own pid namespace.** In a nested namespace that inherited its parent's
//   `/proc` mount, a `/proc` pid names another process than `process.kill` reaches: the sweep
//   runs only where `/proc/self` is `process.pid`, `/proc/self/status` has exactly one `NStgid:`
//   value and it is `process.pid` (a nested namespace shows one per level, and its pid there can
//   equal the outer one: `NStgid: 103 103`), and `/proc/self/ns/pid` is
//   `/proc/<process.pid>/ns/pid`; it skips entirely on a mismatch or when any of them cannot be
//   read (a kernel before 4.1 has no `NStgid`: skipped too).
// - **macOS** (issue #527): the same scan over fin-node's reads, each synchronous: every pid
//   (`processIds`, `proc_listallpids`), each one's environment entries (`processEnvironment`,
//   `sysctl(KERN_PROCARGS2)` split, so an argument equal to the marker's entry never matches,
//   unlike `ps -E`'s one column), its start and parent (`processInfo`, `proc_pidinfo`). A process
//   that is another user's, gone or a zombie (`EPERM`, `ESRCH`, `EINVAL`: `null`) is not a hit,
//   and neither is a marked one whose start cannot be read (gone since, a zombie); any other
//   failure makes the scan incomplete. No pid namespaces: no namespace check. **Residual:**
//   macOS 27 leaves the environment out of `KERN_PROCARGS2` for Apple's platform binaries
//   (observed: `/bin/sleep`, `/bin/sh`, `/bin/zsh`, even as finisherd's own child), so an escapee
//   running one is missed (never a false hit); a third-party binary (node, python from a package
//   manager, a CLI's own) shows it. An inherited marker descriptor was rejected (#694, agent
//   spec §25.4): Node's spawn passes only fds 0-2 on.
// - **Windows:** nothing (stream W1 owns Windows: the launcher's job object).
// **The marker is no secret, and grants nothing.** It sits in the Codex app server's argv
// (`shell_environment_policy.set`), readable by any process of the same user. Under direct mode
// every session process is an unconfined process of that user, able to signal any process the
// sweep could reach itself: a copied marker only gets killed a process the copier started (or
// could kill anyway). The sweep cleans up escapees; it is no authority boundary.
// **The budget** (2 s) is split per round: the scan gets `SCAN_SHARE` of what is left, the rest is
// kept for the re-checks and kills, so a hit the scan confirmed still gets its signal after a slow
// read ended the scan; the next round's scan resumes at the pid where that one was cut off (then
// wraps around), so a slow prefix is not read again first. The outcome (`SweepOutcome`) says
// whether the sweep ran to a complete empty scan, and if not, why. A hit is killed only when, re-read synchronously right before the signal,
// it still has the marker and the same start time, and the deadline has not passed after that
// re-read. That narrows a pid recycled in between to the instant between the re-read and `kill`;
// it does not close it: Node has no pidfd (as with `agent/provider-pid.ts`'s sweep). Never
// signalled: `finisherd`'s pid, pid 1 and the ancestors of a complete walk of `finisherd`'s
// parents (at most 64 hops, ending at pid 1); a walk that is incomplete (a read failed, too deep)
// sends no signal that round. Never a group (a negative pid). **Residual:** the deadline is
// checked between reads, so one `/proc` read that hangs (a process in `D` state holding its
// memory map's lock) blocks the event loop for as long as it hangs, as `finisherd`'s synchronous
// `processStart` reads on accept do (`transport.ts`).
import { readdirSync, readFileSync, readlinkSync } from "node:fs";
import { processEnvironment, processIds, processInfo } from "@finisher/fin-node";

/** The marker's name in a sandbox's environment. */
export const SCOPE_ENV = "FIN_SANDBOX_SCOPE";

/** A marker's value: 32 lowercase hex characters (`randomBytes(16)`). */
export const SCOPE_VALUE = /^[0-9a-f]{32}$/;

/** The scan yields to the event loop after this many pids. */
export const YIELD_EVERY = 64;

/** The share of a round's remaining budget its scan may use (the rest: re-checks and kills). */
export const SCAN_SHARE = 0.6;

/** One process carrying a marker, with its start time (`startOf`) when it was found. */
export interface Marked {
  readonly pid: number;
  readonly start: string;
}

/**
 * A scan's hits; `complete: false` when some process could not be read (or the deadline passed).
 * `next`: the pid the deadline cut the scan off at, where the next scan resumes.
 */
export interface Scan {
  readonly hits: readonly Marked[];
  readonly complete: boolean;
  readonly next?: number;
}

/** The process table a scan reads, each throwing what `/proc` throws (tests inject them). */
export interface ScanDeps {
  readonly deadline?: number;
  /** The clock `deadline` is read on, in ms (default `Date.now`). */
  readonly now?: () => number;
  /** Resume at this pid (the first at or above it), then wrap around (default: the first). */
  readonly from?: number;
  /** The `/proc` root (default `/proc`). */
  readonly root?: string;
  readonly list?: () => readonly number[];
  /** `pid`'s environment, NUL-delimited; null when it is not ours to read (macOS). */
  readonly read?: (pid: number) => string | null;
  /** `pid`'s start time (`startOf`). */
  readonly start?: (pid: number) => string | null;
}

const code = (e: unknown) => (e as NodeJS.ErrnoException).code ?? "";
/** The process is gone: not a hit, and no reason to scan again. */
const gone = (e: unknown) => ["ENOENT", "ESRCH"].includes(code(e));

const entryOf = (marker: string) => `${SCOPE_ENV}=${marker}`;
const readEnviron = (root: string, pid: number) => readFileSync(`${root}/${pid}/environ`, "latin1");

/** The platforms the sweep runs on (module docs). */
const sweeps = (platform: NodeJS.Platform) => platform === "linux" || platform === "darwin";

/** One platform's process table (module docs), each read throwing what its source throws. */
interface Table {
  readonly list: () => readonly number[];
  readonly read: (pid: number) => string | null;
  readonly start: (pid: number) => string | null;
  readonly parent: (pid: number) => number;
}

/** macOS through fin-node: the entries joined by NUL (none holds one), as `/proc` lists them. */
const DARWIN: Table = {
  list: () => processIds(),
  read: (pid) => processEnvironment(pid)?.join("\0") ?? null,
  start: (pid) => {
    const f = processInfo(pid);
    return f === null ? null : `darwin:${f.start}`;
  },
  parent: (pid) => {
    const f = processInfo(pid);
    if (f === null) throw Object.assign(new Error("no such process"), { code: "ESRCH" });
    return f.ppid;
  },
};

/** The process table of `platform` (Linux: under `root`). */
function tableOf(platform: NodeJS.Platform, root: string): Table {
  if (platform === "darwin") return DARWIN;
  return {
    list: () => readdirSync(root).filter((n) => /^\d+$/.test(n)).map(Number),
    read: (pid) => readEnviron(root, pid),
    start: (pid) => startOf(pid, root),
    parent: (pid) => parentOf(pid, root),
  };
}

/**
 * `pid`'s start time from `<root>/<pid>/stat` (the format of `processStart`'s Linux reading),
 * null for a zombie; throws what the read throws (unlike `processStart`, which hides it).
 */
export function startOf(pid: number, root = "/proc"): string | null {
  const stat = readFileSync(`${root}/${pid}/stat`, "utf8");
  // After the command name (which may hold spaces and parentheses): the state is field 3, the start time field 22.
  const f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
  return f[0] === "Z" || f[0] === "X" || f[19] === undefined ? null : `linux:${f[19]}`;
}

/**
 * Whether `root` is the `/proc` of `finisherd`'s own pid namespace (module docs): its `self` is
 * `process.pid` and names the same pid namespace as `process.pid`'s entry. False when unreadable.
 */
export function procIsOurs(root = "/proc"): boolean {
  try {
    const self = String(process.pid);
    if (readlinkSync(`${root}/self`) !== self) return false;
    const nstgid = readFileSync(`${root}/self/status`, "utf8")
      .split("\n")
      .filter((l) => l.startsWith("NStgid:"));
    if (nstgid.length !== 1) return false;
    const levels = nstgid[0]!.slice("NStgid:".length).trim().split(/\s+/);
    if (levels.length !== 1 || levels[0] !== self) return false;
    return readlinkSync(`${root}/self/ns/pid`) === readlinkSync(`${root}/${process.pid}/ns/pid`);
  } catch {
    return false;
  }
}

/** The processes whose environment holds `marker` (module docs); none off Linux and macOS. */
export async function scanMarked(marker: string, platform: NodeJS.Platform = process.platform, deps: ScanDeps = {}): Promise<Scan> {
  if (!sweeps(platform) || !SCOPE_VALUE.test(marker)) return { hits: [], complete: true };
  const deadline = deps.deadline ?? Number.POSITIVE_INFINITY;
  const now = deps.now ?? Date.now;
  const table = tableOf(platform, deps.root ?? "/proc");
  const list = deps.list ?? table.list;
  const read = deps.read ?? table.read;
  const start = deps.start ?? table.start;
  let pids: readonly number[];
  try {
    // Numeric order, so the resume cursor (`from`) moves forward whatever order /proc lists in (review r4 O1).
    const all = [...list()].sort((a, b) => a - b);
    const at = deps.from === undefined ? -1 : all.findIndex((p) => p >= deps.from!);
    pids = at <= 0 ? all : [...all.slice(at), ...all.slice(0, at)];
  } catch {
    return { hits: [], complete: false };
  }
  const entry = entryOf(marker);
  const hits: Marked[] = [];
  let complete = true;
  for (let n = 0; n < pids.length; n++) {
    // Between reads only: nothing is in flight across the await.
    if (n > 0 && n % YIELD_EVERY === 0) await new Promise((r) => setImmediate(r));
    const pid = pids[n]!;
    if (now() >= deadline) return { hits, complete: false, next: pid };
    try {
      // Null: not ours to read (macOS), as `EACCES` is.
      if (read(pid)?.split("\0").includes(entry) !== true) continue;
    } catch (e) {
      // Another user's (`EACCES`) is a skip, as gone is.
      if (!gone(e) && code(e) !== "EACCES") complete = false;
      continue;
    }
    try {
      const s = start(pid);
      if (s !== null) hits.push({ pid, start: s });
    } catch (e) {
      // Marked, but its start time unread: scanned again.
      if (!gone(e)) complete = false;
    }
  }
  return { hits, complete: complete && now() < deadline };
}

/** Whether `pid` still carries `marker` and started at `start` (Linux, macOS; any failure: no). */
export function stillMarked(pid: number, marker: string, start: string, root = "/proc", platform: NodeJS.Platform = process.platform): boolean {
  if (!sweeps(platform)) return false;
  const t = tableOf(platform, root);
  try {
    return t.read(pid)?.split("\0").includes(entryOf(marker)) === true && t.start(pid) === start;
  } catch {
    return false;
  }
}

/** The pids never signalled; `complete: false` when the walk did not reach pid 1. */
export interface Spared {
  readonly pids: ReadonlySet<number>;
  readonly complete: boolean;
}

/** `pid`'s parent from `<root>/<pid>/stat`; throws what the read throws. */
function parentOf(pid: number, root = "/proc"): number {
  const stat = readFileSync(`${root}/${pid}/stat`, "utf8");
  return Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]);
}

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
  /** The `/proc` root (default `/proc`). */
  readonly root?: string;
  /** Whether the root is finisherd's own pid namespace's (default `procIsOurs`; Linux only). */
  readonly ownProc?: (root: string) => boolean;
  /** The processes carrying `marker`, read by `deadline` (default `scanMarked`). */
  readonly scan?: (marker: string, deadline: number, from?: number) => Promise<Scan>;
  /** The synchronous re-check right before the kill (default `stillMarked`). */
  readonly recheck?: (pid: number, marker: string, start: string) => boolean;
  /** The pids never signalled (default `selfAndAncestors`). */
  readonly spared?: () => Spared;
  readonly kill?: (pid: number) => void;
  readonly rounds?: number;
  readonly budgetMs?: number;
  /** The clock the budget is kept on, in ms (default `Date.now`; the default scan reads it too). */
  readonly now?: () => number;
}

/**
 * How a sweep ended: `swept` (it signalled, then a complete scan found none), `none` (nothing to
 * sweep: a complete scan found none at once, or neither Linux nor macOS), `skipped:notOurNamespace` (`/proc` is
 * not finisherd's pid namespace's: nothing scanned), `incomplete:ancestors` (its last round could
 * not walk finisherd's ancestors: nothing signalled then), `incomplete:deadline` (its time or its
 * rounds ran out before a complete empty scan).
 */
export type SweepOutcome = "swept" | "none" | "skipped:notOurNamespace" | "incomplete:ancestors" | "incomplete:deadline";

/** A sweep's outcome and the pids it signalled. */
export interface Swept {
  readonly outcome: SweepOutcome;
  readonly killed: readonly number[];
}

/**
 * Kills (`SIGKILL`, by pid) every process still carrying `marker`, each re-checked first (module
 * docs), scanning again until a complete scan finds none: at most `rounds` (5) scans, all of it
 * within `budgetMs` (2 s). Linux (in finisherd's own pid namespace) and macOS.
 */
export async function sweepMarked(marker: string, deps: SweepDeps = {}): Promise<Swept> {
  const platform = deps.platform ?? process.platform;
  if (!sweeps(platform) || !SCOPE_VALUE.test(marker)) return { outcome: "none", killed: [] };
  const root = deps.root ?? "/proc";
  // Another namespace's `/proc` names other processes than `kill` reaches (module docs).
  if (platform === "linux" && !(deps.ownProc ?? procIsOurs)(root)) return { outcome: "skipped:notOurNamespace", killed: [] };
  const now = deps.now ?? Date.now;
  const deadline = now() + (deps.budgetMs ?? 2_000);
  const scan = deps.scan ?? ((m: string, d: number, from?: number) => scanMarked(m, platform, { deadline: d, root, now, ...(from === undefined ? {} : { from }) }));
  const recheck = deps.recheck ?? ((pid: number, m: string, s: string) => stillMarked(pid, m, s, root, platform));
  const table = tableOf(platform, root);
  const spared = deps.spared ?? (() => selfAndAncestors(table.parent));
  const kill = deps.kill ?? ((pid: number) => process.kill(pid, "SIGKILL"));
  const killed: number[] = [];
  const late = () => now() >= deadline;
  // Why the last round did not end the sweep; where the next scan resumes.
  let short: SweepOutcome = "incomplete:deadline";
  let from: number | undefined;
  for (let round = 0; round < (deps.rounds ?? 5) && !late(); round++) {
    if (round > 0) {
      await new Promise((r) => setTimeout(r, Math.min(25, Math.max(0, deadline - now()))));
      // A retry woken after the deadline does nothing.
      if (late()) break;
    }
    const safe = spared();
    // Without the whole exclusion set nothing is safe to signal: walked again next round.
    if (!safe.complete) {
      short = "incomplete:ancestors";
      continue;
    }
    short = "incomplete:deadline";
    const found = await scan(marker, now() + SCAN_SHARE * (deadline - now()), from);
    from = found.next;
    const hits = found.hits.filter((h) => Number.isInteger(h.pid) && h.pid > 1 && !safe.pids.has(h.pid));
    if (hits.length === 0 && found.complete) return { outcome: killed.length > 0 ? "swept" : "none", killed };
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
  return { outcome: short, killed };
}
