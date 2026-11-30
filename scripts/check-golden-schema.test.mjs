import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { carriesVersion, check, exemption, modelVersionOf, staleGoldens } from "./check-golden-schema.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { fileURLToPath } from "node:url";

const SCHEMA = "packages/core-types/schema/fin-core.schema.json";

function git(root, ...args) {
  const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: root, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

function put(root, files) {
  for (const [path, text] of Object.entries(files)) {
    if (text === null) {
      rmSync(join(root, path));
      continue;
    }
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), typeof text === "string" ? text : `${JSON.stringify(text, null, 2)}\n`);
  }
}

function commit(root, files) {
  put(root, files);
  git(root, "add", "-A");
  git(root, "commit", "-q", "--allow-empty", "-m", "x");
  return git(root, "rev-parse", "HEAD");
}

const project = (v) => ({ project: { id: "p", schemaVersion: v } });

/** A repo at schema 11 with goldens of every kind; returns its root and that commit. */
function repo() {
  const root = fixtureRoot({});
  git(root, "init", "-q");
  const base = commit(root, {
    [SCHEMA]: { "x-schemaVersion": 11 },
    "crates/fin-wasm/tests/golden/fonts.json": project(11),
    "crates/fin-core/tests/eval_corpus/projects/a.json": project(11),
    "crates/fin-core/tests/upgrade_golden/snapshot_v11.json": project(11),
    "crates/fin-store/tests/fixtures/u2s1/folder/finisher.project.json": { schemaVersion: 11 },
    "crates/fin-store/tests/fixtures/4a/expected_v11.json": { schemaVersion: 11 },
    "crates/fin-audio/tests/a0/plans/01-eq.json": project(11),
    "third_party/skew-client.json": { commit: null, schemaVersion: 11 },
    "crates/fin-core/tests/old.json": project(9),
    "crates/fin-core/tests/v110.json": { schemaVersion: 110 },
    "crates/fin/tests/fixtures/rpc/snapshot-get.response.ndjson": '{"id":1,"result":{"project":{"schemaVersion":11}}}\n',
  });
  return { root, base };
}

test("a bump that leaves a current-schema golden unchanged is caught; the by-design old files are exempt", () => {
  const { root, base } = repo();
  const head = commit(root, { [SCHEMA]: { "x-schemaVersion": 12 }, "crates/fin-core/tests/eval_corpus/projects/a.json": project(12) });
  const r = check(root, base, head);
  assert.equal(r.from, 11);
  assert.equal(r.to, 12);
  assert.deepEqual(r.stale, ["crates/fin-wasm/tests/golden/fonts.json", "crates/fin/tests/fixtures/rpc/snapshot-get.response.ndjson"]);
  assert.deepEqual(r.exempt.map((e) => e.path).sort(), [
    "crates/fin-audio/tests/a0/plans/01-eq.json",
    "crates/fin-core/tests/upgrade_golden/snapshot_v11.json",
    "crates/fin-store/tests/fixtures/4a/expected_v11.json",
    "crates/fin-store/tests/fixtures/u2s1/folder/finisher.project.json",
    "third_party/skew-client.json",
  ]);
  const gate = runGate("./check-golden-schema.mjs", ["--root", root, "--base", base, "--head", head]);
  assert.equal(gate.code, 1);
  assert.match(gate.out, /crates\/fin-wasm\/tests\/golden\/fonts\.json still carries "schemaVersion": 11 after the bump 11 → 12/);
});

test("re-blessing (or removing) the golden passes; so does a range without a bump", () => {
  const { root, base } = repo();
  commit(root, { [SCHEMA]: { "x-schemaVersion": 12 }, "crates/fin-core/tests/eval_corpus/projects/a.json": project(12) });
  const fixed = commit(root, {
    "crates/fin-wasm/tests/golden/fonts.json": project(12),
    "crates/fin/tests/fixtures/rpc/snapshot-get.response.ndjson": '{"id":1,"result":{"project":{"schemaVersion":12}}}\n',
  });
  assert.deepEqual(check(root, base, fixed).stale, []);
  const gone = commit(root, { "crates/fin-wasm/tests/golden/fonts.json": null, "crates/fin/tests/fixtures/rpc/snapshot-get.response.ndjson": null });
  assert.deepEqual(check(root, base, gone).stale, []);
  const { root: r2, base: b2 } = repo();
  const same = commit(r2, { "crates/fin-core/src/lib.rs": "// no bump\n" });
  const out = runGate("./check-golden-schema.mjs", ["--root", r2, "--base", b2, "--head", same]);
  assert.equal(out.code, 0);
  assert.match(out.out, /no schema bump \(11 → 11\)/);
});

test("LAND_BASE and LAND_HEAD are the defaults; without a base it refuses", () => {
  const { root, base } = repo();
  const head = commit(root, { [SCHEMA]: { "x-schemaVersion": 12 } });
  const r = spawnSync(process.execPath, [fileURLToPath(new URL("./check-golden-schema.mjs", import.meta.url)), "--root", root], {
    encoding: "utf8", env: { ...process.env, LAND_BASE: base, LAND_HEAD: head },
  });
  assert.equal(r.status, 1, r.stdout);
  const none = spawnSync(process.execPath, [fileURLToPath(new URL("./check-golden-schema.mjs", import.meta.url)), "--root", root], {
    encoding: "utf8", env: { ...process.env, LAND_BASE: "", LAND_HEAD: "" },
  });
  assert.equal(none.status, 2);
});

test("an older tree without x-schemaVersion is read from the model's constant", () => {
  const root = fixtureRoot({});
  git(root, "init", "-q");
  const base = commit(root, { "crates/fin-core/src/model.rs": "pub const SCHEMA_VERSION: u32 = 2;\n", "g.json": { schemaVersion: 2 } });
  const head = commit(root, { "crates/fin-core/src/model.rs": "pub const SCHEMA_VERSION: u32 = 3;\n" });
  assert.deepEqual(check(root, base, head), { from: 2, to: 3, stale: ["g.json"], exempt: [] });
  assert.equal(modelVersionOf("pub const SCHEMA_VERSION: u32 = REAL_SCHEMA_VERSION;\npub const REAL_SCHEMA_VERSION: u32 = 13;"), 13);
});

test("the pure rule: carriesVersion is exact, staleGoldens needs the same blob", () => {
  assert.equal(carriesVersion('{"schemaVersion": 11}', 11), true);
  assert.equal(carriesVersion('{"schemaVersion":110}', 11), false);
  assert.equal(carriesVersion('{"schemaVersion": 1.5}', 1), false);
  const base = [{ path: "a.json", blob: "1", text: '{"schemaVersion": 4}' }, { path: "b.json", blob: "2", text: '{"schemaVersion": 4}' }];
  assert.deepEqual(staleGoldens({ oldVersion: 4, base, headBlob: (p) => (p === "a.json" ? "1" : "9") }), { stale: ["a.json"], exempt: [] });
  assert.match(exemption("x/upgrade_golden/y.json"), /upcasters/);
  assert.equal(exemption("crates/fin-wasm/tests/golden/fonts.json"), null);
});

test("a tree whose schema version cannot be read fails loudly instead of passing as no bump", () => {
  const { root, base } = repo();
  const head = commit(root, { [SCHEMA]: { title: "no version" } });
  assert.throws(() => check(root, base, head), /cannot read the schema version/);
  const gate = runGate("./check-golden-schema.mjs", ["--root", root, "--base", base, "--head", head]);
  assert.equal(gate.code, 2);
  assert.match(gate.out, /cannot read the schema version at/);
});
