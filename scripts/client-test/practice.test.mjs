// The test practice bites (docs/engineering/testing-client.md): one vitest run over the fixtures of
// practice/, on the client projects' own settings (client.vitest.config.ts), where every fixture but
// the slow one must fail, each for its setting.
import { before, test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const VITEST = join(dirname(createRequire(import.meta.url).resolve("vitest/package.json")), "vitest.mjs");
const ANSI = /\u001b\[[0-9;]*m/g;

let run;
before(() => {
  const out = mkdtempSync(join(tmpdir(), "fin-client-practice-"));
  try {
    const report = join(out, "report.json");
    const args = [VITEST, "run", "--config", "practice.config.ts", "--root", join(HERE, "practice"), "--reporter=default", "--reporter=json", `--outputFile.json=${report}`];
    const child = spawnSync(process.execPath, args, { encoding: "utf8", env: { ...process.env, CI: "", NO_COLOR: "1" } });
    const output = `${child.stdout}${child.stderr}`.replace(ANSI, "");
    const files = new Map(JSON.parse(readFileSync(report, "utf8")).testResults.map((f) => [basename(f.name), f]));
    run = { status: child.status, output, files };
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
});

/** The tests of a fixture file as `[title, status, first line of its failure]`. */
const results = (file) => run.files.get(file).assertionResults.map((t) => [t.title, t.status, (t.failureMessages[0] ?? "").split("\n")[0]]);

test("a test with no assertion fails", () => {
  assert.deepEqual(results("no-assertion.fixture.ts"), [["adds two numbers and checks nothing", "failed", "Error: expected any number of assertion, but got none"]]);
});

test(".only fails the test that carries it, also outside CI", () => {
  assert.deepEqual(results("only.fixture.ts"), [
    ["is the one test left on while debugging", "failed", "Error: [Vitest] Unexpected .only modifier. Remove it or pass --allowOnly argument to bypass this error"],
    ["is switched off by the test above", "skipped", ""],
  ]);
});

test("a replaced method, a stubbed global and a stubbed environment value are gone in the next test", () => {
  assert.deepEqual(results("leaks.fixture.ts"), [
    ["replaces a method and stubs a global and an environment value", "passed", ""],
    ["still has the replaced method", "failed", "AssertionError: expected 1 to be 2 // Object.is equality"],
    ["still has the stubbed global", "failed", "AssertionError: expected undefined to be 'stubbed' // Object.is equality"],
    ["still has the stubbed environment value", "failed", "AssertionError: expected undefined to be 'stubbed' // Object.is equality"],
  ]);
});

test("a console warning or error fails the DOM test that wrote it, naming the message; an expected one does not", () => {
  const quiet = "Error: a DOM test's output is quiet, and this one wrote:";
  assert.deepEqual(results("console.fixture.tsx").map(([title, status, first]) => [title, status, first]), [
    ["renders quietly", "passed", ""],
    ["writes an error", "failed", quiet],
    ["writes a warning", "failed", quiet],
    ["renders a list without keys", "failed", quiet],
    ["updates state outside act", "failed", quiet],
    ["expects the warning it provokes", "passed", ""],
  ]);
  const said = (title) => run.files.get("console.fixture.tsx").assertionResults.find((t) => t.title === title).failureMessages[0].split("\n")[1];
  assert.equal(said("writes an error"), "console.error: export failed: disk full");
  assert.equal(said("writes a warning"), "console.warn: the size prop is deprecated");
  assert.match(said("renders a list without keys"), /^console\.error: Each child in a list should have a unique "key" prop\./);
  assert.match(said("updates state outside act"), /^console\.error: An update to Counter inside a test was not wrapped in act\(\.\.\.\)\./);
});

test("fake timers a DOM test leaves on are gone in the next test", () => {
  assert.deepEqual(results("timers.fixture.tsx"), [
    ["turns fake timers on and leaves them on", "passed", ""],
    ["still has the fake timers", "failed", "AssertionError: expected false to be true // Object.is equality"],
  ]);
});

test("a test slower than 300 ms is named with its time, and passes", () => {
  assert.deepEqual(results("slow.fixture.ts"), [["takes longer than the slow threshold", "passed", ""], ["returns at once", "passed", ""]]);
  // Its 350 ms timer may take any longer on a loaded machine: three digits or more.
  assert.match(run.output, /✓ takes longer than the slow threshold \d{3,}ms/);
  assert.doesNotMatch(run.output, /returns at once/, "the fast test beside it is not listed");
});

test("the run fails", () => {
  assert.equal(run.status, 1);
});
