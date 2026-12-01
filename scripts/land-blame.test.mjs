import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot } from "./gate-helpers.mjs";
import { crateOf, failuresOf, suspects } from "./land-blame.mjs";

const EMPTY = { steps: [], rustCrates: [], vitestFiles: [], other: false };

const SCRIPT = fileURLToPath(new URL("./land-blame.mjs", import.meta.url));

/** A land-check results dir: [id, name, rc (null: never ended), failed lines]… */
function results(steps, files = {}) {
  const out = {};
  for (const [id, name, rc, failed] of steps) {
    out[`${id}.name`] = name;
    if (rc !== null) out[`${id}.rc`] = `${rc}\n`;
    if (failed) out[`${id}.failed`] = failed.map((l) => `${l}\n`).join("");
  }
  return fixtureRoot({ ...out, ...files });
}

test("crateOf reads the crate of a failed-test line of either Rust runner", () => {
  assert.equal(crateOf("fin-core crates/fin-core/tests/ops.rs"), "fin-core");
  assert.equal(crateOf("fin-core crates/fin-core/tests/ops.rs (exit 101)"), "fin-core");
  assert.equal(crateOf("fin-core::ops tests::blur_is_stable"), "fin-core");
  assert.equal(crateOf("fin-media::bin/probe probe::works"), "fin-media");
  assert.equal(crateOf("fin-node some::test"), "fin-node");
});

test("a passing check's summary is empty", () => {
  assert.deepEqual(failuresOf(results([["001", "gates", 0], ["002", "rust tests", 0, []]]), { rc: 0 }), EMPTY);
});

test("the summary keeps only what still failed after the rerun, by crate and by file", () => {
  const dir = results([
    ["001", "gates", 0],
    ["002", "rust tests", 1, ["fin-core::ops tests::a", "fin-core::ops tests::b", "fin-media crates/fin-media/tests/m.rs (exit 1)"]],
    ["003", "vitest", 1, ["apps/finisherd/test/a.test.ts > suite > one", "packages/preview/test/p.test.ts"]],
    // Failed beside the group, passed alone: its rc is 0 now, its lines are only the flaky ones.
    ["004", "rust fin-fetch", 0, ["ignored"]],
  ], { "vitest-report.json.log": " Test Files  2 failed\n" });
  assert.deepEqual(failuresOf(dir, { rc: 1, vitestReport: join(dir, "vitest-report.json") }), {
    steps: ["rust tests", "vitest"], rustCrates: ["fin-core", "fin-media"], vitestFiles: ["apps/finisherd/test/a.test.ts", "packages/preview/test/p.test.ts"], other: false,
  });
});

test("CI's separate crate lines count as that crate", () => {
  const f = failuresOf(results([["001", "rust fin-codecs", 1, []]]), { rc: 1 });
  assert.deepEqual(f, { steps: ["rust fin-codecs"], rustCrates: ["fin-codecs"], vitestFiles: [], other: false });
});

test("a non-test step, a test step that names no test, an unpinned vitest error, or a step that never ended is `other`", () => {
  for (const name of ["gates", "clippy", "rust build", "golden-schema", "tree clean", "doc tests", "fin-node build:test", "disk"]) {
    const f = failuresOf(results([["001", name, 1]]), { rc: 1 });
    assert.deepEqual(f, { steps: [name], rustCrates: [], vitestFiles: [], other: true }, name);
  }
  assert.equal(failuresOf(results([["001", "rust tests", 1, []]]), { rc: 1 }).other, true, "nextest exited 1 with no failed test (a build error)");
  assert.equal(failuresOf(results([["001", "vitest", 1, []]]), { rc: 1 }).other, true);
  const unpinned = results([["001", "vitest", 1, ["a/x.test.ts > t"]]], { "r.json.log": "⎯⎯⎯ Unhandled Errors ⎯⎯⎯\n" });
  const u = failuresOf(unpinned, { rc: 1, vitestReport: join(unpinned, "r.json") });
  assert.deepEqual([u.vitestFiles, u.other], [["a/x.test.ts"], true]);
  const rerunUnpinned = results([["001", "vitest", 1, ["a/x.test.ts > t"]]], { "r.json.log": "ok\n", "r.json.rerun.json.log": "Worker exited unexpectedly\n" });
  assert.equal(failuresOf(rerunUnpinned, { rc: 1, vitestReport: join(rerunUnpinned, "r.json") }).other, true);
  const killed = failuresOf(results([["001", "rust tests", null, ["fin-core x"]]]), { rc: 143 });
  assert.deepEqual(killed, { steps: ["rust tests"], rustCrates: ["fin-core"], vitestFiles: [], other: true });
  assert.equal(failuresOf(results([["001", "gates", 0]]), { rc: 2 }).other, true, "a failed check whose steps all passed");
});

