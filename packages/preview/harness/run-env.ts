// The run's folders and the `fin` the client-path run calls (#317), kept apart from the Playwright
// fixtures so the unit tests can check them without a browser.
import { mkdirSync, mkdtempSync, realpathSync } from "node:fs";
import { join, resolve } from "node:path";

type Env = Record<string, string | undefined>;

export interface RunRoot {
  readonly root: string;
  readonly serverData: string;
  readonly projectRoot: string;
}

/**
 * A fresh folder under `base` holding the server data and the server's only project root. The
 * paths are canonical (`realpath`), as the server canonicalises a project's folder
 * (`project-place.ts`): a temp dir behind a link (macOS `/var` → `/private/var`, a Windows 8.3
 * short TEMP) would otherwise never compare equal to what the server reports.
 */
export function makeRunRoot(base: string): RunRoot {
  const root = realpathSync(mkdtempSync(join(base, "fin-harness-")));
  const serverData = join(root, "server-data");
  const projectRoot = join(root, "projects");
  mkdirSync(serverData, { mode: 0o700 });
  mkdirSync(projectRoot);
  return { root, serverData, projectRoot };
}

/** The command that builds the `fin` the run uses (`finBinary`): the profile CI builds too. */
export const FIN_BUILD = "cargo build --release -p fin";

/**
 * The `fin` that `FIN_BUILD` makes: the release profile of `CARGO_TARGET_DIR` (else the checkout's
 * `target/`) only, so a stale build of another profile or target dir is never picked.
 */
export function finBinary(repo: string, env: Env = process.env, platform = process.platform): string {
  return join(resolve(repo, env.CARGO_TARGET_DIR || "target"), "release", platform === "win32" ? "fin.exe" : "fin");
}

/** Variables `fin` reads that must not leak in from the caller (as `crates/fin/tests/support/mod.rs` `fin_cmd` clears them). */
const SCRUBBED = [
  "FIN_SERVER",
  "FIN_OFFLINE_SNAPSHOT",
  "FIN_TEST_COMMIT_GATE",
  "FIN_DEADLINE_S",
  "DO_NOT_TRACK",
  "FIN_DIAGNOSTICS",
  "FIN_SESSION",
  "FIN_CALL",
  "FIN_CALL_IDEM",
  "FIN_TEST_PANIC",
  "FIN_CREDENTIAL",
  "FIN_PROJECT_DIR",
  "FIN_TEST_AUTH_GATE",
  "FIN_TEST_ALIASES",
  "FIN_TEST_OUTPUT_FIXTURE",
] as const;

/** `fin`'s environment for this run's server: the caller's, scrubbed as the CLI tests do, every answer checked against its declared output. */
export function finEnv(serverData: string, env: Env = process.env): Env {
  const out: Env = { ...env, FIN_SERVER_DATA: serverData, FIN_SECRETS: "file", FIN_TEST_CHECK_OUTPUT: "1" };
  for (const name of SCRUBBED) delete out[name];
  return out;
}
