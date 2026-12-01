// The deletion test's helpers (P0 Task 5; fc §2.4 gate 2): which `plugin.list` rows the owner
// disables, how a native pack left out of a dev build is skipped, and the return leg every
// bundled plugin must have (P0 Decision 6).
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { RETURN_LEGS, assertReturnLegs, bundledRows, planDisable, shippedIds } from "./deletion-lib.mjs";
import { fileURLToPath } from "node:url";

const CAPTIONS = "@finisher/captions-basic";
const SPEECH = "@finisher/speech";
const ROOT = fileURLToPath(new URL("../../", import.meta.url));

const row = (id, source, extra = {}) => ({ id, source, version: "1.0.0", kind: "content", enabled: true, state: "active", ...extra });

test("bundled_rows_from_list", () => {
  const list = { plugins: [row("@acme/fonts", "registry"), row(CAPTIONS, "bundled"), row("@me/dev", "dev"), row(SPEECH, "bundled", { enabled: false })] };
  assert.deepEqual(
    bundledRows(list).map((r) => r.id),
    [CAPTIONS, SPEECH],
    "the bundled rows, in list order; registry and dev rows are not the deletion test's",
  );
  assert.deepEqual(bundledRows({ plugins: [] }), []);
  assert.throws(() => bundledRows({}), /plugins/, "a list without rows is not an empty one");
  const none = planDisable({ plugins: [row("@acme/fonts", "registry")] }, []);
  assert.deepEqual([none.disable, none.skipped], [[], []]);
  // The owner's switch is asked only of a row that is on; an off row is already what the leg needs.
  const plan = planDisable({ plugins: [row(CAPTIONS, "bundled"), row(SPEECH, "bundled", { enabled: false })] }, [CAPTIONS, SPEECH]);
  assert.deepEqual(plan.disable, [CAPTIONS]);
  assert.deepEqual(plan.skipped, []);
  assert.deepEqual(plan.rows.map((r) => r.id), [CAPTIONS, SPEECH]);
});

test("omitted_native_pack_skipped_with_reason", () => {
  // A dev build with no executable for this platform leaves a native pack out of the list (the
  // server's `bundled.ts` warns); the folder still ships, so the gap is the pack's omission.
  const plan = planDisable({ plugins: [row(CAPTIONS, "bundled")] }, [CAPTIONS, SPEECH]);
  assert.deepEqual(plan.disable, [CAPTIONS]);
  assert.equal(plan.skipped.length, 1);
  assert.equal(plan.skipped[0].id, SPEECH);
  assert.match(plan.skipped[0].reason, /omitted/);
  assert.match(plan.skipped[0].reason, /no executable for this platform/);
  assert.match(plan.skipped[0].line, /SKIP/);
  assert.match(plan.skipped[0].line, /@finisher\/speech/);
  assert.match(plan.skipped[0].line, /omitted/);
  // A row the list itself marks omitted is skipped the same way and never disabled.
  const marked = planDisable({ plugins: [row(CAPTIONS, "bundled"), row(SPEECH, "bundled", { omitted: true })] }, [CAPTIONS, SPEECH]);
  assert.deepEqual(marked.disable, [CAPTIONS]);
  assert.deepEqual(marked.skipped.map((s) => s.id), [SPEECH]);
  assert.deepEqual(marked.rows.map((r) => r.id), [CAPTIONS], "an omitted row is not one to check after the restart");
});

test("return_legs_cover_every_bundled_row", () => {
  const rows = [row(CAPTIONS, "bundled"), row(SPEECH, "bundled")];
  assertReturnLegs(rows, RETURN_LEGS);
  // Decision 6: a bundled row with no return leg fails, naming the plugin.
  assert.throws(() => assertReturnLegs([...rows, row("@finisher/new-pack", "bundled")], RETURN_LEGS), /@finisher\/new-pack has no return leg/);
  assert.throws(() => assertReturnLegs(rows, { [CAPTIONS]: RETURN_LEGS[CAPTIONS] }), /@finisher\/speech has no return leg/);
  assert.throws(() => assertReturnLegs(rows, { ...RETURN_LEGS, [SPEECH]: {} }), /@finisher\/speech's return leg names no scenario/);
  // Every pack the tree ships has a leg: a new `resources/plugins/bundled/<pack>` fails here
  // (and in the scenario) until its leg is written, omitted or not.
  const shipped = shippedIds(join(ROOT, "resources", "plugins", "bundled"));
  assert.ok(shipped.includes(CAPTIONS) && shipped.includes(SPEECH), `shipped: ${shipped}`);
  assertReturnLegs(
    shipped.map((id) => row(id, "bundled")),
    RETURN_LEGS,
  );
  // The speech leg is the speech scenario's step 8, named; the captions leg is this scenario's own.
  assert.deepEqual([RETURN_LEGS[SPEECH].scenario, RETURN_LEGS[SPEECH].step], ["speech", 8]);
  assert.equal(RETURN_LEGS[CAPTIONS].scenario, "deletion");
});

test("shipped_ids_reads_manifests", () => {
  const tmp = mkdtempSync(join(tmpdir(), "deletion-lib-"));
  try {
    for (const [dir, id] of [["b", "@finisher/b"], ["a", "@finisher/a"]]) {
      mkdirSync(join(tmp, dir));
      writeFileSync(join(tmp, dir, "finisher-plugin.json"), JSON.stringify({ id }));
    }
    writeFileSync(join(tmp, "README.md"), "not a pack");
    assert.deepEqual(shippedIds(tmp), ["@finisher/a", "@finisher/b"]);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
