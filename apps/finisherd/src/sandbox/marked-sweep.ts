// The marked sweep (issue #478; plan 7E `native_command_orphan_swept`): every sandbox carries a
// marker of its own in its environment (`SCOPE_ENV`, 32 hex characters per opened sandbox, never
// per session: a replaced instance's sandbox may close after its successor opened), which every
// process it starts inherits, a command a CLI runs for itself among them. Without the launcher
// (`direct`) nothing reaps a process that left its group (`setsid`); at the sandbox's close this
// finds the processes still carrying its marker and kills each by pid. It starts nothing.
// - **Linux only:** `/proc/<pid>/environ`, the exact NUL-delimited entry. A process that is gone
//   or another user's is not a hit; a read refused for want of descriptors (`EMFILE`, `ENFILE`)
//   makes the scan incomplete (scanned again within the budget), never "no marker".
// - **macOS:** nothing. `ps -E` prints argv and environment in one column, so a process with the
//   marker as an argument would match; direct mode there keeps the escape until a structured
//   environment read exists (`KERN_PROCARGS2` through fin-node).
// - **Windows:** nothing (stream W1 owns Windows: the launcher's job object).
// **The marker is no secret, and grants nothing.** It sits in the Codex app server's argv
// (`shell_environment_policy.set`), readable by any process of the same user. Under direct mode
// every session process is an unconfined process of that user, able to signal any process the
// sweep could reach itself: a copied marker only gets killed a process the copier started (or
// could kill anyway). The sweep cleans up escapees; it is no authority boundary.
// A hit is killed only when, re-read synchronously right before the signal (no await between),
// it still has the marker and the same start time (`processStart`). That narrows a pid recycled
// in between to the instant between the re-read and `kill`; it does not close it: Node has no
// pidfd (as with `agent/provider-pid.ts`'s sweep). Never `finisherd` itself, an ancestor of it,
// or pid 1; never a group (a negative pid). The whole sweep keeps a deadline (2 s), the scans and
// re-checks included, and every sweep of the server shares one descriptor budget (`FD_LIMIT`).
import { readFileSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { processStart } from "./process-start.ts";

/** The marker's name in a sandbox's environment. */
export const SCOPE_ENV = "FIN_SANDBOX_SCOPE";

/** A marker's value: 32 lowercase hex characters (`randomBytes(16)`). */
export const SCOPE_VALUE = /^[0-9a-f]{32}$/;

/** How many `/proc` reads every sweep of this server has in flight at most, together. */
export const FD_LIMIT = 32;

/** One process carrying a marker, with its start time (`processStart`) when it was found. */
export interface Marked {
  readonly pid: number;
  readonly start: string;
}

/** A scan's hits; `complete: false` when some process could not be read (descriptors, deadline). */
export interface Scan {
  readonly hits: readonly Marked[];
  readonly complete: boolean;
}

/** The process table a scan reads (tests inject them). */
export interface ScanDeps {
  readonly deadline?: number;
  readonly list?: () => Promise<readonly number[]>;
  /** `pid`'s environment, NUL-delimited. */
  readonly read?: (pid: number) => Promise<string>;
  readonly start?: (pid: number) => string | null;
}

/** The descriptor budget shared by every sweep (module docs). */
let inFlight = 0;
const waiting: Array<() => void> = [];
async function withFd<A>(f: () => Promise<A>): Promise<A> {
  while (inFlight >= FD_LIMIT) await new Promise<void>((r) => waiting.push(r));
  inFlight++;
  try {
    return await f();
  } finally {
    inFlight--;
    waiting.shift()?.();
  }
}

const OUT_OF_FDS = new Set(["EMFILE", "ENFILE"]);
const entryOf = (marker: string) => `${SCOPE_ENV}=${marker}`;

/** The processes whose environment holds `marker` (module docs); none off Linux. */
export async function scanMarked(marker: string, platform: NodeJS.Platform = process.platform, deps: ScanDeps = {}): Promise<Scan> {
  if (platform !== "linux" || !SCOPE_VALUE.test(marker)) return { hits: [], complete: true };
  const deadline = deps.deadline ?? Number.POSITIVE_INFINITY;
  const list = deps.list ?? (async () => (await readdir("/proc")).filter((n) => /^\d+$/.test(n)).map(Number));
  const read = deps.read ?? ((pid: number) => readFile(`/proc/${pid}/environ`, "latin1"));
  const start = deps.start ?? ((pid: number) => processStart(pid, "linux"));
  let pids: readonly number[];
  try {
    pids = await list();
  } catch {
    return { hits: [], complete: false };
  }
  const entry = entryOf(marker);
  const hits: Marked[] = [];
  const state = { complete: true };
  await Promise.all(
    pids.map((pid) =>
      withFd(async () => {
        if (Date.now() >= deadline) {
          state.complete = false;
          return;
        }
        try {
          if (!(await read(pid)).split("\0").includes(entry)) return;
        } catch (e) {
          if (OUT_OF_FDS.has((e as NodeJS.ErrnoException).code ?? "")) state.complete = false;
          return;
        }
        const s = start(pid);
        if (s !== null) hits.push({ pid, start: s });
      }),
    ),
  );
  return { hits, complete: state.complete };
}

/** Whether `pid` still carries `marker` and started at `start`, read synchronously (Linux). */
export function stillMarked(pid: number, marker: string, start: string): boolean {
  try {
    return readFileSync(`/proc/${pid}/environ`, "latin1").split("\0").includes(entryOf(marker)) && processStart(pid, "linux") === start;
  } catch {
    return false;
  }
}

/**
 * `finisherd`'s pid and every ancestor's, pid 1 included (Linux: `/proc/<pid>/stat`). Read per
 * sweep, not once at load: a parent that exits (a daemonizing launcher) reparents `finisherd`,
 * and a handful of synchronous reads costs nothing against the budget.
 */
export function selfAndAncestors(): Set<number> {
  const out = new Set<number>([1, process.pid]);
  let pid = process.ppid;
  for (let n = 0; n < 64 && pid > 1 && !out.has(pid); n++) {
    out.add(pid);
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
      pid = Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]) || 0;
    } catch {
      break;
    }
  }
  return out;
}

