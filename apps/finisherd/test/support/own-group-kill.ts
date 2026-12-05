// The own-group kill guard's parts (#1107), without side effects: `own-group-kill-guard.ts` (a
// vitest setup file) installs one per worker, and its test drives them over a recording `kill`.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

export interface RefusedKill {
  readonly pid: number;
  readonly signal: string | number;
  readonly test: string;
  readonly stack: string;
}

export interface KillGuard {
  /** The wrapper that stands in for `process.kill`. */
  readonly kill: typeof process.kill;
  /** The refusals recorded so far, removed from the record. */
  takeRefused(): RefusedKill[];
  /** Throws, naming each refusal's test and stack, if any was recorded (and clears them). */
  failOnRefused(): void;
}

/** The group id from a `/proc/<pid>/stat` line: its fifth field, after the parenthesised name. */
export function pgidOfStat(stat: string): number | undefined {
  const close = stat.lastIndexOf(")");
  if (close < 0) return undefined;
  const pgid = Number(stat.slice(close + 2).split(" ")[2]);
  return Number.isInteger(pgid) && pgid > 0 ? pgid : undefined;
}

/** This process's group id (Linux `/proc`, macOS `ps`); undefined where neither answers. */
export function ownPgid(): number | undefined {
  try {
    if (process.platform === "linux") return pgidOfStat(readFileSync("/proc/self/stat", "utf8"));
    if (process.platform === "darwin") {
      const pgid = Number(execFileSync("/bin/ps", ["-o", "pgid=", "-p", String(process.pid)], { encoding: "utf8", timeout: 5_000, stdio: ["ignore", "pipe", "ignore"] }).trim());
      return Number.isInteger(pgid) && pgid > 0 ? pgid : undefined;
    }
  } catch {
    // Unknown: only 0 and -1 are refused.
  }
  return undefined;
}

/**
 * Whether `process.kill(pid, signal)` would signal the caller's own group (or every process it
 * may). As Node does: a pid that is not an int32 is refused by Node itself before any `kill(2)`,
 * and signal 0 is an existence check that sends nothing.
 */
export function signalsOwnGroup(pid: unknown, signal: unknown, pgid: number | undefined): boolean {
  if (signal === 0) return false;
  let target: number;
  try {
    target = (pid as number) | 0;
  } catch {
    return false; // a BigInt or Symbol: Node throws before any kill
  }
  // Node's own check (`pid != (pid | 0)`, ERR_INVALID_ARG_TYPE) refuses this before any kill.
  if (pid === null || pid === undefined || Number(pid) !== target) return false;
  return target === 0 || target === -1 || (pgid !== undefined && target === -pgid);
}

/** A guard over `realKill` for a process of group `pgid` (the setup's own uses the real ones). */
export function createKillGuard(realKill: typeof process.kill, pgid: number | undefined, currentTest: () => string, write: (line: string) => void): KillGuard {
  const refused: RefusedKill[] = [];
  const kill = ((pid: number, signal?: string | number): true => {
    if (signalsOwnGroup(pid, signal, pgid)) {
      const sig = signal || "SIGTERM"; // Node's own default for a falsy signal
      const test = currentTest();
      const e = new Error(`own-group kill refused (#1107): process.kill(${String(pid)}, ${String(sig)}) would signal this test run's own process group (pgid ${pgid ?? "?"}) and end vitest with no report; in ${test}`);
      refused.push({ pid, signal: sig, test, stack: e.stack ?? e.message });
      write(`${e.stack ?? e.message}\n`);
      throw e;
    }
    return realKill(pid, signal);
  }) as typeof process.kill;
  const takeRefused = (): RefusedKill[] => refused.splice(0);
  return {
    kill,
    takeRefused,
    failOnRefused() {
      const list = takeRefused();
      if (list.length > 0) {
        throw new Error(`own-group kill refused (#1107), ${list.length} call(s):\n${list.map((r) => `${r.test}: process.kill(${String(r.pid)}, ${String(r.signal)})\n${r.stack}`).join("\n")}`);
      }
    },
  };
}

/** Where the setup keeps this worker's guard: one per worker, whatever the number of test files. */
export const GUARD_KEY = Symbol.for("finisher.ownGroupKillGuard");
