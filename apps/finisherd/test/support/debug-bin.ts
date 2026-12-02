// A workspace binary the tests run (`fake-claude`, `fake-codex`, `fin`, the example `examples/make_fixture`): `release` then `debug`
// (CI builds `--release`, a local `cargo build` makes `debug`), under CARGO_TARGET_DIR when it is
// set, then the checkout's `target/` (`cargoProfileDirs`, as `resolveFinPath` searches); `.exe` on
// Windows. The first that exists, else the checkout's debug path, so a missing build is reported by
// the caller's own check. The global setup (`support/fresh-bins.ts`) rebuilds that first copy
// before the run, or builds one in debug where none exists, so a binary resolved here must be in its `FRESH_BINS` (a test checks). With FIN_REQUIRE_SERVER=1 (CI) a missing binary fails its tests instead
// of skipping them: `skipWithoutBin` is then false and `needBin` throws (readiness audit XCUT-2).
import { existsSync } from "node:fs";
import { basename, join } from "node:path";
import { cargoProfileDirs, REPO_ROOT } from "../../src/cargo-target.ts";

type Env = Record<string, string | undefined>;

export function debugBin(name: string, repo: string = REPO_ROOT, env: Env = process.env): string {
  const file = process.platform === "win32" ? `${name}.exe` : name;
  const dirs = cargoProfileDirs(repo, env);
  const fallback = join(dirs.filter((d) => basename(d) === "debug").at(-1)!, file);
  return dirs.map((d) => join(d, file)).find((p) => existsSync(p)) ?? fallback;
}

/** Whether a missing test binary fails its tests (CI's `FIN_REQUIRE_SERVER=1`) instead of skipping them. */
export const binRequired = (env: Env = process.env): boolean => env.FIN_REQUIRE_SERVER === "1";

/** For `test.skipIf`: skip only when the binary is missing and not required. */
export const skipWithoutBin = (path: string, env: Env = process.env): boolean => !existsSync(path) && !binRequired(env);

/** The binary's path, or a failure naming the build that makes it. */
export function needBin(path: string): string {
  if (!existsSync(path)) throw new Error(`${path} is missing: build it with cargo build (FIN_REQUIRE_SERVER=1 fails rather than skips)`);
  return path;
}
