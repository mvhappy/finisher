// `filesHolding` (the client-path run's presence check, `harness/presence-agent.ts`): a file the
// running server holds an OS lock on cannot be read on Windows (`EBUSY`, 6F Task 25); it is listed
// with its size, never read as holding nothing silently, and any other read error is thrown.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { filesHolding } from "../harness/presence-agent.ts";

const made: string[] = [];
afterEach(() => {
  for (const d of made.splice(0)) rmSync(d, { recursive: true, force: true });
});

function tree(): string {
  const d = mkdtempSync(join(tmpdir(), "fin-presence-files-"));
  made.push(d);
  mkdirSync(join(d, "run"));
  writeFileSync(join(d, "holds.json"), '{"probe":"p-123"}');
  writeFileSync(join(d, "clean.json"), "{}");
  writeFileSync(join(d, "run", "finisherd.lock"), "123456");
  return d;
}

const busy = (e: string) => Object.assign(new Error(`${e}: resource busy or locked, read`), { code: e });

describe("filesHolding", () => {
  it("files_holding_lists_locked_files_with_their_size", () => {
    const d = tree();
    const locked: Array<{ path: string; size: number }> = [];
    const read = (p: string): Buffer => {
      if (p.endsWith("finisherd.lock")) throw busy("EBUSY");
      return Buffer.from(p.endsWith("holds.json") ? '{"probe":"p-123"}' : "{}");
    };
    expect(filesHolding([d], "p-123", locked, read)).toEqual([join(d, "holds.json")]);
    expect(locked).toEqual([{ path: join(d, "run", "finisherd.lock"), size: 6 }]);
  });

  it("files_holding_throws_other_read_errors", () => {
    const d = tree();
    const read = (p: string): Buffer => {
      if (p.endsWith("clean.json")) throw busy("EACCES");
      return Buffer.from("{}");
    };
    expect(() => filesHolding([d], "p-123", [], read)).toThrow(/EACCES/);
  });
});
