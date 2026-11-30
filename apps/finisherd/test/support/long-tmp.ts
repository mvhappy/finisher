// Test temp roots as the file system spells them (#228). A hosted Windows runner's `TEMP` is the
// 8.3 `C:\Users\RUNNER~1\AppData\Local\Temp`: the JS `realpathSync` keeps that spelling, while
// finisherd and fin resolve natively (`src/real-path.ts`, `fs/promises.realpath`, Rust's
// `canonicalize`) to `C:\Users\runneradmin\…`, so a test's expected path never matched, and the
// agent guard refuses every path with a `~<digit>` component by design (`agent/cli-paths.ts`).
// `vitest.config.ts` points `TEMP`/`TMP` at `longTmpdir()` on Windows, so every `tmpdir()` root a
// test or a child makes is long-form; `longTempDir` is a fresh one resolved the same way.
import { mkdtempSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** `tmpdir()`'s native real path: its long form on Windows (module docs). */
export function longTmpdir(): string {
  return realpathSync.native(tmpdir());
}

/** A new temp dir under `tmpdir()` named `<prefix>XXXXXX`, as its native real path. */
export function longTempDir(prefix: string): string {
  return realpathSync.native(mkdtempSync(join(tmpdir(), prefix)));
}
