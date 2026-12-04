import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { berlinDay, commentBody, MAX_LINES, normalId, postComments, readList, report, writeJobDir } from "./land-quarantine.mjs";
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

test("a listed id that passed on its rerun: its summary line; the runner has one comment to post", () => {
  const r = report({ flaky: [ID, "unlisted > test"], entries, env: RUNNER });
  assert.deepEqual(r.lines, [
    `  quarantined flake: ${ID} (#77)`,
    "  flaky, not quarantined: unlisted > test: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
  ]);
  assert.deepEqual(r.pending, [{ issue: 77, ids: [ID] }], "the unlisted one gets no comment");
});

test("posting: one comment per issue naming its tests, the range and the day", async () => {
  const c = recorder();
  const { pending } = report({ flaky: [ID, "fin-a::t one", OTHER, ID], entries, env: RUNNER });
  const r = await postComments({ pending, range: "aaa..bbb", day: berlinDay(NOW), comment: c.comment, lookup: async () => ({ state: "open" }) });
  assert.deepEqual(c.calls.map((x) => x.issue), [77, 88]);
  assert.match(c.calls[0].body, /`fin-a::t one`/);
  assert.match(c.calls[0].body, new RegExp("x\\.test\\.ts"));
  assert.match(c.calls[0].body, /range `aaa\.\.bbb`, 2026-12-01/);
  assert.deepEqual(r.commented, [77, 88]);
});

test("the presubmit (LAND_PRESUBMIT_RESULT) and a check by hand (no LAND_ENTRIES) post nothing, but still report", () => {
  for (const env of [{ ...RUNNER, LAND_PRESUBMIT_RESULT: "/tmp/r" }, { LAND_BASE: "a", LAND_HEAD: "b" }]) {
    const r = report({ flaky: [ID], entries, env });
    assert.equal(r.lines.length, 1);
    assert.deepEqual(r.pending, [], JSON.stringify(env));
  }
});

test("an unlisted id: a line asking for an issue, nothing to post", () => {
  const r = report({ flaky: ["fin-a::t other", "apps/x.test.ts"], entries, env: RUNNER });
  assert.deepEqual(r, {
    lines: [
      "  flaky, not quarantined: fin-a::t other: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
      "  flaky, not quarantined: apps/x.test.ts: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
    ],
    pending: [],
  });
});

test("listed and unlisted together: the listed first, each named once", () => {
  const r = report({ flaky: ["new::t", ID, ID], entries, env: {} });
  assert.equal(r.lines.length, 2);
  assert.match(r.lines[0], /^  quarantined flake: /);
  assert.match(r.lines[1], /^  flaky, not quarantined: new::t: /);
});

test("a Windows vitest id (backslashes in its file part) matches the listed one; its test name is left alone", () => {
  assert.equal(normalId("apps\\finisherd\\test\\x.test.ts > a suite a flaky test"), ID);
  assert.equal(normalId("a\\b.test.ts > name with \\ in it"), "a/b.test.ts > name with \\ in it");
  assert.equal(normalId("fin-a::t one"), "fin-a::t one");
  const r = report({ flaky: ["apps\\finisherd\\test\\x.test.ts > a suite a flaky test"], entries, env: RUNNER });
  assert.deepEqual(r.lines, [`  quarantined flake: ${ID} (#77)`]);
  assert.deepEqual(r.pending, [{ issue: 77, ids: [ID] }]);
});

test("a Rust binary reported whole (plain cargo) matches the listed tests of that binary, once per issue", () => {
  const r = report({ flaky: ["fin-workers::media_proxy", "fin-workers::other"], entries, env: RUNNER });
  assert.deepEqual(r.lines, [
    "  quarantined flake: fin-workers::media_proxy (#88, binary-level)",
    "  flaky, not quarantined: fin-workers::other: file a Flaky: issue and add it to scripts/flaky-quarantine.json",
  ]);
  assert.deepEqual(r.pending, [{ issue: 88, ids: ["fin-workers::media_proxy"] }]);
});

test("no comment on a closed issue (its fix landed); an unreadable state comments as before", async () => {
  const c = recorder();
  const { pending } = report({ flaky: [ID, OTHER], entries, env: RUNNER });
  const lookup = async (n) => (n === 77 ? { state: "closed", title: "Flaky: x" } : { offline: "no answer" });
  const r = await postComments({ pending, range: "a..b", day: "2026-12-01", comment: c.comment, lookup });
  assert.deepEqual(c.calls.map((x) => x.issue), [88]);
  assert.deepEqual(r.skipped, [77]);
  assert.deepEqual(r.commented, [88]);
});

