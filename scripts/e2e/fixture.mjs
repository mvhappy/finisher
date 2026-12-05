import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { nativeFileNames } from "../../packages/fin-node/loader.js";
import { checkNativeSources } from "../../packages/fin-node/source-stamp.js";
import { ROOT } from "./lib.mjs";

/** The fin-node `test-hooks` build (fin-probe's fixture writers, generated test fonts). */
export const TEST_NATIVE_DIR = join(ROOT, "packages", "fin-node", "test", "native");

/**
 * Why a test that loads the test-hooks build cannot run in this checkout, or null when it can: no
 * binary for this platform, or one fin-node refuses as built from other Rust sources (#1103), as
 * its loader decides. A land check whose gate tests run before or without `fin-node build:test`
 * finds whatever build an earlier entry left in the runner's checkout: the gate test skips there,
 * and fails where the build was just made (`FIN_REQUIRE_TEST_HOOKS=1`). Other errors propagate.
 */
export function testHooksUnusable({ dir = TEST_NATIVE_DIR, repo = ROOT, env = process.env, check = checkNativeSources, platform = process.platform, arch = process.arch } = {}) {
  const at = `${dir.replace(/[\\/]+$/, "")}/`;
  const names = nativeFileNames(platform, arch);
  if (!names.some((n) => existsSync(at + n))) return `no test-hooks build in ${at} (looked for ${names.join(", ")}; pnpm --filter @finisher/fin-node build:test)`;
  try {
    check({ dir: at, repo, env, exists: existsSync, readFile: (p) => readFileSync(p, "utf8") });
    return null;
  } catch (e) {
    if (e instanceof Error && e.message.startsWith("@finisher/fin-node:")) return `the test-hooks build is stale: ${e.message}`;
    throw e;
  }
}

/** Skips test `t` (returns true) when the test-hooks build is unusable; fails it instead under `FIN_REQUIRE_TEST_HOOKS=1`. */
export function needsTestHooks(t, why = testHooksUnusable()) {
  if (why === null) return false;
  const msg = `${why} (FIN_REQUIRE_TEST_HOOKS=1 makes this a failure)`;
  if (process.env.FIN_REQUIRE_TEST_HOOKS === "1") assert.fail(msg);
  t.skip(msg);
  return true;
}

/**
 * fin-node's `test-hooks` build, loaded into this process (fin-node reads `FIN_NODE_BINARY_DIR`
 * once, at its first import). The variable is set only for the import: the servers a scenario
 * starts afterwards keep the build their scenario names, the production one unless it passes
 * `FIN_NODE_BINARY_DIR` itself.
 */
export async function testHooksFinNode() {
  const before = process.env.FIN_NODE_BINARY_DIR;
  process.env.FIN_NODE_BINARY_DIR = TEST_NATIVE_DIR;
  try {
    return await import(pathToFileURL(join(ROOT, "packages", "fin-node", "index.js")).href);
  } finally {
    if (before === undefined) delete process.env.FIN_NODE_BINARY_DIR;
    else process.env.FIN_NODE_BINARY_DIR = before;
  }
}

async function hooks() {
  const { testHooks } = await testHooksFinNode();
  if (!testHooks) throw new Error("fin-node test-hooks build is missing (pnpm --filter @finisher/fin-node build:test)");
  return testHooks;
}

/** Writes a real MP4 (30 fps, 48 kHz stereo audio; 10 s unless `seconds`) with fin-probe's fixture writer. */
export async function writeFixture(path, seconds = 10) {
  (await hooks()).writeFixtureMp4(path, { seconds, fps: 30, audio: true, sampleRate: 48000 });
}

/** Writes a fixture of another kind (`png`, `dotlottie`, `wav:<seconds>`, …; see fin-node's `testHooks.writeFixture`). */
export async function writeFixtureOf(kind, path) {
  (await hooks()).writeFixture(kind, path);
}

/** A generated test font's bytes (`sans`, `rtl`, `han`, `latinBold`). */
export async function testFont(name) {
  return (await hooks()).testFont(name);
}
