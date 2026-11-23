// A retired plugin key's temp directory (#497): on Windows a directory whose last handle is
// still closing is refused (EPERM, EBUSY) for a moment, and one a process still holds cannot be
// removed at all. The drain retries, then leaves it to the next start's sweep, never throwing.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { removeKeyTmp } from "../src/plugins/host/keys.ts";

const made: string[] = [];
afterEach(() => {
  for (const d of made.splice(0)) {
    chmodSync(d, 0o700);
    rmSync(d, { recursive: true, force: true });
  }
});

describe("a retired key's temp", () => {
  test("removed_when_free", () => {
    const root = mkdtempSync(join(tmpdir(), "fin-keytmp-"));
    made.push(root);
    const dir = join(root, "k");
    mkdirSync(join(dir, "sub"), { recursive: true });
    writeFileSync(join(dir, "sub", "f"), "x");
    expect(removeKeyTmp(dir)).toBe(true);
    expect(existsSync(dir)).toBe(false);
  });

  // POSIX stands in for a held directory: a parent that refuses the unlink (Windows' EPERM).
  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a_directory_that_cannot_go_is_left_and_reported_not_thrown", () => {
    const root = mkdtempSync(join(tmpdir(), "fin-keytmp-"));
    made.push(root);
    const dir = join(root, "k");
    mkdirSync(dir);
    writeFileSync(join(dir, "f"), "x");
    chmodSync(dir, 0o500);
    try {
      expect(() => removeKeyTmp(dir)).not.toThrow();
      expect(removeKeyTmp(dir)).toBe(false);
      expect(existsSync(dir)).toBe(true);
    } finally {
      chmodSync(dir, 0o700);
    }
  });

  test.runIf(process.platform === "win32")("a_directory_a_process_holds_is_left_and_reported_not_thrown", async () => {
    const root = mkdtempSync(join(tmpdir(), "fin-keytmp-"));
    made.push(root);
    const dir = join(root, "k");
    mkdirSync(dir);
    // A child whose working directory is `dir`: Windows refuses to remove it while it runs.
    const { spawn } = await import("node:child_process");
    const child = spawn(process.execPath, ["-e", "setTimeout(() => {}, 10000)"], { cwd: dir, stdio: "ignore" });
    try {
      await new Promise((r) => setTimeout(r, 300));
      expect(() => removeKeyTmp(dir)).not.toThrow();
      expect(removeKeyTmp(dir)).toBe(false);
    } finally {
      child.kill();
      await new Promise((r) => child.once("exit", r));
    }
    expect(removeKeyTmp(dir)).toBe(true);
  });
});
