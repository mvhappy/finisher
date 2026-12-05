// The own-group kill guard (`test/support/own-group-kill-guard.ts`, #1107): a test that signals
// its own process group is refused and fails, instead of taking vitest's main process with it.
// The live rows send SIGCONT, which no running process acts on, so a guard that let one through
// would still harm nothing.
import { describe, expect, test } from "vitest";
import { ownPgid, signalsOwnGroup, takeRefused } from "./support/own-group-kill-guard.ts";

const POSIX = process.platform !== "win32";

describe("own-group kill guard", () => {
  test("which calls signal the caller's own group", () => {
    expect(signalsOwnGroup(0, "SIGKILL", 500)).toBe(true);
    expect(signalsOwnGroup(-0, "SIGKILL", 500)).toBe(true);
    expect(signalsOwnGroup(-1, 9, 500)).toBe(true);
    expect(signalsOwnGroup(-500, undefined, 500)).toBe(true); // the default signal is SIGTERM
    expect(signalsOwnGroup(-500, 0, 500)).toBe(false); // an existence check
    expect(signalsOwnGroup(-501, "SIGKILL", 500)).toBe(false); // another group
    expect(signalsOwnGroup(500, "SIGKILL", 500)).toBe(false); // the leader alone
    expect(signalsOwnGroup(-500, "SIGKILL", undefined)).toBe(false); // pgid unknown: only 0 and -1
  });

  test("the group id is /proc/self/stat's fifth field", () => {
    expect(ownPgid(() => "123 (node (x) y) S 100 4567 4567 0 -1")).toBe(4567);
    expect(ownPgid(() => "garbage")).toBeUndefined();
    expect(
      ownPgid(() => {
        throw new Error("ENOENT");
      }),
    ).toBeUndefined();
  });

  test.runIf(POSIX)("a worker's own-group kill is refused, recorded with this test, and nothing is sent", () => {
    let continued = 0;
    const onCont = () => continued++;
    process.on("SIGCONT", onCont);
    try {
      expect(() => process.kill(0, "SIGCONT")).toThrow(/own-group kill refused \(#1107\)/);
      const pgid = process.platform === "linux" ? ownPgid() : undefined;
      if (pgid !== undefined) expect(() => process.kill(-pgid, "SIGCONT")).toThrow(/own-group kill refused/);
      // A swallowed refusal is still recorded: the guard's afterEach fails the test that made it.
      try {
        process.kill(-1, "SIGCONT");
      } catch {
        // As a caller's `catch {}` would.
      }
      const refused = takeRefused();
      expect(refused.map((r) => r.pid)).toEqual(pgid === undefined ? [0, -1] : [0, -pgid, -1]);
      expect(refused.every((r) => r.test.includes("a worker's own-group kill is refused"))).toBe(true);
      // Existence checks and other processes still pass through.
      expect(process.kill(process.pid, 0)).toBe(true);
      expect(process.kill(0, 0)).toBe(true);
    } finally {
      process.off("SIGCONT", onCont);
    }
    expect(continued).toBe(0);
  });
});
