// The own-group kill guard (`test/support/own-group-kill-guard.ts`, #1107): a test that signals
// its own process group is refused and fails, instead of taking vitest's main process with it.
// The guard is driven over a recording `kill`, so a broken guard never signals anything real.
import { describe, expect, test } from "vitest";
import { createKillGuard, GUARD_KEY, pgidOfStat, signalsOwnGroup } from "./support/own-group-kill.ts";

const PGID = 500;

function recorded() {
  const sent: Array<[number, string | number | undefined]> = [];
  const lines: string[] = [];
  const real = ((pid: number, signal?: string | number): true => {
    sent.push([pid, signal]);
    return true;
  }) as typeof process.kill;
  const guard = createKillGuard(real, PGID, () => "a.test.ts > the test", (l) => lines.push(l));
  return { guard, sent, lines };
}

describe("own-group kill guard", () => {
  test("which calls signal the caller's own group", () => {
    for (const pid of [0, -0, -1, -PGID, "0", "-1", `-${PGID}`, "", false]) expect(signalsOwnGroup(pid, "SIGKILL", PGID), String(pid)).toBe(true);
    for (const sig of [undefined, null, "", "SIGCONT", 9, 15]) expect(signalsOwnGroup(0, sig, PGID), String(sig)).toBe(true);
    expect(signalsOwnGroup(-PGID, 0, PGID)).toBe(false); // an existence check
    expect(signalsOwnGroup(-(PGID + 1), "SIGKILL", PGID)).toBe(false); // another group
    expect(signalsOwnGroup(PGID, "SIGKILL", PGID)).toBe(false); // the leader alone
    expect(signalsOwnGroup(-PGID, "SIGKILL", undefined)).toBe(false); // pgid unknown: only 0 and -1
    // Not an int32: Node throws before any kill, so the guard leaves the error to Node.
    for (const pid of [null, undefined, 0n, 0.5, Number.NaN, "x"]) expect(signalsOwnGroup(pid, "SIGKILL", PGID), String(pid)).toBe(false);
  });

  test("the group id is a stat line's fifth field", () => {
    expect(pgidOfStat("123 (node (x) y) S 100 4567 4567 0 -1")).toBe(4567);
    expect(pgidOfStat("x y 42 1")).toBeUndefined(); // no command name in parentheses
    expect(pgidOfStat("1 (a) S 1 -3 1")).toBeUndefined();
  });

  test("an own-group kill throws, sends nothing and fails the test even when swallowed", () => {
    const { guard, sent, lines } = recorded();
    expect(() => guard.kill(0, "SIGKILL")).toThrow(/own-group kill refused \(#1107\).*a\.test\.ts > the test/);
    try {
      guard.kill(-PGID);
    } catch {
      // As a caller's `catch {}` would.
    }
    expect(sent).toEqual([]);
    expect(lines).toHaveLength(2);
    expect(() => guard.failOnRefused()).toThrow(/2 call\(s\):\na\.test\.ts > the test: process\.kill\(0, SIGKILL\)[\s\S]*process\.kill\(-500, SIGTERM\)/);
    expect(() => guard.failOnRefused()).not.toThrow(); // reported once
  });

  test("every other call reaches the real kill unchanged", () => {
    const { guard, sent } = recorded();
    expect(guard.kill(1234, "SIGKILL")).toBe(true);
    expect(guard.kill(-(PGID + 1), "SIGTERM")).toBe(true);
    expect(guard.kill(0, 0)).toBe(true);
    expect(sent).toEqual([
      [1234, "SIGKILL"],
      [-(PGID + 1), "SIGTERM"],
      [0, 0],
    ]);
    expect(() => guard.failOnRefused()).not.toThrow();
  });

  // This file imports only the side-effect-free parts: the guard found here is the setup file's.
  test.runIf(process.platform !== "win32")("the setup installed this worker's guard as process.kill", () => {
    const installed = (globalThis as { [GUARD_KEY]?: { kill: unknown } })[GUARD_KEY];
    expect(installed).toBeDefined();
    expect(process.kill).toBe(installed?.kill);
  });
});
