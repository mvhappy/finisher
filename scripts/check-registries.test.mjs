// Tests for scripts/check-registries.mjs (#230, XCUT-8 Task 2): REGISTRIES_DRIFT over a fixture
// root with a stub index emitter and a stub mirror emitter reading the index.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const INDEX = `
import { readdirSync } from "node:fs";
import { join } from "node:path";
export const name = "stub-index";
export const inputs = ["src/features"];
export const files = [{ path: "gen/index.txt", empty: "", stage: "index" }];
export async function outputs(root, stage) {
  return [{ path: "gen/index.txt", text: readdirSync(join(root, "src/features")).sort().map((f) => f + "\\n").join("") }];
}
`;
const MIRROR = `
import { readFileSync } from "node:fs";
import { join } from "node:path";
export const name = "stub-mirror";
export const inputs = [];
export const files = [{ path: "gen/mirror.txt", empty: "", stage: "mirror" }];
export async function outputs(root, stage) {
  return [{ path: "gen/mirror.txt", text: readFileSync(join(root, "gen/index.txt"), "utf8").toUpperCase() }];
}
`;

function tree(over = {}) {
  return fixtureRoot({
    "scripts/registries/stub-index.mjs": INDEX,
    "scripts/registries/stub-mirror.mjs": MIRROR,
    "src/features/a.ts": "",
    "src/features/b.ts": "",
    "gen/index.txt": "a.ts\nb.ts\n",
    "gen/mirror.txt": "A.TS\nB.TS\n",
    ...over,
  });
}

const check = (root) => runGate("./check-registries.mjs", ["--root", root]);

test("clean_tree_passes", () => {
  const root = tree();
  const r = check(root);
  assert.equal(r.code, 0, r.out);
  assert.equal(r.out, "");
});

test("edited_generated_file_reports_drift", () => {
  const root = tree({ "gen/index.txt": "a.ts\n" });
  const r = check(root);
  assert.equal(r.code, 1);
  assert.match(r.out, /^REGISTRIES_DRIFT: gen\/index\.txt differs; run pnpm regen$/m);
  // The mirror is computed from the regenerated index, not the committed one: it is clean.
  assert.doesNotMatch(r.out, /gen\/mirror\.txt/);
  assert.equal(readFileSync(join(root, "gen/index.txt"), "utf8"), "a.ts\n", "the check writes nothing");
});

test("source_change_without_regen_reports_both_stages", () => {
  const root = tree();
  writeFileSync(join(root, "src/features/c.ts"), "");
  const r = check(root);
  assert.equal(r.code, 1);
  assert.match(r.out, /REGISTRIES_DRIFT: gen\/index\.txt differs; run pnpm regen/);
  assert.match(r.out, /REGISTRIES_DRIFT: gen\/mirror\.txt differs; run pnpm regen/);
});

test("missing_generated_file_reports_drift", () => {
  const root = tree();
  rmSync(join(root, "gen/mirror.txt"));
  const r = check(root);
  assert.equal(r.code, 1);
  assert.match(r.out, /^REGISTRIES_DRIFT: gen\/mirror\.txt differs; run pnpm regen$/m);
});

test("failing_emitter_is_reported_as_drift", () => {
  const root = tree({ "scripts/registries/stub-mirror.mjs": MIRROR.replace("gen/index.txt\"), \"utf8\")", "gen/nope.txt\"), \"utf8\")") });
  const r = check(root);
  assert.equal(r.code, 1);
  assert.match(r.out, /REGISTRIES_DRIFT: the mirror stage failed/);
  assert.match(r.out, /GEN_REGISTRIES_EMITTER_FAILED stub-mirror/);
});

test("no_emitters_is_a_failure", () => {
  const root = fixtureRoot({ "src/a.ts": "" });
  const r = check(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /GEN_REGISTRIES_NO_EMITTERS/);
});
