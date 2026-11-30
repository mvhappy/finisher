// Tests for scripts/check-handbook.mjs (P0 Task 6): HANDBOOK_DRIFT over a fixture root with a stub
// renderer, and the real tree against the real example.
import { test } from "node:test";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const STUB = 'import { readFileSync } from "node:fs";\nimport { join } from "node:path";\nexport const render = (root) => readFileSync(join(root, "rows.txt"), "utf8").toUpperCase();\n';
const PAGE = "docs/plugins/host-features.md";

function tree(page, over = {}) {
  return fixtureRoot({ "stub-render.mjs": STUB, "rows.txt": "a\nb\n", ...(page === null ? {} : { [PAGE]: page }), ...over });
}
const check = (root) => runGate("./check-handbook.mjs", ["--root", root, "--renderer", join(root, "stub-render.mjs")]);

test("clean_tree_passes", () => {
  const r = check(tree("A\nB\n"));
  assert.equal(r.code, 0, r.out);
  assert.equal(r.out, "");
});

test("drift_fails_with_the_regen_command", () => {
  const r = check(tree("A\nB\nC\n"));
  assert.equal(r.code, 1);
  assert.match(r.out, /HANDBOOK_DRIFT: docs\/plugins\/host-features\.md differs from the rows of HOST_FEATURES; run pnpm regen/);
});

test("a_missing_page_fails_with_the_regen_command", () => {
  const r = check(tree(null));
  assert.equal(r.code, 1);
  assert.match(r.out, /HANDBOOK_DRIFT: docs\/plugins\/host-features\.md is missing; run pnpm regen/);
});

test("real_tree_matches", { timeout: 600_000 }, () => {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const r = runGate("./check-handbook.mjs", ["--root", root]);
  assert.equal(r.code, 0, r.out);
  assert.equal(r.out, "");
});