/** What the sweep reads and signals (tests inject them). */
export interface SweepDeps {
  readonly platform?: NodeJS.Platform;
  /** The processes carrying `marker`, read by `deadline` (default `scanMarked`). */
  readonly scan?: (marker: string, deadline: number) => Promise<Scan>;
  /** The synchronous re-check right before the kill (default `stillMarked`). */
  readonly recheck?: (pid: number, marker: string, start: string) => boolean;
  /** `finisherd`'s own pid and its ancestors' (never killed). */
  readonly spared?: () => ReadonlySet<number>;
  readonly kill?: (pid: number) => void;
  readonly rounds?: number;
  readonly budgetMs?: number;
}

/** `p`, or `undefined` once `deadline` passes. */
async function by<A>(p: Promise<A>, deadline: number): Promise<A | undefined> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<undefined>((r) => {
    timer = setTimeout(() => r(undefined), Math.max(0, deadline - Date.now()));
  });
  try {
    return await Promise.race([p, late]);
  } finally {
    clearTimeout(timer);
  }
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
  const spared = (deps.spared ?? selfAndAncestors)();
  const kill = deps.kill ?? ((pid: number) => process.kill(pid, "SIGKILL"));
  const killed: number[] = [];
  for (let round = 0; round < (deps.rounds ?? 5) && Date.now() < deadline; round++) {
    if (round > 0) await by(new Promise((r) => setTimeout(r, 25)), deadline);
    const found = await by(
      scan(marker, deadline).catch((): Scan => ({ hits: [], complete: false })),
      deadline,
    );
    if (found === undefined) break;
    const hits = found.hits.filter((h) => Number.isInteger(h.pid) && h.pid > 1 && !spared.has(h.pid));
    if (hits.length === 0 && found.complete) break;
    for (const h of hits) {
      if (Date.now() >= deadline) break;
      // No await between the re-check and the signal (module docs).
      if (!recheck(h.pid, marker, h.start)) continue;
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
