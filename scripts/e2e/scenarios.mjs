// The e2e scenarios, found by listing this directory (#230 Task 9: the hand-kept list in
// `scripts/e2e.mjs` conflicted in every merge that added a scenario). A scenario is a module
// `scripts/e2e/<name>.mjs` that exports `run()` and declares itself on a line of its own:
//
//   export const SCENARIO = { order: 120, builds: [["cargo", ["build", ...]]], deadlineFactor: 2 };
//
// - `order` (an integer, distinct): the place in a run of every scenario (`pnpm e2e`, CI);
// - `builds` (optional): the commands it needs beyond the shared builds, run before any scenario
//   when it is selected (a command two scenarios name runs once);
// - `deadlineFactor` (optional, default 1): its deadline in units of `E2E_DEADLINE_MS`.
// Helpers (`*-lib.mjs` and the rest) declare nothing and are never imported by the listing.
import { readFileSync, readdirSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

const DECLARES = /^export const SCENARIO = /m;

/** The make_fixture writer and the CPU reference renderer, which the drawing scenarios run. */
export const FIXTURE_BUILDS = [
  ["cargo", ["build", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture"]],
  ["cargo", ["build", "--release", "-p", "fin-workers", "--example", "reference_render"]],
];

/** The modules of `dir` that declare a scenario, as `{ name, file }`, by name. */
export function scenarioFiles(dir) {
  return readdirSync(dir)
    .filter((f) => f.endsWith(".mjs") && !f.endsWith(".test.mjs"))
    .sort()
    .map((f) => join(dir, f))
    .filter((file) => DECLARES.test(readFileSync(file, "utf8")))
    .map((file) => ({ name: basename(file, ".mjs"), file }));
}

/** Checks one module's declaration; returns the problems (empty when it is well formed). */
export function problems(name, mod) {
  const out = [];
  const s = mod.SCENARIO;
  if (typeof mod.run !== "function") out.push(`E2E_SCENARIO_FORM ${name}: no exported run()`);
  if (s === null || typeof s !== "object") return [...out, `E2E_SCENARIO_FORM ${name}: SCENARIO is not an object`];
  if (!Number.isInteger(s.order)) out.push(`E2E_SCENARIO_FORM ${name}: SCENARIO.order is not an integer`);
  const builds = s.builds ?? [];
  const isBuild = (b) => Array.isArray(b) && b.length === 2 && typeof b[0] === "string" && Array.isArray(b[1]) && b[1].every((a) => typeof a === "string");
  if (!Array.isArray(builds) || !builds.every(isBuild)) out.push(`E2E_SCENARIO_FORM ${name}: SCENARIO.builds is not a list of [command, [args]]`);
  const factor = s.deadlineFactor ?? 1;
  if (typeof factor !== "number" || !(factor > 0)) out.push(`E2E_SCENARIO_FORM ${name}: SCENARIO.deadlineFactor is not a positive number`);
  return out;
}

/**
 * Imports every scenario of `dir` and returns them in `order` as
 * `{ name, order, run, builds, deadlineFactor }`; throws on a malformed declaration or two
 * scenarios with one order.
 */
export async function loadScenarios(dir) {
  const found = [];
  const errors = [];
  for (const { name, file } of scenarioFiles(dir)) {
    const mod = await import(pathToFileURL(file).href);
    const bad = problems(name, mod);
    if (bad.length > 0) {
      errors.push(...bad);
      continue;
    }
    const { order, builds = [], deadlineFactor = 1 } = mod.SCENARIO;
    found.push({ name, order, run: mod.run, builds, deadlineFactor });
  }
  found.sort((a, b) => a.order - b.order);
  for (let i = 1; i < found.length; i++) {
    if (found[i].order === found[i - 1].order) errors.push(`E2E_SCENARIO_ORDER ${found[i - 1].name} ${found[i].name}: both have order ${found[i].order}`);
  }
  if (errors.length > 0) throw new Error(errors.join("; "));
  return found;
}

/** The builds the selected scenarios need, in scenario order, each once. */
export function scenarioBuilds(selected) {
  const seen = new Set();
  const out = [];
  for (const s of selected) {
    for (const b of s.builds) {
      const key = JSON.stringify(b);
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(b);
    }
  }
  return out;
}
