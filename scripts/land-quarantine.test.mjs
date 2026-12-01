import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { berlinDay, commentBody, MAX_LINES, quarantineReport, readList } from "./land-quarantine.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const ID = "apps/finisherd/test/x.test.ts > a suite a flaky test";
const OTHER = "fin-workers::media_proxy tier_sizes_and_no_upscale";
const entries = [{ id: ID, issue: 77, added: "2026-12-01" }, { id: "fin-a::t one", issue: 77, added: "2026-12-01" }, { id: OTHER, issue: 88, added: "2026-12-01" }];
const RUNNER = { LAND_ENTRIES: "e1", LAND_BASE: "aaa", LAND_HEAD: "bbb" };
const NOW = new Date("2026-12-01T10:00:00Z");

function recorder(answer = { ok: true }) {
  const calls = [];
  return { calls, comment: async (issue, body) => (calls.push({ issue, body }), answer) };
}

test("a listed id that passed on its rerun: its summary line, and one comment in the runner", async () => {
  const c = recorder();
  const r = await quarantineReport({ flaky: [ID, "unlisted > test"], entries, env: RUNNER, comment: c.comment, now: NOW });
  assert.deepEqual(r.lines, [
    `  quarantined flake: ${ID} (#77)`,
    "  flaky, not quarantined: unlisted > test: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
  ]);
  assert.equal(c.calls.length, 1, "the unlisted one gets no comment");
  assert.equal(c.calls[0].issue, 77);
  assert.match(c.calls[0].body, new RegExp(ID.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
  assert.match(c.calls[0].body, /range `aaa\.\.bbb`, 2026-12-01/);
  assert.deepEqual(r.commented, [77]);
});

test("two flakes of one issue: one comment naming both; two issues: one comment each", async () => {
  const c = recorder();
  const r = await quarantineReport({ flaky: [ID, "fin-a::t one", OTHER, ID], entries, env: RUNNER, comment: c.comment, now: NOW });
  assert.equal(r.lines.length, 3);
  assert.deepEqual(c.calls.map((x) => x.issue), [77, 88]);
  assert.match(c.calls[0].body, /`fin-a::t one`/);
  assert.match(c.calls[0].body, new RegExp("x\\.test\\.ts"));
});

test("the presubmit (LAND_PRESUBMIT_RESULT) and a check by hand (no LAND_ENTRIES) never comment, but still report", async () => {
  for (const env of [{ ...RUNNER, LAND_PRESUBMIT_RESULT: "/tmp/r" }, { LAND_BASE: "a", LAND_HEAD: "b" }]) {
    const c = recorder();
    const r = await quarantineReport({ flaky: [ID], entries, env, comment: c.comment, now: NOW });
    assert.equal(r.lines.length, 1);
    assert.equal(c.calls.length, 0, JSON.stringify(env));
  }
});

test("an unlisted id: a line asking for an issue, no comment", async () => {
  const c = recorder();
  const r = await quarantineReport({ flaky: ["fin-a::t other", "apps/x.test.ts"], entries, env: RUNNER, comment: c.comment, now: NOW });
  assert.deepEqual(r, {
    lines: [
      "  flaky, not quarantined: fin-a::t other: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
      "  flaky, not quarantined: apps/x.test.ts: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
    ],
    warnings: [],
    commented: [],
  });
  assert.equal(c.calls.length, 0);
});

test("listed and unlisted together: the listed first, each named once", async () => {
  const r = await quarantineReport({ flaky: ["new::t", ID, ID], entries, env: {}, now: NOW });
  assert.equal(r.lines.length, 2);
  assert.match(r.lines[0], /^  quarantined flake: /);
  assert.match(r.lines[1], /^  flaky, not quarantined: new::t: /);
});

test("a comment that fails or throws is a warning, never an error", async () => {
  for (const comment of [async () => ({ error: "gt exited 4" }), async () => { throw new Error("boom"); }]) {
    const r = await quarantineReport({ flaky: [ID, OTHER], entries, env: RUNNER, comment, now: NOW });
    assert.equal(r.lines.length, 2);
    assert.equal(r.warnings.length, 2);
    assert.match(r.warnings[0], /could not comment on #77/);
  }
});

test("past MAX_LINES the lines are cut, with a count", async () => {
  const many = Array.from({ length: MAX_LINES + 3 }, (_, i) => ({ id: `t${String(i).padStart(2, "0")}`, issue: 5, added: "2026-12-01" }));
  const r = await quarantineReport({ flaky: many.map((e) => e.id), entries: many, env: {}, now: NOW });
  assert.equal(r.lines.length, MAX_LINES + 1);
  assert.match(r.lines.at(-1), /and 3 more: see the FLAKY blocks/);
});

test("the date is Berlin's, the list reader names what is wrong, and the shipped list parses", () => {
  assert.equal(berlinDay(new Date("2026-12-01T23:30:00Z")), "2026-12-02");
  assert.match(commentBody(["a"], "x..y", "2026-12-01"), /^A known flake/);
  assert.match(readList(new URL("./nope.json", import.meta.url)).error, /^missing/);
  assert.ok(Array.isArray(readList().entries) && readList().entries.length > 0);
});

// ---- through land-check.sh: its summary, with a fake `gt` that records its calls ----
const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

/** A throwaway repository with land-check.sh, the quarantine and a list of one id; and a fake gt. */
function checkout(list) {
  const root = fixtureRoot({
    "scripts/land-check.sh": here("land-check.sh"),
    "scripts/land-target-root.sh": here("land-target-root.sh"),
    "scripts/land-quarantine.mjs": here("land-quarantine.mjs"),
    "scripts/gitea-issues.mjs": here("gitea-issues.mjs"),
    "scripts/flaky-quarantine.json": typeof list === "string" ? list : JSON.stringify(list),
  });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  const bin = fixtureRoot({});
  const log = join(bin, "gt.log");
  writeFileSync(join(bin, "gt"), `#!/bin/sh\necho "$*" >> ${log}\ncat >> ${log}\n`);
  chmodSync(join(bin, "gt"), 0o755);
  return { root, bin, log, target: fixtureRoot({}) };
}

/** Runs the check on one step that fails, and whose rerun passes the test `id` (a FLAKY line). */
function land(c, id, env = {}) {
  const steps = join(fixtureRoot({ "steps.tsv": `vitest\t-\tfalse\techo '${id}' >> "$LAND_FLAKY_FILE"\n` }), "steps.tsv");
  return spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: c.root, encoding: "utf8",
    env: { ...baseEnv, PATH: `${c.bin}:${process.env.PATH}`, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: steps, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: c.target, CARGO_TARGET_DIR: c.target, ...env },
  });
}
const LIST = [{ id: ID, issue: 77, added: "2026-12-01" }];

test("land-check: a quarantined flake is named beside the FLAKY lines, the check still passes, and the runner comments once", { skip: SKIP }, () => {
  const c = checkout(LIST);
  const r = land(c, ID, { LAND_ENTRIES: "e1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, new RegExp(`\\n  FLAKY: ${ID.replace(/[>]/g, "\\>")}\\n  quarantined flake: ${ID.replace(/[>]/g, "\\>")} \\(#77\\)\\n$`), r.stdout.slice(-400));
  const calls = readFileSync(c.log, "utf8");
  assert.equal(calls.match(/^issue comment 77 /gm).length, 1, calls);
  assert.match(calls, /range `HEAD\.\.HEAD`/);
});

test("land-check: the presubmit and a check by hand print the line and comment nowhere", { skip: SKIP }, () => {
  for (const env of [{ LAND_ENTRIES: "e1", LAND_PRESUBMIT_RESULT: join(fixtureRoot({}), "result") }, {}]) {
    const c = checkout(LIST);
    const r = land(c, ID, env);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /quarantined flake: .* \(#77\)/);
    assert.equal(existsSync(c.log), false, "gt was never run");
  }
});

test("land-check: an unlisted flake is named as not quarantined, with no comment; a failing comment changes nothing", { skip: SKIP }, () => {
  const c = checkout(LIST);
  const r = land(c, "apps/finisherd/test/y.test.ts > another flake", { LAND_ENTRIES: "e1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /FLAKY: apps\/finisherd\/test\/y\.test\.ts/);
  assert.doesNotMatch(r.stdout, /quarantined flake/);
  assert.match(r.stdout, /flaky, not quarantined: apps\/finisherd\/test\/y\.test\.ts > another flake: file a Flaky: issue/);
  assert.equal(existsSync(c.log), false);
  // gt failing: a warning on stderr, the same verdict.
  const d = checkout(LIST);
  writeFileSync(join(d.bin, "gt"), "#!/bin/sh\nexit 4\n");
  const s = land(d, ID, { LAND_ENTRIES: "e1" });
  assert.equal(s.status, 0, s.stdout + s.stderr);
  assert.match(s.stderr, /could not comment on #77/);
});

test("land-check: a broken list or a missing module is a warning, never a verdict", { skip: SKIP }, () => {
  const c = checkout("{ nope");
  const r = land(c, ID, { LAND_ENTRIES: "e1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stderr, /flaky-quarantine\.json is not valid JSON/);
});
