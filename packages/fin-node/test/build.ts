// vitest globalSetup: builds the release napi binary with the `test-hooks` feature into
// packages/fin-node/test/native/ (and, through copy-workers.mjs, `fin-workers` and
// `fin-sandbox-exec` beside it); vitest.config.ts points FIN_NODE_BINARY_DIR there. The other
// cargo-built binaries the tests run (`fin`, `fin-eval`, the agent fakes) are brought up to date
// by apps/finisherd/test/support/fresh-bins.ts, which runs after this one.
import { execFileSync } from "node:child_process";
import { lstatSync, readdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
// Where an interrupted `napi build` leaves its filesystem-transaction files (#420).
const LEFTOVER_DIRS = [join(here, "..", ".."), join(here, ".."), here, join(here, "native")];
const LEFTOVER = /^\.napi-rs-filesystem-|^\..*\.prepared\.tmp$/;
// Older than any build in progress: a concurrent run in this checkout keeps its own.
const STALE_MS = 60 * 60 * 1000;

/** Removes napi-rs leftovers older than an hour (they are git-ignored; this frees their space). */
export function sweepLeftovers(dirs: readonly string[] = LEFTOVER_DIRS, now = Date.now()): string[] {
  const removed: string[] = [];
  for (const dir of dirs) {
    let names: string[];
    try {
      names = readdirSync(dir);
    } catch {
      continue;
    }
    for (const name of names) {
      if (!LEFTOVER.test(name)) continue;
      const path = join(dir, name);
      try {
        if (now - lstatSync(path).mtimeMs < STALE_MS) continue;
        rmSync(path, { recursive: true, force: true });
        removed.push(path);
      } catch {
        // Gone already, or not ours to remove: the next run tries again.
      }
    }
  }
  return removed;
}

export default function setup(): void {
  sweepLeftovers();
  // The land check built it just before and runs Rust tests that load it beside vitest: no rebuild under them.
  if (process.env.FIN_NODE_TEST_PREBUILT === "1") return;
  execFileSync("pnpm", ["--filter", "@finisher/fin-node", "build:test"], {
    stdio: "inherit",
    shell: process.platform === "win32",
  });
}
