// No test may signal its own process group (#1107). `kill(0, sig)`, `kill(-1, sig)` or
// `kill(-<own pgid>, sig)` from a vitest worker reaches vitest's main process and every worker
// with it: the run dies mid-way with no report and no failing test. This setup file
// (`vitest.config.ts` `setupFiles`) wraps `process.kill` in each worker: such a call is refused
// (it throws, nothing is sent) and recorded, and the test it happened in fails with the call's
// stack, so a caller's `try { process.kill(…) } catch {}` cannot hide it. It sees only this
// worker's JS calls: a native addon's `kill` and a child process's calls go past it. A refusal
// after the file's last hook (an exit handler, an unref'd timer) still writes its stack to stderr.
import { afterAll, afterEach, expect } from "vitest";
import { createKillGuard, GUARD_KEY, type KillGuard, ownPgid } from "./own-group-kill.ts";

function currentTest(): string {
  try {
    const s = expect.getState();
    return [s.testPath, s.currentTestName].filter((p) => p !== undefined && p !== "").join(" > ") || "(outside a test)";
  } catch {
    return "(outside a test)";
  }
}

function install(): KillGuard | undefined {
  if (process.platform === "win32") return undefined; // no process groups: kill(0) ends this worker alone
  const g = globalThis as { [GUARD_KEY]?: KillGuard };
  const guard = (g[GUARD_KEY] ??= createKillGuard(process.kill.bind(process), ownPgid(), currentTest, (line) => process.stderr.write(line)));
  // An earlier file in this worker may have replaced `process.kill` and not put it back.
  if (process.kill !== guard.kill) process.kill = guard.kill;
  return guard;
}

const guard = install();
if (guard !== undefined) {
  afterEach(() => guard.failOnRefused());
  afterAll(() => guard.failOnRefused());
}
