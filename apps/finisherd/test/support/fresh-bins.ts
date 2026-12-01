// vitest globalSetup (#400, #507): every cargo-built binary the tests run from a cargo target dir is
// up to date where the tests would find it before the run. The tests resolve the first that exists
// in `cargoProfileDirs` order (`debugBin`, `resolveFinPath`, the eval package's `findBinary`), so
// only that copy is rebuilt, and one an earlier build left there (a release `fake-claude` from
// `pnpm e2e` under `CARGO_TARGET_DIR`) is never run stale. One built nowhere yet (a fresh checkout
// or target dir) is built in debug in the first target dir, where the tests look first: without it
// the eval suites cannot load and `fin` hooks spawn nothing (#507). With `CARGO_TARGET_DIR` set, a
// binary found only in the checkout's `target/` is built anew under it too, never rebuilt in the
// checkout (#762, AGENTS.md); its copy there is searched first, so the checkout's is not run. A
// `vitest run` therefore compiles whatever is stale or missing. One cargo call per package, with the arguments e2e uses: a
// combined `-p` selection would unify features and rebuild shared crates. Not under `CI`: CI builds
// the binaries itself, with the workspace's features, just before the run (land-check's `rust build`
// step and CI's Rust tests step also build the example), so a test never runs cargo, never waits on its lock (#1034). Runs after fin-node's
// setup (they share the cargo lock); bounded at 10 minutes each.
import { execFileSync } from "node:child_process";
import { existsSync, writeSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { cargoProfileDirs, REPO_ROOT } from "../../src/cargo-target.ts";

type Env = Record<string, string | undefined>;

/** Each binary the tests resolve from a cargo target dir, and the cargo selection that builds it. */
export const FRESH_BINS: Readonly<Record<string, readonly string[]>> = {
  fin: ["-p", "fin"],
  "fin-eval": ["-p", "fin-eval"],
  "fake-claude": ["-p", "fin-agent-fakes", "--bin", "fake-claude"],
  "fake-codex": ["-p", "fin-agent-fakes", "--bin", "fake-codex"],
  // An example, not a binary (`<profile>/examples/`): media.ts's `makeAv1Fixture` runs it, so no test runs cargo (#1034).
  "examples/make_fixture": ["-p", "fin-codecs", "--features", "testing", "--example", "make_fixture"],
};

export interface FreshBuild {
  /** The cargo target dir (`CARGO_TARGET_DIR` for the build). */
  readonly targetDir: string;
  readonly args: readonly string[];
  /** Built nowhere yet: built anew rather than rebuilt where it is. */
  readonly anew: boolean;
}

/** The builds that bring each listed binary up to date where the tests would run it. */
export function freshBuilds(repo: string = REPO_ROOT, env: Env = process.env): FreshBuild[] {
  const dirs = cargoProfileDirs(repo, env);
  const checkout = resolve(repo, "target");
  return Object.entries(FRESH_BINS).map(([name, selection]) => {
    const file = process.platform === "win32" ? `${name}.exe` : name;
    const dir = dirs.find((d) => existsSync(join(d, file)));
    // dirs[0] is CARGO_TARGET_DIR's when it is set: only then can it differ from the checkout's.
    const inCheckoutOnly = dir !== undefined && dirname(dir) === checkout && dirname(dirs[0]!) !== checkout;
    if (dir === undefined || inCheckoutOnly) return { targetDir: dirname(dirs[0]!), args: ["build", ...selection], anew: true };
    return { targetDir: dirname(dir), args: ["build", ...(basename(dir) === "release" ? ["--release"] : []), ...selection], anew: false };
  });
}

const ci = (env: Env) => env.CI !== undefined && env.CI !== "" && env.CI !== "false";

export default function setup(): void {
  if (ci(process.env)) return;
  for (const b of freshBuilds()) {
    // Written synchronously: `execFileSync` blocks the event loop, so a `console.log` would show after the build.
    if (b.anew) writeSync(2, `fresh-bins: ${b.args.at(-1)!} is built nowhere yet, building it: cargo ${b.args.join(" ")}\n`);
    execFileSync("cargo", [...b.args], { cwd: REPO_ROOT, stdio: "inherit", timeout: 600_000, env: { ...process.env, CARGO_TARGET_DIR: b.targetDir } });
  }
}