const PLANS = {
  a: { crates: ["fin-core", "fin-media"], packages: ["@finisher/contracts"], packageDirs: ["packages/contracts"], vitestDirs: ["packages/contracts"] },
  b: { crates: [], packages: ["finisherd"], packageDirs: ["apps/finisherd"], vitestDirs: ["apps/finisherd"] },
  c: { crates: [], packages: [], packageDirs: [], vitestDirs: [] },
  all: { crates: ["fin-core"], packages: ["finisherd"], packageDirs: ["apps/finisherd"], vitestDirs: ["."] },
};
const fail = (x) => ({ ...EMPTY, steps: ["x"], ...x });

test("suspects: the entries whose own plan selects a failed crate or holds a failed test file", () => {
  assert.deepEqual(suspects(fail({ rustCrates: ["fin-media"] }), PLANS).suspects, ["a"]);
  assert.deepEqual(suspects(fail({ vitestFiles: ["apps/finisherd/test/x.test.ts"] }), PLANS).suspects, ["b", "all"], "in entry order; a whole-suite vitest holds every file");
  assert.deepEqual(suspects(fail({ vitestFiles: ["apps/finisherd-other/x.test.ts"] }), { b: PLANS.b, c: PLANS.c }).fallback, "apps/finisherd-other/x.test.ts is in no entry's plan", "a dir prefix is not a parent dir");
  const both = suspects(fail({ rustCrates: ["fin-core"], vitestFiles: ["apps/finisherd/test/x.test.ts"] }), { a: PLANS.a, b: PLANS.b, c: PLANS.c });
  assert.deepEqual(both.suspects, ["a", "b"]);
  assert.match(both.why.a, /fin-core/);
  assert.match(both.why.b, /apps\/finisherd\/test\/x\.test\.ts/);
  assert.equal(both.fallback, null);
});

test("suspects falls back (every entry) on `other`, an unmapped failure, or no failure at all", () => {
  const order = ["a", "b", "c"];
  const plans = { a: PLANS.a, b: PLANS.b, c: PLANS.c };
  for (const [f, re] of [
    [fail({ other: true, rustCrates: ["fin-core"] }), /a non-test step failed/],
    [fail({ rustCrates: ["fin-core", "fin-eval"] }), /fin-eval is in no entry's plan/],
    [fail({}), /names no failed crate or test file/],
  ]) {
    const s = suspects(f, plans);
    assert.deepEqual(s.suspects, order);
    assert.match(s.fallback, re);
  }
});

const cli = (args) => spawnSync(process.execPath, [SCRIPT, ...args], { encoding: "utf8" });

test("the CLI prints the suspects one per line, the reasons on stderr; exit 3 on a fallback", () => {
  const dir = fixtureRoot({ "f.json": JSON.stringify(fail({ rustCrates: ["fin-media"] })) });
  const planArgs = [];
  for (const e of ["a", "b"]) {
    writeFileSync(join(dir, `${e}.json`), JSON.stringify(PLANS[e]));
    planArgs.push("--plan", `${e}=${join(dir, `${e}.json`)}`);
  }
  const r = cli(["suspects", "--failures", join(dir, "f.json"), ...planArgs]);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, "a\n");
  assert.match(r.stderr, /a: its plan selects fin-media/);
  writeFileSync(join(dir, "o.json"), JSON.stringify(fail({ other: true })));
  const o = cli(["suspects", "--failures", join(dir, "o.json"), ...planArgs]);
  assert.equal(o.status, 3);
  assert.equal(o.stdout, "a\nb\n");
  assert.match(o.stderr, /fall back/);
  const bad = cli(["suspects", "--failures", join(dir, "missing.json"), ...planArgs]);
  assert.equal(bad.status, 2);
  assert.equal(bad.stdout, "");
});

test("the CLI's `failures` writes the summary JSON atomically", () => {
  const dir = results([["001", "rust tests", 1, ["fin-core x"]]]);
  const out = join(fixtureRoot({}), "f.json");
  const r = cli(["failures", dir, "--rc", "1", "--out", out]);
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(JSON.parse(readFileSync(out, "utf8")), { steps: ["rust tests"], rustCrates: ["fin-core"], vitestFiles: [], other: false });
});

test("the CLI's `failures` leaves no temporary file when the rename fails", () => {
  const dir = results([["001", "gates", 1]]);
  const out = join(fixtureRoot({}), "taken");
  mkdirSync(join(out, "x"), { recursive: true });
  const r = cli(["failures", dir, "--rc", "1", "--out", out]);
  assert.equal(r.status, 2);
  assert.equal(existsSync(`${out}.tmp`), false);
});
