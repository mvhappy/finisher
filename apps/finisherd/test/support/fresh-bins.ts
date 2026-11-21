// vitest globalSetup (#400): every cargo-built binary the tests run from a cargo target dir is
// brought up to date where the tests would find it, so one an earlier build left there (a
// release `fake-claude` from `pnpm e2e` under `CARGO_TARGET_DIR`) is never run stale. The tests
// resolve the first that exists in `cargoProfileDirs` order (`debugBin`, `resolveFinPath`, the
// eval package's `findBinary`), so only that copy is rebuilt; none is built anew (a single-file
// `vitest run` may still compile when a source changed). One cargo call per package, with the
// arguments e2e uses: a combined `-p` selection would unify features and rebuild shared crates.
// Not under `CI`: CI builds the binaries itself, with the workspace's features, just before the
// run. Runs after fin-node's setup (they share the cargo lock); bounded at 10 minutes each.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { cargoProfileDirs, REPO_ROOT } from "../../src/cargo-target.ts";

type Env = Record<string, string | undefined>;

/** Each binary the tests resolve from a cargo target dir, and the cargo selection that builds it. */
export const FRESH_BINS: Readonly<Record<string, readonly string[]>> = {
  fin: ["-p", "fin"],
  "fin-eval": ["-p", "fin-eval"],
  "fake-claude": ["-p", "fin-agent-fakes", "--bin", "fake-claude"],
  "fake-codex": ["-p", "fin-agent-fakes", "--bin", "fake-codex"],
};

export interface FreshBuild {
  /** The cargo target dir (`CARGO_TARGET_DIR` for the build). */
  readonly targetDir: string;
  readonly args: readonly string[];
}

/** The builds that bring each listed binary up to date where the tests would run it. */
export function freshBuilds(repo: string = REPO_ROOT, env: Env = process.env): FreshBuild[] {
  const dirs = cargoProfileDirs(repo, env);
  return Object.entries(FRESH_BINS).flatMap(([name, selection]) => {
    const file = process.platform === "win32" ? `${name}.exe` : name;
    const dir = dirs.find((d) => existsSync(join(d, file)));
    if (dir === undefined) return [];
    return [{ targetDir: dirname(dir), args: ["build", ...(basename(dir) === "release" ? ["--release"] : []), ...selection] }];
  });
}

const ci = (env: Env) => env.CI !== undefined && env.CI !== "" && env.CI !== "false";

export default function setup(): void {
  if (ci(process.env)) return;
  for (const b of freshBuilds()) {
    execFileSync("cargo", [...b.args], { cwd: REPO_ROOT, stdio: "inherit", timeout: 600_000, env: { ...process.env, CARGO_TARGET_DIR: b.targetDir } });
  }
}
