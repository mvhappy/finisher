// One file's identity across two `stat`s (the Windows PC run at a5ca841a: NTFS file ids pass 2^53,
// where Number `ino`/`dev` collide): the replaced-while-checked tests of `session-dirs.ts` and
// `library/catalog/batch-file.ts` compare bigint stats through `sameFile`.
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { sameFile } from "../src/file-identity.ts";

test("sameFile compares bigint device and inode: ids past 2^53 that collide as Numbers differ", () => {
  const a = { dev: 7n, ino: 2n ** 60n }, b = { dev: 7n, ino: 2n ** 60n + 1n };
  expect(sameFile(a, b)).toBe(false);
  expect(Number(a.ino) === Number(b.ino)).toBe(true);
  expect(sameFile(a, { dev: 7n, ino: 2n ** 60n })).toBe(true);
  expect(sameFile(a, { dev: 8n, ino: 2n ** 60n })).toBe(false);
});

test("sameFile on real bigint stats: the same file, and another", () => {
  const d = mkdtempSync(join(tmpdir(), "file-identity-"));
  try {
    writeFileSync(join(d, "a"), "x");
    writeFileSync(join(d, "b"), "y");
    expect(sameFile(statSync(join(d, "a"), { bigint: true }), statSync(join(d, "a"), { bigint: true }))).toBe(true);
    expect(sameFile(statSync(join(d, "a"), { bigint: true }), statSync(join(d, "b"), { bigint: true }))).toBe(false);
  } finally {
    rmSync(d, { recursive: true, force: true });
  }
});
