// The session ledger (plan 7H Decision 17): `archive/evals/ledger.json` (git-ignored) counts the
// sessions each CLI started on each Europe/Berlin day, across runs, so the owner's plans are never
// used past the day's cap however many runs there are.
//
//   {v: 1, sessions: [{day, cli, runId, key, at}]}
//
// - **Counted before the session starts**, and synced (the file, then its folder) before the
//   start goes on: a runner killed after counting over-counts at worst, never under-counts.
// - **Keyed by run id, key** (`<cli>:<task>:<attempt>`) **and day**: a key resumed after a crash
//   is counted once a day however often it is resumed, and a resume after midnight counts it on
//   the new day too (never zero times on a day it may start). An infra retry is another key
//   (attempt 2), so it counts. A run id is used by one run only (`pnpm eval run` refuses one the
//   ledger or a run folder has), so an old run's entries never stand in for a new run's sessions.
// - **`ledger.lock`** beside it is held for the whole of a run (`O_EXCL`, holding the run id and
//   the pid): one run at a time, so one session at a time. A lock whose holder is no longer
//   alive is taken over (by an atomic rename, so two takers cannot both win), but only once the
//   dead run's eval server is gone too (`<date>/<runId>/server/server.json`): a server outlives
//   a killed runner and may still be running its session. The runner stops it first
//   (`guard.ts` `stopDeadRunServer`); the lock never overlaps two runs' sessions.
import { closeSync, existsSync, fsyncSync, linkSync, mkdirSync, openSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeSync } from "node:fs";
import { join } from "node:path";
import { berlinDate, liveServerPid } from "./server.ts";

export interface LedgerEntry {
  /** The Europe/Berlin day the session was counted on, `YYYY-MM-DD`. */
  readonly day: string;
  readonly cli: string;
  readonly runId: string;
  readonly key: string;
  /** When it was counted (ms since the epoch). */
  readonly at: number;
}

export interface LedgerFile {
  readonly v: 1;
  readonly sessions: readonly LedgerEntry[];
}

export type LedgerCode = "EVAL_LEDGER_LOCKED" | "EVAL_LEDGER_FILE";

export class LedgerError extends Error {
  readonly code: LedgerCode;
  constructor(code: LedgerCode, message: string) {
    super(message);
    this.name = "LedgerError";
    this.code = code;
  }
}

/** `<root>/archive/evals`: where the ledger and its lock live. */
export const ledgerDir = (root: string): string => join(root, "archive", "evals");

const DAY = /^\d{4}-\d{2}-\d{2}$/;
const NAME = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,159}$/;

function checkEntry(e: unknown, file: string): asserts e is LedgerEntry {
  const o = e as Record<string, unknown> | null;
  const ok =
    o !== null &&
    typeof o === "object" &&
    typeof o.day === "string" &&
    DAY.test(o.day) &&
    typeof o.cli === "string" &&
    NAME.test(o.cli) &&
    typeof o.runId === "string" &&
    NAME.test(o.runId) &&
    typeof o.key === "string" &&
    NAME.test(o.key) &&
    typeof o.at === "number";
  if (!ok) throw new LedgerError("EVAL_LEDGER_FILE", `${file}: an entry is not a ledger entry; fix or move the file (it caps the owner's sessions, so it is never dropped)`);
}

/** The ledger in `dir`; none yet is an empty one. A file that cannot be read is refused (fail closed). */
export function readLedger(dir: string): LedgerFile {
  const file = join(dir, "ledger.json");
  if (!existsSync(file)) return { v: 1, sessions: [] };
  let v: { v?: unknown; sessions?: unknown };
  try {
    v = JSON.parse(readFileSync(file, "utf8")) as typeof v;
  } catch {
    throw new LedgerError("EVAL_LEDGER_FILE", `${file} is not JSON; fix or move it (it caps the owner's sessions, so it is never dropped)`);
  }
  if (v.v !== 1 || !Array.isArray(v.sessions)) throw new LedgerError("EVAL_LEDGER_FILE", `${file} is not a version 1 ledger`);
  for (const e of v.sessions) checkEntry(e, file);
  return { v: 1, sessions: v.sessions as LedgerEntry[] };
}

