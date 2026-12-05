// `fake-codex` installed for a test: the debug binary (`debugBin`, which honours CARGO_TARGET_DIR)
// copied as `<dir>/codex` with its sidecar `fake-codex.json` and an empty stand-in for the
// code-mode host detection requires beside it (`host.ts`, #831; the fake never starts it). The sidecar's `root` is the test's
// own temp root: the fake's discovery (the workspace's parents, `$HOME/.agents/skills`,
// `CODEX_HOME`) never reads above it, so a test never sees the real user's home (on Windows the
// temp dir lies under the user's profile). A `CODEX_HOME` outside it is refused by the fake.
import { chmodSync, copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { debugBin } from "./debug-bin.ts";

export const FAKE_CODEX = debugBin("fake-codex");

export interface FakeCodexSidecar {
  readonly observed?: string;
  readonly version?: string;
  /** Relative to `dir`. */
  readonly script?: string;
  /** The bundle `generate-json-schema` writes (relative to `dir`), or `"none"` (no such command); default the pin's. */
  readonly schema?: string;
}

/** Copies the fake to `<dir>/codex[.exe]` with its sidecar; `root` holds everything the test plants. */
export function installFakeCodex(dir: string, root: string, sidecar: FakeCodexSidecar): string {
  mkdirSync(dir, { recursive: true });
  const bin = join(dir, process.platform === "win32" ? "codex.exe" : "codex");
  copyFileSync(FAKE_CODEX, bin);
  chmodSync(bin, 0o755);
  writeFileSync(join(dir, process.platform === "win32" ? "codex-code-mode-host.exe" : "codex-code-mode-host"), "", { mode: 0o755 });
  writeFileSync(join(dir, "fake-codex.json"), JSON.stringify({ ...sidecar, root }));
  return bin;
}
