// No test may signal its own process group (#1107). `kill(0, sig)`, `kill(-1, sig)` or
// `kill(-<own pgid>, sig)` from a vitest worker reaches vitest's main process and every worker
// with it: the run dies mid-way with no report and no failing test. This setup file
// (`vitest.config.ts` `setupFiles`) wraps `process.kill` in each worker: such a call is refused
// (it throws, nothing is sent) and recorded, and the test it happened in fails with the call's
// stack, so a caller's `try { process.kill(…) } catch {}` cannot hide it. It sees only this
// worker's JS calls: a native addon's `kill` and a child process's calls go past it.
import { readFileSync } from "node:fs";
import { afterAll, afterEach, expect } from "vitest";

export interface RefusedKill {
  readonly pid: number;
  readonly signal: string | number;
  readonly test: string;
  readonly stack: string;
}

interface GuardState {
  readonly real: typeof process.kill;
  readonly pgid: number | undefined;
  readonly refused: RefusedKill[];
}

const KEY = Symbol.for("finisher.ownGroupKillGuard");

/** This process's group id: `/proc/self/stat`'s fifth field (Linux only; elsewhere unknown). */
export function ownPgid(stat: () => string = () => readFileSync("/proc/self/stat", "utf8")): number | undefined {
  try {
    const s = stat();
    const pgid = Number(s.slice(s.lastIndexOf(")") + 2).split(" ")[2]);
    return Number.isInteger(pgid) && pgid > 0 ? pgid : undefined;
  } catch {
    return undefined;
  }
}

/** Whether `process.kill(pid, signal)` would signal the caller's own group (or every process it may). */
export function signalsOwnGroup(pid: number, signal: string | number | undefined, pgid: number | undefined): boolean {
  if (signal === 0 || signal === "0") return false; // an existence check sends nothing
  const target = Number(pid);
  return target === 0 || target === -1 || (pgid !== undefined && target === -pgid);
}

function currentTest(): string {
  try {
    const s = expect.getState();
    return [s.testPath, s.currentTestName].filter((p) => p !== undefined && p !== "").join(" > ") || "(outside a test)";
  } catch {
    return "(outside a test)";
  }
}

function install(): GuardState {
  const g = globalThis as { [KEY]?: GuardState };
  const existing = g[KEY];
  if (existing !== undefined) return existing;
  const state: GuardState = { real: process.kill.bind(process), pgid: process.platform === "win32" ? undefined : ownPgid(), refused: [] };
  g[KEY] = state;
  if (process.platform === "win32") return state;
  process.kill = ((pid: number, signal?: string | number): true => {
    if (signalsOwnGroup(pid, signal, state.pgid)) {
      const sig = signal ?? "SIGTERM";
      const e = new Error(`own-group kill refused (#1107): process.kill(${pid}, ${String(sig)}) would signal this test run's own process group (pgid ${state.pgid ?? "?"}) and end vitest with no report; in ${currentTest()}`);
      state.refused.push({ pid, signal: sig, test: currentTest(), stack: e.stack ?? e.message });
      process.stderr.write(`${e.stack ?? e.message}\n`);
      throw e;
    }
    return state.real(pid, signal);
  }) as typeof process.kill;
  return state;
}

const state = install();

/** The refusals recorded so far, removed from the record (the guard's own test). */
export function takeRefused(): RefusedKill[] {
  return state.refused.splice(0);
}

function failOnRefused(): void {
  const refused = takeRefused();
  if (refused.length > 0) {
    throw new Error(`own-group kill refused (#1107), ${refused.length} call(s):\n${refused.map((r) => `${r.test}: process.kill(${r.pid}, ${String(r.signal)})\n${r.stack}`).join("\n")}`);
  }
}

afterEach(failOnRefused);
afterAll(failOnRefused);