/** Writes `ledger` whole: a temp file synced, renamed over the old one, then the folder synced. */
function writeLedger(dir: string, ledger: LedgerFile): void {
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "ledger.json");
  const tmp = `${file}.tmp-${process.pid}`;
  const fd = openSync(tmp, "w", 0o600);
  try {
    writeSync(fd, `${JSON.stringify(ledger)}\n`);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
  renameSync(tmp, file);
  syncDir(dir);
}

function syncDir(dir: string): void {
  if (process.platform === "win32") return; // a folder cannot be opened for a sync there; the rename is durable on NTFS
  const fd = openSync(dir, "r");
  try {
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

/** The sessions `cli` used on `day` (every run's). */
export const dayCount = (l: LedgerFile, cli: string, day: string): number => l.sessions.filter((e) => e.cli === cli && e.day === day).length;

/** The sessions `cli` used in run `runId`: its keys, each once (a resumed run may cross midnight and count a key on two days). */
export const runCount = (l: LedgerFile, cli: string, runId: string): number => new Set(l.sessions.filter((e) => e.cli === cli && e.runId === runId).map((e) => e.key)).size;

/** Whether the ledger counted `key` of run `runId` on `day` (a Europe/Berlin date). */
export const counted = (l: LedgerFile, runId: string, key: string, day: string): boolean => l.sessions.some((e) => e.runId === runId && e.key === key && e.day === day);

/** Whether run id `runId` has any entry, on any day. */
export const runIdCounted = (l: LedgerFile, runId: string): boolean => l.sessions.some((e) => e.runId === runId);

/**
 * Counts the session of `key` in run `runId` for `cli` on today's Europe/Berlin day, synced
 * before it returns; a key the ledger has for this run on this day already is not counted
 * again. Answers whether it was counted now. The caller holds the lock.
 */
export function countSession(dir: string, e: { cli: string; runId: string; key: string }, now: Date = new Date()): boolean {
  const l = readLedger(dir);
  if (counted(l, e.runId, e.key, berlinDate(now))) return false;
  const entry: LedgerEntry = { day: berlinDate(now), cli: e.cli, runId: e.runId, key: e.key, at: now.getTime() };
  checkEntry(entry, join(dir, "ledger.json"));
  writeLedger(dir, { v: 1, sessions: [...l.sessions, entry] });
  return true;
}

// ---- the lock --------------------------------------------------------------------------------

export interface LockHolder {
  readonly runId: string;
  readonly pid: number;
}

/** A lock file that is still empty (its writer was killed between creating and writing it) is taken over after this long. */
const EMPTY_LOCK_GRACE_MS = 10_000;

const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === "EPERM";
  }
};

function readHolder(file: string): LockHolder | "unreadable" | undefined {
  let text: string;
  try {
    text = readFileSync(file, "utf8");
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw e;
  }
  try {
    const v = JSON.parse(text) as Partial<LockHolder>;
    if (typeof v.runId === "string" && Number.isInteger(v.pid) && (v.pid as number) > 0) return { runId: v.runId, pid: v.pid as number };
  } catch {
    // below
  }
  return "unreadable";
}

/** The holder of `ledger.lock` in `dir` and whether it runs; undefined for none (or one still being written). */
export function readLockHolder(dir: string): (LockHolder & { readonly alive: boolean }) | undefined {
  const h = readHolder(join(dir, "ledger.lock"));
  return h === undefined || h === "unreadable" ? undefined : { ...h, alive: alive(h.pid) };
}

