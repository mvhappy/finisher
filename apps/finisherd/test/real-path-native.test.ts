// finisherd resolves the folders it compares or hands a worker with the native real path, never the
// JS `realpathSync` (#228 G2). On Windows the JS one keeps each component as typed (a hosted
// runner's 8.3 `RUNNER~1`) while `fs/promises.realpath`, the path worker and fin-shm give the long
// name, so the two spellings of one folder compared unequal. Here the JS `realpathSync` is mocked
// to keep the typed spelling the same way (a link stands in for the 8.3 name), `.native` resolves.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, sep } from "node:path";
import { afterAll, beforeAll, describe, expect, test, vi } from "vitest";
import { DIR_LINK } from "./support/link-or-skip.ts";

vi.mock("node:fs", async (orig) => {
  const m = await orig<typeof import("node:fs")>();
  // Windows' JS `realpathSync` on an 8.3 path: the spelling as typed, never the long name.
  const typed = Object.assign((p: string) => (m.existsSync(p) ? resolve(p) : m.realpathSync(p)), { native: m.realpathSync.native });
  return { ...m, realpathSync: typed, default: { ...m, realpathSync: typed } };
});

const { harnessDirOf } = await import("../src/http/harness.ts");
const { heldFramesRoots } = await import("../src/media/held-frames.ts");
const { cliTmpBase } = await import("../src/agent/cli-tmp.ts");
const { movedFrom } = await import("../src/open-project.ts");

let tmp: string;
let real: string;
let alias: string;
beforeAll(() => {
  tmp = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-real-path-")));
  real = join(tmp, "Real");
  alias = join(tmp, "ALIAS~1");
  mkdirSync(real);
  writeFileSync(join(real, "index.html"), "<!doctype html>");
  symlinkSync(real, alias, DIR_LINK);
});
afterAll(() => rmSync(tmp, { recursive: true, force: true }));

describe("one spelling: the native real path", () => {
  test("the JS realpathSync is mocked to keep the typed spelling", () => {
    expect(realpathSync(alias)).toBe(alias);
    expect(realpathSync.native(alias)).toBe(real);
  });

  test("harness_root_is_the_native_spelling: the files `serve` resolves with fs/promises lie under it", () => {
    expect(harnessDirOf(alias)).toBe(real);
  });

  test("held_frames_roots_hold_the_native_spelling", () => {
    const roots = heldFramesRoots(alias);
    expect(roots).toHaveLength(2);
    expect(roots[1]!.startsWith(`${real}${sep}`)).toBe(true);
  });

  test("cli_tmp_base_is_the_native_spelling (an agent's TMPDIR must hold no 8.3 name)", () => {
    // `tmpdir()` reads TMPDIR on POSIX and TEMP/TMP on Windows: point all three at the alias.
    const names = ["TMPDIR", "TEMP", "TMP"] as const;
    const before = names.map((n) => process.env[n]);
    for (const n of names) process.env[n] = alias;
    try {
      expect(cliTmpBase("win32", {})).toBe(real);
    } finally {
      names.forEach((n, i) => {
        if (before[i] === undefined) delete process.env[n];
        else process.env[n] = before[i];
      });
    }
  });

  test("a_project_reached_by_two_spellings_has_not_moved", async () => {
    expect(await movedFrom(alias, real, "01aaaaaaaaaaaaaaaaaaaaaaaa")).toBe(false);
  });
});
