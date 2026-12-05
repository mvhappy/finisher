import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { nativeFileNames } from "../../packages/fin-node/loader.js";
import { needsTestHooks, testHooksUnusable, writeFixtureOf } from "./fixture.mjs";
import { ROOT } from "./lib.mjs";

// Writing a fixture loads the test-hooks fin-node into this process only: the servers a scenario
// starts afterwards keep the build their scenario names (the production one by default). The
// variable once leaked, so in a full run every later scenario's finisherd loaded test hooks.
test("a fixture write leaves FIN_NODE_BINARY_DIR as it was", async (t) => {
  if (needsTestHooks(t)) return;
  const dir = mkdtempSync(join(tmpdir(), "e2e-fixture-"));
  const before = process.env.FIN_NODE_BINARY_DIR;
  try {
    delete process.env.FIN_NODE_BINARY_DIR;
    await writeFixtureOf("png", join(dir, "a.png"));
    assert.equal(existsSync(join(dir, "a.png")), true);
    assert.equal(process.env.FIN_NODE_BINARY_DIR, undefined);
    process.env.FIN_NODE_BINARY_DIR = "/elsewhere";
    await writeFixtureOf("png", join(dir, "b.png"));
    assert.equal(process.env.FIN_NODE_BINARY_DIR, "/elsewhere");
  } finally {
    if (before === undefined) delete process.env.FIN_NODE_BINARY_DIR;
    else process.env.FIN_NODE_BINARY_DIR = before;
    rmSync(dir, { recursive: true, force: true });
  }
});

/** A scratch test/native with this platform's binary name (empty: only the checks read it). */
function nativeDir() {
  const base = mkdtempSync(join(tmpdir(), "e2e-hooks-"));
  const dir = join(base, "native");
  mkdirSync(dir);
  writeFileSync(join(dir, nativeFileNames(process.platform, process.arch)[0]), "");
  return { base, dir };
}

test("testHooksUnusable: no binary, or one fin-node refuses, is a reason; a fresh one none; other errors propagate", () => {
  const { base, dir } = nativeDir();
  try {
    assert.match(testHooksUnusable({ dir: join(base, "none") }), /^no test-hooks build in /);
    mkdirSync(join(base, "empty"));
    assert.match(testHooksUnusable({ dir: join(base, "empty") }), /^no test-hooks build in .*looked for fin-node\./, "a dir without this platform's binary");
    const seen = [];
    const fresh = (o) => (seen.push(o), "fresh");
    const env = { X: "1" };
    assert.equal(testHooksUnusable({ dir: `${dir}/`, repo: "/r", env, check: fresh }), null);
    assert.deepEqual([seen[0].dir, seen[0].repo, seen[0].env], [`${dir}/`, "/r", env], "checked as fin-node's loader checks: one trailing separator");
    const refused = () => {
      throw new Error("@finisher/fin-node: the native binary in x/ was built from other Rust sources than this checkout's");
    };
    assert.match(testHooksUnusable({ dir, check: refused }), /^the test-hooks build is stale: .*built from other Rust sources/);
    const broken = () => {
      throw new TypeError("boom");
    };
    assert.throws(() => testHooksUnusable({ dir, check: broken }), /boom/);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

// fin-node's own check, against this checkout's sources (it needs git: a source export has none).
test("testHooksUnusable with fin-node's check: no stamp or another stamp is stale; FIN_NODE_ALLOW_STALE=1 loads it", { skip: !existsSync(join(ROOT, ".git")) && "not a git checkout" }, () => {
  const { base, dir } = nativeDir();
  try {
    assert.match(testHooksUnusable({ dir, env: {} }), /^the test-hooks build is stale: .*has no source stamp/);
    writeFileSync(join(dir, ".fin-node.sources.json"), JSON.stringify({ fingerprint: "0".repeat(64), commit: "c".repeat(40), dirty: false }));
    assert.match(testHooksUnusable({ dir, env: {} }), /^the test-hooks build is stale: .*built from other Rust sources/);
    assert.equal(testHooksUnusable({ dir, env: { FIN_NODE_ALLOW_STALE: "1" } }), null);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("needsTestHooks: skips with the reason; fails under FIN_REQUIRE_TEST_HOOKS=1; runs on a usable build", () => {
  const before = process.env.FIN_REQUIRE_TEST_HOOKS;
  const skipped = [];
  const t = { skip: (m) => skipped.push(m) };
  try {
    delete process.env.FIN_REQUIRE_TEST_HOOKS;
    assert.equal(needsTestHooks(t, null), false);
    assert.equal(needsTestHooks(t, "stale"), true);
    assert.deepEqual(skipped, ["stale (FIN_REQUIRE_TEST_HOOKS=1 makes this a failure)"]);
    process.env.FIN_REQUIRE_TEST_HOOKS = "1";
    assert.throws(() => needsTestHooks(t, "stale"), /^AssertionError.*stale \(FIN_REQUIRE_TEST_HOOKS=1/);
    assert.equal(skipped.length, 1);
  } finally {
    if (before === undefined) delete process.env.FIN_REQUIRE_TEST_HOOKS;
    else process.env.FIN_REQUIRE_TEST_HOOKS = before;
  }
});
