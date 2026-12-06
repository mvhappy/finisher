// Which vitest project runs which test file (vitest.config.ts): the node project builds the
// fin-node addon before its first test, so a client test must never be one of its files.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { createVitest } from "vitest/node";
import { walk } from "../walk.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const CLIENT_ROOTS = ["packages/ui/", "packages/i18n/", "packages/client-core/", "apps/client/", "apps/desktop/"];
const isClient = (path) => CLIENT_ROOTS.some((r) => path.startsWith(r));

// Files no tree has to hold: where each would be collected is the projects' globs' answer.
const PLACED = {
  "apps/client/src/editor/timeline.test.ts": "client",
  "apps/desktop/src/main/window.test.ts": "client",
  "apps/desktop/test/launch.test.ts": "client",
  "packages/client-core/src/session.test.ts": "client",
  "packages/i18n/test/plural.test.ts": "client",
  "apps/client/src/App.test.tsx": "client-dom",
  "packages/ui/test/Menu.test.tsx": "client-dom",
  "apps/finisherd/test/jobs.test.ts": "node",
  "packages/contracts/src/envelopes.test.ts": "node",
};

/**
 * Every project of `config` with its global setup and what its tests run in, the root's own
 * settings, every test file with the projects that collect it, and the projects whose globs
 * take each path of PLACED.
 */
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
    const runsIn = new Map(vitest.projects.map((p) => [p.name, { environment: p.config.environment, env: p.config.env }]));
    const placed = Object.fromEntries(Object.keys(PLACED).map((path) => [path, vitest.projects.filter((p) => p.matchesTestGlob(join(ROOT, path))).map((p) => p.name)]));
    const root = { globalSetup: vitest.config.globalSetup, written: (await import(join(ROOT, config))).default.test };
    return { setups, runsIn, collectedBy, placed, root };
  } finally {
    await vitest.close();
    // The config names this run's CLI homes in the environment; this process is not a run.
    if (before === undefined) delete process.env.FIN_TEST_CLI_HOMES;
  }
}

const whole = await projectsOf("vitest.config.ts");
const client = await projectsOf("client.vitest.config.ts");
const testFiles = [...walk(ROOT)].filter((p) => /^(?:packages|apps)\/.*\.test\.tsx?$/.test(p));

test("client_projects_start_no_global_setup: no client test file is the node project's, and its projects build nothing first", () => {
  const waiting = testFiles.filter(isClient).filter((p) => !(whole.collectedBy.get(p) ?? []).every((name) => name === "client" || name === "client-dom"));
  assert.deepEqual(waiting, [], "collected by a project with a global setup");
  assert.deepEqual(whole.setups.get("client"), []);
  assert.deepEqual(whole.setups.get("client-dom"), []);
  assert.ok(testFiles.some((p) => p.startsWith("packages/ui/src/")), "the tree has client tests to place");
  // vitest runs the root's global setup for every run, the client-only one too.
  assert.deepEqual(whole.root.globalSetup, [], "the root has no global setup");
  assert.equal(whole.root.written.globalSetup, undefined);
});

test("every test file is collected by exactly one project: .test.tsx by the DOM one, a client .test.ts by client, the rest by node", () => {
  const expected = (p) => (!isClient(p) ? "node" : p.endsWith(".tsx") ? "client-dom" : "client");
  const wrong = testFiles.filter((p) => JSON.stringify(whole.collectedBy.get(p)) !== JSON.stringify([expected(p)])).map((p) => `${p}: ${JSON.stringify(whole.collectedBy.get(p) ?? [])}, expected ${expected(p)}`);
  assert.deepEqual(wrong, []);
  assert.deepEqual(whole.collectedBy.get("packages/ui/src/components/Button.test.tsx"), ["client-dom"]);
});

test("an app's or a client package's .test.ts is the client project's, with no page and none of the server's test environment", () => {
  assert.deepEqual(whole.placed, Object.fromEntries(Object.entries(PLACED).map(([path, name]) => [path, [name]])));
  assert.equal(whole.runsIn.get("client").environment, "node");
  assert.equal(whole.runsIn.get("client-dom").environment, "happy-dom");
  for (const name of ["client", "client-dom"]) assert.deepEqual(whole.runsIn.get(name).env, { FIN_SECRETS: "file" }, name);
  assert.ok(whole.runsIn.get("node").env.FIN_NODE_BINARY_DIR, "the node project names the addon's test build");
});

test("the node project still builds the addon and the binaries before its tests", () => {
  assert.deepEqual(whole.setups.get("node"), ["apps/finisherd/test/support/cli-homes.ts", "packages/fin-node/test/build.ts", "apps/finisherd/test/support/fresh-bins.ts"]);
});

test("pnpm test:client's config has the two client projects, with the files the whole suite gives them", () => {
  assert.deepEqual([...client.setups].filter(([name]) => name !== ""), [["client", []], ["client-dom", []]]);
  assert.deepEqual([...client.collectedBy].sort(), [...whole.collectedBy].filter(([, names]) => names[0] !== "node").sort());
  assert.deepEqual(client.placed, Object.fromEntries(Object.entries(PLACED).map(([path, name]) => [path, name === "node" ? [] : [name]])));
  assert.deepEqual(client.root.globalSetup, []);
});

test("both configs, and the practice proofs', set the slow-test threshold themselves: 300 ms", async () => {
  // 300 is vitest's default too, so the value is read as written, not as resolved.
  const practice = await projectsOf("scripts/client-test/practice/practice.config.ts");
  assert.equal(whole.root.written.slowTestThreshold, 300);
  assert.equal(client.root.written.slowTestThreshold, 300);
  assert.equal(practice.root.written.slowTestThreshold, 300);
});

test("the root's React is packages/ui's: two versions would give every DOM test two Reacts", () => {
  const pins = (path) => JSON.parse(readFileSync(join(ROOT, path), "utf8")).devDependencies;
  const names = ["react", "react-dom", "@types/react", "@types/react-dom"];
  const of = (path) => Object.fromEntries(names.map((n) => [n, pins(path)[n]]));
  assert.deepEqual(of("package.json"), of("packages/ui/package.json"));
  assert.match(pins("package.json").react, /^\d+\.\d+\.\d+$/);
});
