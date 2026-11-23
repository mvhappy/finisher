// The marked sweep (issue #478; plan 7E `native_command_orphan_swept`): every sandbox carries a
// marker of its own in its environment (`SCOPE_ENV`, 32 hex characters per opened sandbox, never
// per session: a replaced instance's sandbox may close after its successor opened), which every
// process it starts inherits, a command a CLI runs for itself among them. Without the launcher
// (`direct`) nothing reaps a process that left its group (`setsid`); at the sandbox's close this
// finds the processes still carrying its marker and kills each by pid. It starts nothing for a
// session: on macOS it asks `ps`.
// - **Linux:** `/proc/<pid>/environ`, the exact NUL-delimited entry; what cannot be read (another
//   user's process, one gone) is skipped.
// - **macOS:** `ps -x -E -ww`, the exact whitespace-delimited token. UNVERIFIED (no Mac in the
//   build): that `ps -E` shows the environment of the user's own processes there (it shows only
//   what the kernel lets `ps` read; SIP-protected processes show none, which is fine: none of them
//   is a session's).
// - **Windows:** nothing (stream W1 owns Windows: the launcher's job object).
// A hit is killed only when, re-read just before the kill, it still has the marker and the same
// start time (`processStart`): a pid recycled in between is spared. Never `finisherd` itself, an
// ancestor of it, or pid 1; never a group (a negative pid).
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { processStart } from "./process-start.ts";

/** The marker's name in a sandbox's environment. */
export const SCOPE_ENV = "FIN_SANDBOX_SCOPE";

/** A marker's value: 32 lowercase hex characters (`randomBytes(16)`). */
export const SCOPE_VALUE = /^[0-9a-f]{32}$/;

/** One process carrying a marker, with its start time (`processStart`) when it was found. */
export interface Marked {
  readonly pid: number;
  readonly start: string;
}

/** What the sweep reads and signals (tests inject them). */
export interface SweepDeps {
  readonly platform?: NodeJS.Platform;
  /** The processes carrying `marker`. */
  readonly scan?: (marker: string) => Promise<readonly Marked[]>;
  /** Whether `pid` still carries `marker` and started at `start` (the re-check before the kill). */
  readonly recheck?: (pid: number, marker: string, start: string) => Promise<boolean>;
  /** `finisherd`'s own pid and its ancestors' (never killed). */
  readonly spared?: () => ReadonlySet<number>;
  readonly kill?: (pid: number) => void;
  readonly rounds?: number;
  readonly budgetMs?: number;
}

/** Whether `marker`'s entry is in `pid`'s environment (Linux: `/proc`; macOS: `ps -E`). */
async function carries(pid: number, marker: string, platform: NodeJS.Platform): Promise<boolean> {
  const entry = `${SCOPE_ENV}=${marker}`;
  try {
    if (platform === "linux") return (await readFile(`/proc/${pid}/environ`, "latin1")).split("\0").includes(entry);
    if (platform === "darwin") {
      const out = execFileSync("/bin/ps", ["-E", "-ww", "-o", "command=", "-p", String(pid)], { encoding: "utf8", timeout: 5_000, stdio: ["ignore", "pipe", "ignore"] });
      return out.split(/\s+/).includes(entry);
    }
  } catch {
    // Gone, or another user's.
  }
  return false;
}

/** The processes whose environment holds `marker` (module docs); `[]` on Windows. */
export async function scanMarked(marker: string, platform: NodeJS.Platform = process.platform): Promise<Marked[]> {
  if (!SCOPE_VALUE.test(marker)) return [];
  const pids: number[] = [];
  if (platform === "linux") {
    const names = await readdir("/proc").catch(() => [] as string[]);
    const all = names.filter((n) => /^\d+$/.test(n)).map(Number);
    // In batches: a descriptor per read, and one refused for want of descriptors would be a miss.
    for (let i = 0; i < all.length; i += 64) {
      const found = await Promise.all(all.slice(i, i + 64).map(async (pid) => ((await carries(pid, marker, platform)) ? pid : 0)));
      pids.push(...found.filter((p) => p > 0));
    }
  } else if (platform === "darwin") {
    const entry = `${SCOPE_ENV}=${marker}`;
    let out = "";
    try {
      out = execFileSync("/bin/ps", ["-x", "-E", "-ww", "-o", "pid=,command="], { encoding: "utf8", timeout: 10_000, maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] });
    } catch {
      return [];
    }
    for (const line of out.split("\n")) {
      const tokens = line.trim().split(/\s+/);
      if (tokens.slice(1).includes(entry)) pids.push(Number(tokens[0]));
    }
  }
  const out: Marked[] = [];
  for (const pid of pids) {
    const start = Number.isInteger(pid) && pid > 0 ? processStart(pid, platform) : null;
    if (start !== null) out.push({ pid, start });
  }
  return out;
}

/** `pid`'s parent (Linux: `/proc/<pid>/stat`; macOS: `ps -o ppid=`), or 0. */
function parentOf(pid: number, platform: NodeJS.Platform): number {
  try {
    if (platform === "linux") {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
      return Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]) || 0;
    }
    if (platform === "darwin") return Number(execFileSync("/bin/ps", ["-o", "ppid=", "-p", String(pid)], { encoding: "utf8", timeout: 5_000, stdio: ["ignore", "pipe", "ignore"] }).trim()) || 0;
  } catch {
    // Gone.
  }
  return 0;
}

/** `finisherd`'s pid and every ancestor's, pid 1 included. */
export function selfAndAncestors(platform: NodeJS.Platform = process.platform): Set<number> {
  const out = new Set<number>([1, process.pid]);
  let pid = process.ppid;
  for (let n = 0; n < 64 && pid > 1 && !out.has(pid); n++) {
    out.add(pid);
    pid = parentOf(pid, platform);
  }
  return out;
}

/**
 * Kills (`SIGKILL`, by pid) every process still carrying `marker`, each re-checked first (module
 * docs), scanning again until a scan finds none: at most `rounds` (5) scans in `budgetMs` (2 s).
 * Returns the pids it signalled.
 */
export async function sweepMarked(marker: string, deps: SweepDeps = {}): Promise<number[]> {
  const platform = deps.platform ?? process.platform;
  if (platform === "win32" || !SCOPE_VALUE.test(marker)) return [];
  const scan = deps.scan ?? ((m: string) => scanMarked(m, platform));
  const recheck = deps.recheck ?? (async (pid: number, m: string, start: string) => (await carries(pid, m, platform)) && processStart(pid, platform) === start);
  const spared = (deps.spared ?? (() => selfAndAncestors(platform)))();
  const kill = deps.kill ?? ((pid: number) => process.kill(pid, "SIGKILL"));
  const deadline = Date.now() + (deps.budgetMs ?? 2_000);
  const killed: number[] = [];
  for (let round = 0; round < (deps.rounds ?? 5) && Date.now() < deadline; round++) {
    if (round > 0) await new Promise((r) => setTimeout(r, 25));
    const hits = (await scan(marker)).filter((h) => Number.isInteger(h.pid) && h.pid > 1 && !spared.has(h.pid));
    if (hits.length === 0) break;
    for (const h of hits) {
      if (!(await recheck(h.pid, marker, h.start))) continue;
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