/** The eval server a dead run `runId` left running under `dir` (`<date>/<runId>/server`): its pid and data folder. */
export function deadRunServer(dir: string, runId: string): { pid: number; dataDir: string } | undefined {
  if (!NAME.test(runId) || !existsSync(dir)) return undefined;
  for (const date of readdirSync(dir).filter((d) => DAY.test(d))) {
    const dataDir = join(dir, date, runId, "server");
    const pid = liveServerPid(dataDir);
    if (pid !== undefined) return { pid, dataDir };
  }
  return undefined;
}

export interface HeldLock {
  readonly file: string;
  readonly runId: string;
  /** The holder this lock replaced, when it was taken over from a dead one. */
  readonly tookOver?: LockHolder | "unreadable";
  release(): void;
}

/**
 * Takes `ledger.lock` for run `runId` (`O_EXCL`), or throws `EVAL_LEDGER_LOCKED` naming the run
 * that holds it. A holder whose pid is not alive (or a lock left empty for longer than a crash
 * between its create and its write takes) is taken over.
 */
export function acquireLock(dir: string, runId: string): HeldLock {
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "ledger.lock");
  const mine = `${JSON.stringify({ runId, pid: process.pid })}\n`;
  let tookOver: HeldLock["tookOver"];
  for (let tries = 0; tries < 3; tries++) {
    try {
      const fd = openSync(file, "wx", 0o600);
      try {
        writeSync(fd, mine);
        fsyncSync(fd);
      } finally {
        closeSync(fd);
      }
      return held(file, runId, mine, tookOver);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
    }
    const holder = readHolder(file);
    if (holder === undefined) continue; // released meanwhile
    const stale = holder === "unreadable" ? Date.now() - mtimeOf(file) > EMPTY_LOCK_GRACE_MS : !alive(holder.pid);
    if (!stale) {
      const who = holder === "unreadable" ? "a run that is still writing it" : `run ${holder.runId} (pid ${holder.pid})`;
      throw new LedgerError("EVAL_LEDGER_LOCKED", `${file} is held by ${who}: one eval run at a time (Decision 17); wait for it to end`);
    }
    // The dead run's server may still run its session: not taken over until it is gone. A resume
    // of that same run waits for its own session instead (`drive.ts` attaches to the server).
    const server = holder === "unreadable" || holder.runId === runId ? undefined : deadRunServer(dir, holder.runId);
    if (server !== undefined && holder !== "unreadable") {
      throw new LedgerError("EVAL_LEDGER_LOCKED", `${file} is held by run ${holder.runId}, whose runner is gone but whose eval server (pid ${server.pid}) still runs: stop that server first (pnpm eval run stops it when it can prove it is that run's)`);
    }
    // Moved aside atomically, then checked: a taker that lost the race to another moved that
    // one's fresh lock, which it puts back (a link never replaces a file) and then stops.
    const aside = `${file}.stale-${process.pid}-${tries}`;
    try {
      renameSync(file, aside);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") continue;
      throw e;
    }
    const moved = readHolder(aside);
    const same = holder === "unreadable" ? moved === "unreadable" : moved !== undefined && moved !== "unreadable" && moved.pid === holder.pid && moved.runId === holder.runId;
    if (!same) {
      try {
        linkSync(aside, file);
      } catch {
        // another lock is in place already
      }
      rmSync(aside, { force: true });
      continue;
    }
    rmSync(aside, { force: true });
    tookOver = holder;
  }
  throw new LedgerError("EVAL_LEDGER_LOCKED", `${file}: could not take the lock (another run is taking it)`);
}

function mtimeOf(file: string): number {
  try {
    return statSync(file).mtimeMs;
  } catch {
    return 0;
  }
}

function held(file: string, runId: string, mine: string, tookOver: HeldLock["tookOver"]): HeldLock {
  let released = false;
  return {
    file,
    runId,
    ...(tookOver === undefined ? {} : { tookOver }),
    release() {
      if (released) return;
      released = true;
      try {
        // Only our own lock: one taken over from us (we were thought dead) is not ours to drop.
        if (readFileSync(file, "utf8") === mine) rmSync(file);
      } catch {
        // gone already
      }
    },
  };
}
