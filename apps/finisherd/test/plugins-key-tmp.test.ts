// A retired plugin key's temp directory (#497): on Windows a directory whose last handle is
// still closing is refused (EPERM, EBUSY) for a moment, and one a process still holds cannot be
// removed at all. The removal never throws; a directory that stays is a leftover, and the key's
// next start removes it first or is refused, so no process inherits a retired one's files.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { keyTmpReady, removeKeyTmp } from "../src/plugins/host/keys.ts";

const made: string[] = [];
afterEach(() => {
  for (const d of made.splice(0)) {
    chmodSync(d, 0o700);
    rmSync(d, { recursive: true, force: true });
  }
});

function keyDir(): { readonly root: string; readonly dir: string } {
  const root = mkdtempSync(join(tmpdir(), "fin-keytmp-"));
  made.push(root);
  const dir = join(root, "k");
  mkdirSync(dir);
  writeFileSync(join(dir, "left-by-a-retired-process"), "x");
  return { root, dir };
}

describe("a retired key's temp", () => {
  test("removed_when_free_and_handed_out_empty", () => {
    const { dir } = keyDir();
    expect(removeKeyTmp(dir)).toBe(true);
    expect(existsSync(dir)).toBe(false);
    keyTmpReady(dir);
    expect(readdirSync(dir)).toEqual([]);
  });

  // POSIX stands in for a held directory: one whose entries cannot be unlinked (Windows' EPERM).
  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a_leftover_is_never_handed_out_until_it_is_removed", () => {
    const { dir } = keyDir();
    chmodSync(dir, 0o500);
    try {
      expect(removeKeyTmp(dir)).toBe(false);
      expect(() => keyTmpReady(dir)).toThrow(expect.objectContaining({ code: "PLUGIN_RUNTIME_UNAVAILABLE" }));
    } finally {
      chmodSync(dir, 0o700);
    }
    // Free again: the next start removes it first and gets an empty directory.
    keyTmpReady(dir);
    expect(readdirSync(dir)).toEqual([]);
  });

  test.runIf(process.platform === "win32")("a_directory_a_process_holds_is_a_leftover_until_it_exits", async () => {
    const { dir } = keyDir();
    // A child whose working directory is `dir`: Windows refuses to remove it while it runs.
    const { spawn } = await import("node:child_process");
    const child = spawn(process.execPath, ["-e", "setTimeout(() => {}, 10000)"], { cwd: dir, stdio: "ignore" });
    const exited = new Promise((r) => child.once("exit", r));
    await new Promise((r) => child.once("spawn", r));
    try {
      expect(removeKeyTmp(dir)).toBe(false);
      expect(() => keyTmpReady(dir)).toThrow(expect.objectContaining({ code: "PLUGIN_RUNTIME_UNAVAILABLE" }));
    } finally {
      child.kill();
      await exited;
    }
    keyTmpReady(dir);
    expect(readdirSync(dir)).toEqual([]);
  });
});
