import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { testHooksUnusable, writeFixtureOf } from "./fixture.mjs";

// Writing a fixture loads the test-hooks fin-node into this process only: the servers a scenario
// starts afterwards keep the build their scenario names (the production one by default). The
// variable once leaked, so in a full run every later scenario's finisherd loaded test hooks.
test("a fixture write leaves FIN_NODE_BINARY_DIR as it was", { skip: testHooksUnusable() ?? false }, async () => {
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

test("testHooksUnusable: a missing build or one fin-node refuses as stale skips; a fresh one runs", () => {
  const dir = mkdtempSync(join(tmpdir(), "e2e-hooks-"));
  try {
    assert.match(testHooksUnusable({ dir: join(dir, "none") }), /^no test-hooks build/);
    mkdirSync(join(dir, "native"));
    const seen = [];
    const fresh = (o) => (seen.push(o.dir), "fresh");
    assert.equal(testHooksUnusable({ dir: join(dir, "native"), check: fresh }), null);
    assert.deepEqual(seen, [`${join(dir, "native")}/`], "checked as fin-node loads it: the dir with a trailing separator");
    const stale = () => {
      throw new Error("@finisher/fin-node: the native binary in x/ was built from other Rust sources than this checkout's");
    };
    assert.match(testHooksUnusable({ dir: join(dir, "native"), check: stale }), /^the test-hooks build is stale: .*built from other Rust sources/);
    // fin-node's own check against this checkout: a build with no source stamp is refused.
    assert.match(testHooksUnusable({ dir: join(dir, "native"), env: {} }), /^the test-hooks build is stale: .*has no source stamp/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
