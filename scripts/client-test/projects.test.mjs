// Which vitest project runs which test file (vitest.config.ts): the node project builds the
// fin-node addon before its first test, so a client test must never be one of its files.
import { test } from "node:test";
import assert from "node:assert/strict";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { createVitest } from "vitest/node";
import { walk } from "../walk.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const CLIENT_ROOTS = ["packages/ui/", "packages/i18n/", "packages/client-core/", "apps/client/", "apps/desktop/"];
const isClient = (path) => CLIENT_ROOTS.some((r) => path.startsWith(r));

/** Every project of `config` with its global setup, and every test file with the projects that collect it. */
async function projectsOf(config) {
  const before = process.env.FIN_TEST_CLI_HOMES;
  const vitest = await createVitest({ root: ROOT, config: join(ROOT, config), watch: false }, {}, { stdout: { write: () => true }, stderr: { write: () => true } });
  try {
    const collectedBy = new Map();
    for (const spec of await vitest.globTestSpecifications()) {
      const path = relative(ROOT, spec.moduleId).split("\\").join("/");
      collectedBy.set(path, [...(collectedBy.get(path) ?? []), spec.project.name]);
    }
    const setups = new Map(vitest.projects.map((p) => [p.name, p.config.globalSetup.map((f) => relative(ROOT, f).split("\\").join("/"))]));
    return { setups, collectedBy };
  } finally {
    await vitest.close();
    // The config names this run's CLI homes in the environment; this process is not a run.
    if (before === undefined) delete process.env.FIN_TEST_CLI_HOMES;
  }
}

const whole = await projectsOf("vitest.config.ts");
const testFiles = [...walk(ROOT)].filter((p) => /^(?:packages|apps)\/.*\.test\.tsx?$/.test(p));

test("client_projects_start_no_global_setup: no client test file is the node project's, and its projects build nothing first", () => {
  const waiting = testFiles.filter(isClient).filter((p) => !(whole.collectedBy.get(p) ?? []).every((name) => name === "client" || name === "client-dom"));
  assert.deepEqual(waiting, [], "collected by a project with a global setup");
  assert.deepEqual(whole.setups.get("client"), []);
  assert.deepEqual(whole.setups.get("client-dom"), []);
  assert.ok(testFiles.some((p) => p.startsWith("packages/ui/src/")), "the tree has client tests to place");
});

test("every test file is collected by exactly one project: .test.tsx by the DOM one, a client .test.ts by client, the rest by node", () => {
  const expected = (p) => (!isClient(p) ? "node" : p.endsWith(".tsx") ? "client-dom" : "client");
  const wrong = testFiles.filter((p) => JSON.stringify(whole.collectedBy.get(p)) !== JSON.stringify([expected(p)])).map((p) => `${p}: ${JSON.stringify(whole.collectedBy.get(p) ?? [])}, expected ${expected(p)}`);
  assert.deepEqual(wrong, []);
  assert.deepEqual(whole.collectedBy.get("packages/ui/src/components/Button.test.tsx"), ["client-dom"]);
  assert.deepEqual(whole.collectedBy.get("apps/client/src/test-environment.test.ts"), ["client"]);
});

test("the node project still builds the addon and the binaries before its tests", () => {
  assert.deepEqual(whole.setups.get("node"), ["apps/finisherd/test/support/cli-homes.ts", "packages/fin-node/test/build.ts", "apps/finisherd/test/support/fresh-bins.ts"]);
});

test("pnpm test:client's config has the two client projects, with the files the whole suite gives them", async () => {
  const client = await projectsOf("client.vitest.config.ts");
  assert.deepEqual([...client.setups].filter(([name]) => name !== ""), [["client", []], ["client-dom", []]]);
  assert.deepEqual([...client.collectedBy].sort(), [...whole.collectedBy].filter(([, names]) => names[0] !== "node").sort());
});
