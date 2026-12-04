// Helpers of the "deletion" e2e scenario (P0 Task 5; fc §2.4 gate 2): which rows of `plugin.list`
// the owner disables, how a native pack left out of a dev build is skipped, and the return leg
// every bundled plugin must have (P0 Decision 6: a new bundled pack fails the test until its leg
// is written).
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./lib.mjs";

/**
 * Where each bundled plugin's return is checked once the owner enables it again, with no restart
 * (fc §2.4 gate 2: "each feature returns"). `scenario` names the scenario holding the leg, and
 * `step` (optional) the step there: speech's return is the speech scenario's step 8, named in the
 * deletion log and not repeated.
 */
export const RETURN_LEGS = {
  "@finisher/agents": { scenario: "deletion", text: "agents enabled: `fin guide timeline-basics` serves @finisher/agents:timeline-basics and `agent.session.start` starts an editor session" },
  "@finisher/captions-basic": { scenario: "deletion", text: "captions-basic enabled: the same `fin style add --from` succeeds" },
  "@finisher/formats": { scenario: "deletion", text: "formats enabled: `fin render --check --template av1-web` resolves to @finisher/formats:av1-web, and with a GPU the clip renders through it" },
  "@finisher/speech": { scenario: "speech", step: 8, text: "speech enabled again: ANALYZER_NOT_FOUND gone, the transcript a cache hit" },
};

/** The rows of a `plugin.list` answer that are bundled plugins, in list order. */
export function bundledRows(list) {
  if (!Array.isArray(list?.plugins)) throw new Error(`plugin.list answered no plugins array: ${JSON.stringify(list)?.slice(0, 120)}`);
  return list.plugins.filter((r) => r.source === "bundled");
}

/** The plugin ids of the packs the tree ships, by the manifests under `dir`, sorted. */
export function shippedIds(dir) {
  return readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isDirectory() && existsSync(join(dir, e.name, "finisher-plugin.json")))
    .map((e) => JSON.parse(readFileSync(join(dir, e.name, "finisher-plugin.json"), "utf8")).id)
    .sort();
}

/**
 * What the owner does to the bundled plugins of `list`: `disable` (the ids that are on), `rows`
 * (every listed bundled row that takes part, to be checked disabled after the restart) and
 * `skipped` (`{id, reason, line}`: a shipped pack the list does not hold, or marks omitted — a
 * native pack with no executable for this platform in a dev build — which the server leaves out).
 * `shipped` is `shippedIds` of the tree the server read.
 */
export function planDisable(list, shipped) {
  const listed = bundledRows(list);
  const reasonOf = (id) => `omitted: this build holds no executable for this platform (the server leaves ${id} out)`;
  const skip = (id) => ({ id, reason: reasonOf(id), line: `SKIP ${id}: ${reasonOf(id)}; its return leg is not run here` });
  const rows = listed.filter((r) => r.omitted !== true);
  const skipped = [...listed.filter((r) => r.omitted === true).map((r) => skip(r.id)), ...shipped.filter((id) => !listed.some((r) => r.id === id)).map(skip)];
  return { disable: rows.filter((r) => r.enabled === true).map((r) => r.id), rows, skipped };
}

/** Throws unless every row has a return leg that names its scenario (Decision 6), naming the first that has none. */
export function assertReturnLegs(rows, legs) {
  for (const r of rows) {
    const leg = legs[r.id];
    if (leg === undefined) throw new Error(`${r.id} has no return leg: add it to RETURN_LEGS in scripts/e2e/deletion-lib.mjs and to the scenario that holds it (P0 Decision 6)`);
    if (typeof leg.scenario !== "string" || leg.scenario === "") throw new Error(`${r.id}'s return leg names no scenario`);
  }
}

/** Writes the 540p30 AV1 clip `look.mjs` uses (fin-codecs' `make_fixture`, built by the scenario's `builds`) to `path`. */
export function makeClip(path) {
  const r = spawnSync("cargo", ["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", path, "--size", "960x540", "--rate", "30", "--frames", "90", "--seed", "1"], { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  if (r.status !== 0) throw new Error(`make_fixture failed (exit ${r.status}): ${r.stderr}`);
}