test("a comment that fails or throws is a warning, never an error", async () => {
  const { pending } = report({ flaky: [ID, OTHER], entries, env: RUNNER });
  for (const comment of [async () => ({ error: "gt exited 4" }), async () => { throw new Error("boom"); }]) {
    const r = await postComments({ pending, range: "a..b", day: "2026-12-01", comment, lookup: async () => ({ state: "open" }) });
    assert.equal(r.warnings.length, 2);
    assert.match(r.warnings[0], /could not comment on #77/);
  }
});

test("past MAX_LINES the lines are cut, with a count", () => {
  const many = Array.from({ length: MAX_LINES + 3 }, (_, i) => ({ id: `t${String(i).padStart(2, "0")}`, issue: 5, added: "2026-12-01" }));
  const r = report({ flaky: many.map((e) => e.id), entries: many, env: {} });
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
  return { root, bin, log, target: fixtureRoot({}), qlog: join(bin, "quarantine.log") };
}

/** Runs the check on one step that fails, and whose rerun passes the test `id` (a FLAKY line). */
function land(c, id, env = {}) {
  const steps = join(fixtureRoot({ "steps.tsv": `vitest\t-\tfalse\techo '${id}' >> "$LAND_FLAKY_FILE"\n` }), "steps.tsv");
  return spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: c.root, encoding: "utf8",
    env: { ...baseEnv, PATH: `${c.bin}:${process.env.PATH}`, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: steps, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: c.target, CARGO_TARGET_DIR: c.target, LAND_QUARANTINE_LOG: c.qlog, ...env },
  });
}
const LIST = [{ id: ID, issue: 77, added: "2026-12-01" }];

test("land-check: a quarantined flake is named beside the FLAKY lines, the check still passes, and the runner comments once", { skip: SKIP }, () => {
  const c = checkout(LIST);
  const r = land(c, ID, { LAND_ENTRIES: "e1", LAND_QUARANTINE_SYNC: "1" });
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
  const s = land(d, ID, { LAND_ENTRIES: "e1", LAND_QUARANTINE_SYNC: "1" });
  assert.equal(s.status, 0, s.stdout + s.stderr);
  assert.match(s.stderr, /could not comment on #77: gt exited 4 \(no account set up\)/);
});

test("land-check: in the runner the comment is posted by a detached process the check never waits for", { skip: SKIP }, () => {
  const c = checkout(LIST);
  // A gt that answers only once the test lets it: if the check waited for it, spawnSync would never return.
  const latch = join(c.bin, "go");
  writeFileSync(join(c.bin, "gt"), `#!/bin/sh\necho started >> ${c.log}\nwhile [ ! -e ${latch} ]; do sleep 0.1; done\necho done >> ${c.log}\n`);
  const r = land(c, ID, { LAND_ENTRIES: "e1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /quarantined flake: .* \(#77\)/);
  assert.ok(!existsSync(c.log) || !readFileSync(c.log, "utf8").includes("done"), "the check returned before its comment was posted");
  writeFileSync(latch, ""); // lets the detached poster finish on its own
});

test("land-check: a broken list or a missing module is a warning, never a verdict", { skip: SKIP }, () => {
  const c = checkout("{ nope");
  const r = land(c, ID, { LAND_ENTRIES: "e1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stderr, /flaky-quarantine\.json is not valid JSON/);
});

test("detached job handoff writes into a private dir, never follows a planted symlink, and cleans up after --post", { skip: SKIP }, () => {
  const c = checkout(LIST);
  const dir = dirname(c.qlog);
  const target = join(dir, "sentinel.txt");
  writeFileSync(target, "untouched");
  const job = { pending: [{ issue: 77, ids: [ID] }], range: "aaa..bbb", day: "2026-12-03" };
  symlinkSync(target, join(dir, `land-quarantine-${process.pid}-${job.day}-${job.pending.length}.json`));

  const box = writeJobDir(job, dir);
  assert.equal(dirname(box), dir);
  assert.equal(statSync(box).mode & 0o777, 0o700);
  const jobFile = join(box, "job.json");
  assert.equal(statSync(jobFile).mode & 0o777, 0o600);
  assert.deepEqual(JSON.parse(readFileSync(jobFile, "utf8")), job);
  assert.equal(readFileSync(target, "utf8"), "untouched");

  const r = spawnSync(process.execPath, [join(c.root, "scripts/land-quarantine.mjs"), "--post", box], {
    cwd: c.root, encoding: "utf8", env: { ...baseEnv, PATH: `${c.bin}:${process.env.PATH}` },
  });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(existsSync(box), false, "the private job dir is removed after --post");
  assert.match(readFileSync(c.log, "utf8"), /^issue comment 77 /m);

  // Even a corrupt job file leaves its private directory cleaned up.
  const bad = mkdtempSync(join(dir, ".land-quarantine-"));
  writeFileSync(join(bad, "job.json"), "{ bad", { flag: "wx", mode: 0o600 });
  const s = spawnSync(process.execPath, [join(c.root, "scripts/land-quarantine.mjs"), "--post", bad], {
    cwd: c.root, encoding: "utf8", env: { ...baseEnv, PATH: `${c.bin}:${process.env.PATH}` },
  });
  assert.equal(s.status, 0, s.stdout + s.stderr);
  assert.equal(existsSync(bad), false, "a broken job dir is still removed");

  // A directory not matching `.land-quarantine-*` is refused and left untouched.
  const other = fixtureRoot({ "job.json": JSON.stringify(job), "keep.txt": "safe" });
  const refused = spawnSync(process.execPath, [join(c.root, "scripts/land-quarantine.mjs"), "--post", other], {
    cwd: c.root, encoding: "utf8", env: { ...baseEnv, PATH: `${c.bin}:${process.env.PATH}` },
  });
  assert.equal(refused.status, 0, refused.stdout + refused.stderr);
  assert.match(refused.stderr, /refusing --post outside a \.land-quarantine-\* directory/);
  assert.equal(existsSync(join(other, "job.json")), true, "job.json in a non-matching dir is kept");
  assert.equal(readFileSync(join(other, "keep.txt"), "utf8"), "safe");
});
