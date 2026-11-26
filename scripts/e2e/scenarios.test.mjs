import { test } from "node:test";
import assert from "node:assert/strict";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot } from "../gate-helpers.mjs";
import { loadScenarios, scenarioBuilds, scenarioFiles } from "./scenarios.mjs";

const RUN = "export async function run() {}\n";
const dirOf = (files) => fixtureRoot(files);

test("scenarios_are_the_modules_that_declare_one", async () => {
  const dir = dirOf({
    "b.mjs": `export const SCENARIO = { order: 10 };\n${RUN}`,
    "a.mjs": `export const SCENARIO = { order: 20, builds: [["cargo", ["build", "-p", "x"]]], deadlineFactor: 2 };\n${RUN}`,
    "a-lib.mjs": "throw new Error('a helper is never imported');\n",
    "a.test.mjs": `export const SCENARIO = { order: 30 };\n${RUN}`,
    "notes.mjs": "// export const SCENARIO = { order: 40 };\nexport const x = 1;\n",
  });
  assert.deepEqual(
    scenarioFiles(dir).map((s) => s.name),
    ["a", "b"],
  );
  const loaded = await loadScenarios(dir);
  assert.deepEqual(
    loaded.map((s) => [s.name, s.order, s.deadlineFactor, s.builds.length]),
    [
      ["b", 10, 1, 0],
      ["a", 20, 2, 1],
    ],
  );
});

test("a_tied_order_runs_in_name_order", async () => {
  const dir = dirOf({
    "preview.mjs": `export const SCENARIO = { order: 240 };\n${RUN}`,
    "codex.mjs": `export const SCENARIO = { order: 240 };\n${RUN}`,
    "basic.mjs": `export const SCENARIO = { order: 10 };\n${RUN}`,
  });
  assert.deepEqual(
    (await loadScenarios(dir)).map((s) => s.name),
    ["basic", "codex", "preview"],
  );
});

test("a_module_that_runs_without_a_declaration_is_refused", async () => {
  const dir = dirOf({ "a.mjs": `export const SCENARIO = { order: 10 };\n${RUN}`, "forgot.mjs": RUN, "b-lib.mjs": "export function helper() {}\n" });
  await assert.rejects(loadScenarios(dir), /E2E_SCENARIO_FORM forgot: exports run\(\) but declares no SCENARIO/);
});

test("a_malformed_declaration_is_refused", async () => {
  const dir = dirOf({
    "norun.mjs": "export const SCENARIO = { order: 10 };\n",
    "noorder.mjs": `export const SCENARIO = { order: "1" };\n${RUN}`,
    "badbuild.mjs": `export const SCENARIO = { order: 30, builds: ["cargo build"] };\n${RUN}`,
    "badfactor.mjs": `export const SCENARIO = { order: 40, deadlineFactor: 0 };\n${RUN}`,
  });
  const err = await loadScenarios(dir).then(
    () => assert.fail("loaded"),
    (e) => e.message,
  );
  assert.match(err, /E2E_SCENARIO_FORM norun: no exported run\(\)/);
  assert.match(err, /E2E_SCENARIO_FORM noorder: SCENARIO\.order is not an integer/);
  assert.match(err, /E2E_SCENARIO_FORM badbuild: SCENARIO\.builds/);
  assert.match(err, /E2E_SCENARIO_FORM badfactor: SCENARIO\.deadlineFactor/);
});

test("a_build_two_scenarios_need_runs_once", () => {
  const x = ["cargo", ["build", "-p", "x"]];
  const y = ["cargo", ["build", "-p", "y"]];
  assert.deepEqual(scenarioBuilds([{ builds: [x] }, { builds: [y, x] }, { builds: [] }]), [x, y]);
});

test("the repository's scenarios load", async () => {
  const scenarios = await loadScenarios(dirname(fileURLToPath(import.meta.url)));
  assert.ok(scenarios.length > 0);
  assert.equal(scenarios[0].name, "basic", "basic runs first");
  assert.ok(scenarios.every((s) => !s.name.endsWith("-lib")));
});
