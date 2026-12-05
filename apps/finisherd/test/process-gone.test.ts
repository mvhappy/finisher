// `processGone` (test/support/jobs.ts) is how the process tests prove that a stopped process is
// gone: it must never call a live one gone because it could not read its `/proc` entry (#1040).
import { spawnSync } from "node:child_process";
import { describe, expect, test } from "vitest";
import { processGone, processGoneWith } from "./support/jobs.ts";

const LIVE = process.pid;
const stat = (state: string): string => `${LIVE} (node (v) x) ${state} 1 1 1 0 -1`;
const readError = (code: string) => () => {
  throw Object.assign(new Error(code), { code });
};

describe("processGone", () => {
  test("a live process is not gone, whatever its stat read does", () => {
    expect(processGone(LIVE)).toBe(false);
    expect(processGoneWith(LIVE, () => stat("S"), "linux")).toBe(false);
    expect(processGoneWith(LIVE, () => stat("R"), "linux")).toBe(false);
    // The entry vanished between the two calls, but `kill` still finds the process.
    expect(processGoneWith(LIVE, readError("ENOENT"), "linux")).toBe(false);
    // The read found no task behind the open entry (ESRCH, a process released meanwhile): again
    // `kill` decides. Thrown, it ended kill.test.ts's wait at once ("still alive 0 ms after the kill").
    expect(processGoneWith(LIVE, readError("ESRCH"), "linux")).toBe(false);
  });

  test("an unreadable stat is never read as gone: it throws", () => {
    for (const code of ["EACCES", "EIO", "EPERM"]) expect(() => processGoneWith(LIVE, readError(code), "linux")).toThrow(code);
  });

  test("a zombie or a dead process by its stat state is gone", () => {
    expect(processGoneWith(LIVE, () => stat("Z"), "linux")).toBe(true);
    expect(processGoneWith(LIVE, () => stat("X"), "linux")).toBe(true);
  });

  test("an exited and reaped process is gone, with or without a readable stat", () => {
    const child = spawnSync(process.execPath, ["-e", "0"]);
    const pid = child.pid;
    expect(processGone(pid)).toBe(true);
    expect(processGoneWith(pid, readError("EACCES"), "linux")).toBe(true); // `kill` says ESRCH before any read
  });

  test("off Linux only `kill` decides", () => {
    expect(processGoneWith(LIVE, readError("EIO"), "darwin")).toBe(false);
  });
});
