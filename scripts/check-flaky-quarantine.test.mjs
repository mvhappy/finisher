import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { getIssue } from "./gitea-issues.mjs";
import { check, formProblems, isDate, issueProblems } from "./check-flaky-quarantine.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const entry = (id, issue = 1, added = "2026-12-01") => ({ id, issue, added });
const open = (title = "Flaky: x") => ({ state: "open", title });

// A checkout holding the list; `issues` is the fixture the gate reads instead of the forge.
function gate(list, issues, env = {}) {
  const root = fixtureRoot({
    "scripts/flaky-quarantine.json": typeof list === "string" ? list : JSON.stringify(list),
    "issues.json": JSON.stringify(issues),
  });
  const base = { ...process.env, FIN_QUARANTINE_ISSUES: join(root, "issues.json"), ...env };
  return runGate("./check-flaky-quarantine.mjs", ["--root", root], { env: base });
}

test("a well-formed list of open Flaky: issues passes, and so does an empty one", () => {
  const g = gate([entry("a > t", 1), entry("b > t", 2), entry("c > t", 2)], { 1: open(), 2: open("Flaky: two") });
  assert.equal(g.code, 0, g.out);
  assert.equal(gate([], {}).code, 0);
});

test("malformed JSON, a non-array, a non-object entry and a missing field fail", () => {
  assert.match(gate("{ nope", {}).out, /flaky-quarantine\.json: not valid JSON/);
  assert.match(gate('{"id": "a"}', {}).out, /not a JSON array/);
  assert.match(gate(["a"], {}).out, /\[0\]: not an object/);
  const g = gate([{ id: "a > t", added: "2026-12-01" }, { issue: 3, added: "2026-12-01" }, { id: "b", issue: 3 }], {});
  assert.equal(g.code, 1);
  assert.match(g.out, /\[0\]: lacks "issue"/);
  assert.match(g.out, /\[1\]: lacks "id"/);
  assert.match(g.out, /\[2\]: lacks "added"/);
});

test("a repeated id, an unsorted list, a bad issue number and an unknown field fail", () => {
  const p = formProblems([entry("b"), entry("a"), entry("a"), { ...entry("c"), issue: "7" }, { ...entry("d"), why: "x" }, entry(" e")]);
  assert.ok(p.some((l) => /\[1\]: not sorted by id/.test(l)), p.join("\n"));
  assert.ok(p.some((l) => /\[2\]: id repeats: a/.test(l)), p.join("\n"));
  assert.ok(p.some((l) => /\[3\]: "issue" is not an issue number/.test(l)), p.join("\n"));
  assert.ok(p.some((l) => /\[4\]: unknown field "why"/.test(l)), p.join("\n"));
  assert.ok(p.some((l) => /\[5\]: "id" is not a trimmed/.test(l)), p.join("\n"));
});

test("`added` must be a real date", () => {
  assert.equal(isDate("2026-12-01"), true);
  for (const bad of ["2026-13-01", "2026-02-30", "2026-1-1", "01.12.2026", "", 20261201, null]) assert.equal(isDate(bad), false, String(bad));
  assert.match(formProblems([entry("a", 1, "tomorrow")]).join("\n"), /"added" is not a date YYYY-MM-DD: "tomorrow"/);
});

test("an issue that is missing or not titled Flaky: fails, naming the entry; a closed one only warns", () => {
  const g = gate([entry("a > t", 1), entry("b > t", 2), entry("c > t", 3), entry("d > t", 4)], {
    2: { state: "closed", title: "Flaky: b" },
    3: { state: "open", title: "Fix the flake" },
    4: open(),
  });
  assert.equal(g.code, 1);
  assert.match(g.out, /"a > t" \(#1\): issue #1 does not exist/);
  assert.match(g.out, /warning: .*"b > t" \(#2\): issue #2 is closed: remove it in your next change to scripts\/flaky-quarantine\.json/);
  assert.match(g.out, /"c > t" \(#3\): issue #3 is not titled "Flaky: …"/);
  assert.doesNotMatch(g.out, /"d > t"/);
  // Closed alone: a fix that landed elsewhere and closed its issue never turns a later check red.
  const c = gate([entry("b > t", 2), entry("d > t", 4)], { 2: { state: "closed", title: "Flaky: b" }, 4: open() });
  assert.equal(c.code, 0, c.out);
  assert.match(c.out, /warning: .*issue #2 is closed: remove it in your next change/);
});

test("an injected lookup stands in for the forge, one call per issue", async () => {
  const asked = [];
  const lookup = (n) => (asked.push(n), open());
  const r = await check(fixtureRoot({ "scripts/flaky-quarantine.json": JSON.stringify([entry("a", 5), entry("b", 5), entry("c", 6)]) }), lookup);
  assert.deepEqual(r, { violations: [], warnings: [] });
  assert.deepEqual(asked.sort(), [5, 6]);
});

test("offline: a warning, exit 0, and the form is still checked", () => {
  const down = { 1: { offline: "gt exited 4 for #1: no account" }, 2: { offline: "gt exited 4 for #2: no account" } };
  const g = gate([entry("a", 1), entry("b", 2)], down);
  assert.equal(g.code, 0, g.out);
  assert.match(g.out, /warning: could not read the issues, so they are not checked \(gt exited 4 for #1/);
  const bad = gate([entry("b", 1), entry("a", 2)], down);
  assert.equal(bad.code, 1, "an unsorted list fails with or without the forge");
  assert.match(bad.out, /not sorted by id/);
});

test("without `gt` at all (no PATH): a warning, exit 0", () => {
  const root = fixtureRoot({ "scripts/flaky-quarantine.json": JSON.stringify([entry("a", 1)]) });
  const env = { ...process.env, PATH: join(root, "nowhere") };
  delete env.FIN_QUARANTINE_ISSUES;
  const g = runGate("./check-flaky-quarantine.mjs", ["--root", root], { env });
  assert.equal(g.code, 0, g.out);
  assert.match(g.out, /warning: could not read the issues.*gt did not run/);
});

test("a missing list file fails; only the open state passes", async () => {
  const root = fixtureRoot({});
  assert.match((await check(root, () => open())).violations[0], /flaky-quarantine\.json: missing/);
  const { problems } = await issueProblems([entry("a", 1)], () => ({ state: "reopened", title: "Flaky: a" }));
  assert.match(problems[0], /is reopened/);
});

// The fake gt is a POSIX script found through a ':'-joined PATH: not on Windows (as land-check's own fixtures).
const SKIP_POSIX = process.platform === "win32" && "a POSIX fake gt";
test("through a fake `gt`: its answer, a 404 and an authentication failure map to open, missing and offline", { skip: SKIP_POSIX }, async () => {
  const bin = fixtureRoot({});
  const gt = join(bin, "gt");
  writeFileSync(gt, `#!/bin/sh
case "$*" in
  *issues/1\\ *) echo '{"state":"open","title":"Flaky: one"}' ;;
  *issues/2\\ *) echo "Error: not found (HTTP 404 GET /api/v1/repos/o/r/issues/2): issue does not exist" >&2; exit 1 ;;
  *) echo "Error: no account" >&2; exit 4 ;;
esac
`);
  chmodSync(gt, 0o755);
  const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
  assert.deepEqual(await getIssue(1, { env }), { state: "open", title: "Flaky: one" });
  assert.deepEqual(await getIssue(2, { env }), { missing: true });
  const off = (await getIssue(3, { env })).offline;
  assert.match(off, /gt exited 4 \(no account set up\) for #3/);
  assert.doesNotMatch(off, /Error: no account/, "gt's raw stderr stays out of the logs");
});
