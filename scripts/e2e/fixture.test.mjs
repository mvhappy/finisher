import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TEST_NATIVE_DIR, writeFixtureOf } from "./fixture.mjs";

// Writing a fixture loads the test-hooks fin-node into this process only: the servers a scenario
// starts afterwards keep the build their scenario names (the production one by default). The
// variable once leaked, so in a full run every later scenario's finisherd loaded test hooks.
test("a fixture write leaves FIN_NODE_BINARY_DIR as it was", { skip: !existsSync(TEST_NATIVE_DIR) && "no test-hooks build" }, async () => {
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
