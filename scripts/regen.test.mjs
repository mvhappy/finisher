// Tests for scripts/regen.mjs (#230, XCUT-8 Task 1): fixture repositories in a temp dir, the
// generators replaced by one stub script (`gen.mjs <role>`) through `--generators <file>`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot, NO_LINKS } from "./gate-helpers.mjs";

const REGEN = fileURLToPath(new URL("./regen.mjs", import.meta.url));

// The stub generators. Every role appends its name to log.txt (git-ignored).
//   index:  gen/index.txt = the sorted names under src/features (a source index; reads file names only).
//   export: out/schema.json = the index as JSON. It "compiles" the index and the mirror first, so it
//           fails on a missing or conflicted one. STUB_READ_MIRROR=1 also copies the mirror into it.
//   mirror: gen/mirror.txt = one line per entry of out/schema.json (reads the exporter's JSON).
//   list-index, list-mirror: the emitters' declared outputs and empty forms, as JSON.
//   lock:   a stub resolver: keeps the lock it is given and adds `bar 2.0.0` (the other parent's
//           package); STUB_LOCK_ADD=1 also adds `evil 9.9.9`, a version neither parent has.
//   ledger: out/ledger.txt = its own lines plus every feature name, sorted (an append-only file that
//           is an input to its own write, like the class and name ledgers). Runs only with ledger.on.
// STUB_EXPORT_LOCK=1: the exporter also adds `evil 9.9.9` to Cargo.lock (cargo without --locked).
// STUB_BACKSLASH=1: list-mirror prints its path with a Windows separator.
// STUB_FAIL=<role> makes that role exit 3.
// STUB_LOCK_PIN="<name> <version>": the lock role also sets that package to that version (a resolver
// that moves a package back). STUB_SLEEP=<role>: that role writes its PID to sleep.pid and waits 60 s
// after logging (signal tests). STUB_IF_CHANGED=1: index and mirror skip a write that changes nothing
// (as `gen-registries.mjs --write` keeps `_gen.rs` untouched so cargo does not rebuild).
//   check-index, check-mirror: the emitters' check modes (no write): exit 1 when the file on disk
//           differs from what the role would write; STUB_CHECK_DRIFT=1 makes them always report drift.
// STUB_KILL_PARENT=<role>: that role sends SIGTERM to regen (its parent) on its second run.
const GEN = String.raw`
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
const role = process.argv[2];
appendFileSync("log.txt", role + "\n");
if (process.env.STUB_FAIL === role) { console.error("stub " + role + " broke"); process.exit(3); }
if (process.env.STUB_SLEEP === role) writeFileSync("sleep.pid", String(process.pid));
if (process.env.STUB_SLEEP === role) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 60000);
const compiled = (p) => {
  if (!existsSync(p)) { console.error("compile: " + p + " is missing"); process.exit(4); }
  const t = readFileSync(p, "utf8");
  if (/^<{7} /m.test(t)) { console.error("compile: " + p + " has conflict markers"); process.exit(4); }
  return t;
};
const skips = process.env.STUB_IF_CHANGED && (role === "index" || role === "mirror");
const put = (p, t) => { if (skips && existsSync(p) && readFileSync(p, "utf8") === t) return; mkdirSync(p.split("/").slice(0, -1).join("/"), { recursive: true }); writeFileSync(p, t); };
const pkg = (n, v) => "[[package]]\nname = \"" + n + "\"\nversion = \"" + v + "\"\nsource = \"registry+https://example.invalid/index\"\n";
const indexText = () => readdirSync("src/features").sort().map((f) => f + "\n").join("");
const mirrorText = () => {
  const doc = JSON.parse(readFileSync("out/schema.json", "utf8"));
  return doc.entries.map((e) => "m:" + e + "\n").join("") + (doc.mirror ? "seen " + doc.mirror.length + "\n" : "");
};
if (role === "check-index" || role === "check-mirror") {
  const [p, want] = role === "check-index" ? ["gen/index.txt", indexText()] : ["gen/mirror.txt", mirrorText()];
  if (process.env.STUB_CHECK_DRIFT || !existsSync(p) || readFileSync(p, "utf8") !== want) { console.error("drift: " + p); process.exit(1); }
}
if (process.env.STUB_KILL_PARENT === role && readFileSync("log.txt", "utf8").split("\n").filter((l) => l === role).length === 2) process.kill(process.ppid, "SIGTERM");
if (role === "index") put("gen/index.txt", indexText());
if (role === "export") {
  const index = compiled("gen/index.txt");
  const mirror = compiled("gen/mirror.txt");
  const doc = { entries: index.split("\n").filter(Boolean) };
  if (process.env.STUB_READ_MIRROR) doc.mirror = mirror;
  put("out/schema.json", JSON.stringify(doc, null, 2) + "\n");
  if (process.env.STUB_EXPORT_LOCK) writeFileSync("Cargo.lock", readFileSync("Cargo.lock", "utf8") + "\n" + pkg("evil", "9.9.9"));
}
if (role === "ledger") {
  const own = existsSync("out/ledger.txt") ? compiled("out/ledger.txt").split("\n").filter(Boolean) : [];
  put("out/ledger.txt", [...new Set([...own, ...readdirSync("src/features")])].sort().map((l) => l + "\n").join(""));
}
if (role === "mirror") put("gen/mirror.txt", mirrorText());
if (role === "list-index") console.log(JSON.stringify([{ path: "gen/index.txt", empty: "" }]));
if (role === "list-mirror") console.log(JSON.stringify([{ path: process.env.STUB_BACKSLASH ? "gen\\mirror.txt" : "gen/mirror.txt", empty: "" }]));
if (role === "lock") {
  let t = readFileSync("Cargo.lock", "utf8");
  if (!t.includes("name = \"bar\"")) t += "\n" + pkg("bar", "2.0.0");
  if (process.env.STUB_LOCK_ADD) t += "\n" + pkg("evil", "9.9.9");
  if (process.env.STUB_LOCK_PIN) {
    const [n, v] = process.env.STUB_LOCK_PIN.split(" ");
    t = t.replace(new RegExp("(name = \"" + n + "\"\\nversion = \")[^\"]*"), "$1" + v);
  }
  writeFileSync("Cargo.lock", t);
}
`;

const GENERATORS = `
export const rows = [
  { stage: 1, name: "index", input: "gen.mjs", run: ["node", "gen.mjs", "index"], list: ["node", "gen.mjs", "list-index"], check: ["node", "gen.mjs", "check-index"] },
  { stage: 2, name: "export", input: "gen.mjs", run: ["node", "gen.mjs", "export"], outputs: ["out/schema.json"] },
  { stage: 2, name: "ledger", input: "ledger.on", run: ["node", "gen.mjs", "ledger"], outputs: [{ path: "out/ledger.txt", ledger: true }] },
  { stage: 2, name: "not yet", input: "crates/not-yet/export.rs", run: ["node", "gen.mjs", "not-yet"], outputs: ["out/not-yet.json"] },
  { stage: 3, name: "mirror", input: "gen.mjs", run: ["node", "gen.mjs", "mirror"], list: ["node", "gen.mjs", "list-mirror"], check: ["node", "gen.mjs", "check-mirror"] },
];
export const lock = { input: "Cargo.lock", run: ["node", "gen.mjs", "lock"] };
`;

const cargoPkg = (n, v) => `[[package]]\nname = "${n}"\nversion = "${v}"\nsource = "registry+https://example.invalid/index"\n`;
const LOCK_BASE = `version = 4\n\n${cargoPkg("base", "1.0.0")}`;

const gitEnv = (root) => {
  const empty = join(root, ".git-empty-config");
  if (!existsSync(empty)) writeFileSync(empty, "");
  return {
    ...process.env,
    GIT_CONFIG_GLOBAL: empty,
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_AUTHOR_NAME: "t",
    GIT_AUTHOR_EMAIL: "t@example.invalid",
    GIT_COMMITTER_NAME: "t",
    GIT_COMMITTER_EMAIL: "t@example.invalid",
  };
};

function git(root, ...args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", env: gitEnv(root) });
  return { code: r.status, out: r.stdout + r.stderr, stdout: r.stdout };
}

function stub(root, role, env = {}) {
  const r = spawnSync(process.execPath, ["gen.mjs", role], { cwd: root, encoding: "utf8", env: { ...process.env, ...env } });
  assert.equal(r.status, 0, r.stderr);
}

/** Runs the stubs in order, as a correct regen would, to build committed fixture state. */
function generate(root) {
  stub(root, "index");
  if (!existsSync(join(root, "gen/mirror.txt"))) writeFileSync(join(root, "gen/mirror.txt"), "");
  stub(root, "export");
  stub(root, "mirror");
}

function regen(root, args = [], env = {}) {
  rmSync(join(root, "log.txt"), { force: true });
  const r = spawnSync(process.execPath, [REGEN, "--root", root, "--generators", join(root, "gens.mjs"), ...args], {
    cwd: root,
    encoding: "utf8",
    // The integration branch of the fixtures is `main` (the gates' FIN_GATE_BASE).
    env: { ...gitEnv(root), FIN_GATE_BASE: "main", FIN_GATE_HEAD: "", ...env },
  });
  const log = existsSync(join(root, "log.txt")) ? readFileSync(join(root, "log.txt"), "utf8").split("\n").filter(Boolean) : [];
  return { code: r.status, out: r.stdout + r.stderr, log };
}

const read = (root, p) => readFileSync(join(root, p), "utf8");

/** A repository with feature `a`, its generated files and a lock, committed on `main`. */
function repo({ generated = true } = {}) {
  const root = fixtureRoot({
    "gen.mjs": GEN,
    "gens.mjs": GENERATORS,
    ".gitignore": "log.txt\nsleep.pid\n.git-empty-config\ngens.mjs\n",
    "src/features/a.txt": "a\n",
    "notes.txt": "notes\n",
    "Cargo.lock": LOCK_BASE,
  });
  git(root, "init", "-q", "-b", "main");
  if (generated) generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "base");
  return root;
}

/** Two branches that each add a feature and regenerate; `feat` merged into `main` conflicts
 * in every generated file. `edit` adds more per-side changes (path -> [main text, feat text]). */
function conflictedMerge(edit = {}, { op = "merge", mainFeatures = ["c"] } = {}) {
  const root = repo();
  git(root, "switch", "-q", "-c", "feat");
  writeFileSync(join(root, "src/features/b.txt"), "b\n");
  for (const [p, [, theirs]] of Object.entries(edit)) writeFileSync(join(root, p), theirs);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "feat");
  git(root, "switch", "-q", "main");
  for (const f of mainFeatures) writeFileSync(join(root, `src/features/${f}.txt`), `${f}\n`);
  for (const [p, [ours]] of Object.entries(edit)) writeFileSync(join(root, p), ours);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "main");
  const m = op === "merge" ? git(root, "merge", "--no-edit", "feat") : op === "rebase" ? git(root, "rebase", "feat") : git(root, "cherry-pick", "feat");
  assert.notEqual(m.code, 0, `the fixture ${op} must conflict`);
  return root;
}

const unmerged = (root) => git(root, "diff", "--name-only", "--diff-filter=U").stdout.split("\n").filter(Boolean).sort();
const staged = (root) => git(root, "diff", "--cached", "--name-only").stdout.split("\n").filter(Boolean).sort();

test("runs_generators_in_order", () => {
  const root = repo();
  writeFileSync(join(root, "src/features/b.txt"), "b\n");
  const r = regen(root);
  assert.equal(r.code, 0, r.out);
  // Stages 1, 2, 3, then the fixpoint pass (1, 2, 3 again); no lock without --lock, list only for the inventory.
  assert.deepEqual(
    r.log.filter((l) => !l.startsWith("list-")),
    ["index", "export", "mirror", "index", "export", "mirror"],
  );
  assert.match(r.out, /skip not yet \(no crates\/not-yet\/export\.rs\)/);
});

test("a clean tree regenerates to itself", () => {
  const root = repo();
  const r = regen(root);
  assert.equal(r.code, 0, r.out);
  assert.equal(git(root, "status", "--porcelain").stdout, "");
});

test("clean_regen_with_missing_indexes", () => {
  // Nothing generated is committed: the mirror the exporter compiles starts from its empty form.
  const root = repo({ generated: false });
  const r = regen(root);
  assert.equal(r.code, 0, r.out);
  assert.equal(read(root, "gen/index.txt"), "a.txt\n");
  assert.equal(read(root, "gen/mirror.txt"), "m:a.txt\n");
});

test("changed_feature_list_reaches_the_mirror_in_one_run", () => {
  const root = repo();
  writeFileSync(join(root, "src/features/d.txt"), "d\n");
  rmSync(join(root, "src/features/a.txt"));
  const r = regen(root);
  assert.equal(r.code, 0, r.out);
  assert.equal(read(root, "gen/mirror.txt"), "m:d.txt\n");
});

test("exporter_reading_a_mirror_fails_the_fixpoint", () => {
  const root = repo();
  const r = regen(root, [], { STUB_READ_MIRROR: "1" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NOT_A_FIXPOINT out\/schema\.json/);
});

test("failing_generator_stops_and_reports", () => {
  const root = repo();
  const r = regen(root, [], { STUB_FAIL: "export" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_GENERATOR_FAILED export \(exit 3\)/);
  assert.match(r.out, /stub export broke/);
  assert.ok(!r.log.includes("mirror"), "no later stage runs");
});

test("an unknown flag is a usage error", () => {
  const root = repo();
  const r = regen(root, ["--bogus"]);
  assert.equal(r.code, 2);
  assert.match(r.out, /REGEN_USAGE/);
  assert.equal(regen(root, ["--lock"]).code, 2, "--lock needs --merge");
});

test("merge_refuses_with_unmerged_sources", () => {
  const root = conflictedMerge({ "src/features/a.txt": ["a main\n", "a feat\n"] });
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_SOURCES_UNMERGED/);
  assert.match(r.out, /src\/features\/a\.txt/);
  assert.doesNotMatch(r.out, /REGEN_SOURCES_UNMERGED[^\n]*\n[^\n]*gen\/index\.txt/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
});

test("merge_overwrites_and_stages_only_generated_files", () => {
  const root = conflictedMerge();
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 0, r.out);
  assert.deepEqual(unmerged(root), []);
  assert.equal(read(root, "gen/index.txt"), "a.txt\nb.txt\nc.txt\n");
  assert.equal(read(root, "gen/mirror.txt"), "m:a.txt\nm:b.txt\nm:c.txt\n");
  // Staged: the merge's source (b, from feat) and the generated files.
  assert.deepEqual(staged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json", "src/features/b.txt"]);
});

test("merge_with_conflicted_generated_dependencies_bootstraps_from_head", () => {
  // The exporter compiles the mirror and the index; both carry conflict markers after the merge.
  const root = conflictedMerge();
  assert.match(read(root, "gen/mirror.txt"), /^<{7} /m);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /bootstrap gen\/mirror\.txt from HEAD/);
  assert.deepEqual(JSON.parse(read(root, "out/schema.json")).entries, ["a.txt", "b.txt", "c.txt"]);
});

test("merge_refuses_an_unmerged_lock_without_lock", () => {
  const root = conflictedMerge({ "Cargo.lock": [`${LOCK_BASE}\n${cargoPkg("foo", "1.0.0")}`, `${LOCK_BASE}\n${cargoPkg("bar", "2.0.0")}`] });
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_SOURCES_UNMERGED[\s\S]*Cargo\.lock/);
});

test("merge_lock_reresolves_and_stages_the_lock", () => {
  const root = conflictedMerge({ "Cargo.lock": [`${LOCK_BASE}\n${cargoPkg("foo", "1.0.0")}`, `${LOCK_BASE}\n${cargoPkg("bar", "2.0.0")}`] });
  const r = regen(root, ["--merge", "--lock"]);
  assert.equal(r.code, 0, r.out);
  assert.equal(r.log.filter((l) => !l.startsWith("list-"))[0], "lock", "the lock is stage 0, before any Cargo consumer");
  const lock = read(root, "Cargo.lock");
  assert.match(lock, /name = "foo"/);
  assert.match(lock, /name = "bar"/);
  assert.deepEqual(unmerged(root), []);
  assert.ok(staged(root).includes("Cargo.lock"));
});

test("lock_adds_no_version", () => {
  const root = conflictedMerge({ "Cargo.lock": [`${LOCK_BASE}\n${cargoPkg("foo", "1.0.0")}`, `${LOCK_BASE}\n${cargoPkg("bar", "2.0.0")}`] });
  const conflicted = read(root, "Cargo.lock");
  const r = regen(root, ["--merge", "--lock"], { STUB_LOCK_ADD: "1" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LOCK_NEW_VERSION evil 9\.9\.9/);
  assert.doesNotMatch(r.out, /REGEN_LOCK_NEW_VERSION (foo|bar|base)/);
  assert.equal(read(root, "Cargo.lock"), conflicted, "the conflicted lock is restored for hand resolution");
  assert.ok(unmerged(root).includes("Cargo.lock"));
  assert.ok(!r.log.includes("export"), "no Cargo consumer runs");
});

test("the default rows: stage order, the exporters, gen-registries per stage", async () => {
  const { ROWS, LOCK } = await import("./regen.mjs");
  const stages = ROWS.map((r) => r.stage);
  assert.deepEqual(stages, [...stages].sort((a, b) => a - b));
  assert.deepEqual(
    ROWS.filter((r) => r.stage === 2).map((r) => r.run.slice(0, 2).join(" ")),
    [
      "node packages/core-types/scripts/generate.mjs",
      "node packages/eval/scripts/generate.mjs",
      "node packages/core-types/scripts/generate-errors.mjs",
      "cargo run",
      "cargo run",
      "node scripts/check-registry.mjs",
      "node packages/i18n/scripts/generate.mjs",
    ],
  );
  assert.deepEqual(ROWS.find((r) => r.name === "plugin handbook").outputs, ["docs/plugins/host-features.md"]);
  assert.deepEqual(ROWS.find((r) => r.stage === 1).run, ["node", "scripts/gen-registries.mjs", "--stage", "index", "--write"]);
  assert.deepEqual(ROWS.find((r) => r.stage === 3).run, ["node", "scripts/gen-registries.mjs", "--stage", "mirror", "--write"]);
  assert.ok(ROWS.find((r) => r.name === "command registry").outputs.includes("packages/contracts/registry.json"));
  assert.deepEqual(LOCK.run, ["cargo", "update", "--workspace", "--offline"]);
});

// Review fixes (Codex, 2026-11-23).

test("merge_refuses_a_conflicted_output_of_a_skipped_row", () => {
  // `not yet` is skipped (no input): nothing would regenerate out/not-yet.json, so HEAD's copy
  // must not be staged as the resolution.
  const root = conflictedMerge({ "out/not-yet.json": ["main\n", "feat\n"] });
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_SOURCES_UNMERGED[\s\S]*out\/not-yet\.json/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
  assert.ok(unmerged(root).includes("out/not-yet.json"));
  assert.match(read(root, "out/not-yet.json"), /^<{7} /m);
});

const LOCK_EDIT = { "Cargo.lock": [`${LOCK_BASE}\n${cargoPkg("foo", "1.0.0")}`, `${LOCK_BASE}\n${cargoPkg("bar", "2.0.0")}`] };

test("lock_rechecked_after_exporters", () => {
  const root = conflictedMerge(LOCK_EDIT);
  const conflicted = read(root, "Cargo.lock");
  const r = regen(root, ["--merge", "--lock"], { STUB_EXPORT_LOCK: "1" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LOCK_NEW_VERSION evil 9\.9\.9/);
  assert.equal(read(root, "Cargo.lock"), conflicted, "the conflicted lock is restored");
  assert.ok(unmerged(root).includes("Cargo.lock"), "still unmerged: not staged");
});

test("lock_restored_when_an_exporter_fails_after_the_seed", () => {
  const root = conflictedMerge(LOCK_EDIT);
  const conflicted = read(root, "Cargo.lock");
  const r = regen(root, ["--merge", "--lock"], { STUB_FAIL: "export" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_GENERATOR_FAILED export/);
  assert.equal(read(root, "Cargo.lock"), conflicted);
  assert.ok(unmerged(root).includes("Cargo.lock"));
});

test("an exporter changing the lock without --lock fails and is undone", () => {
  for (const args of [[], ["--merge"]]) {
    const root = args.length ? conflictedMerge() : repo();
    const r = regen(root, args, { STUB_EXPORT_LOCK: "1" });
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /REGEN_LOCK_CHANGED/);
    assert.equal(read(root, "Cargo.lock"), LOCK_BASE);
    assert.ok(!staged(root).includes("Cargo.lock"));
  }
});

test("symlinked_generated_path_is_refused", { skip: NO_LINKS }, () => {
  // out/schema.json points at a tracked source: writing it would overwrite notes.txt.
  const root = repo();
  rmSync(join(root, "out/schema.json"));
  symlinkSync("../notes.txt", join(root, "out/schema.json"));
  const r = regen(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_SYMLINK out\/schema\.json/);
  assert.equal(read(root, "notes.txt"), "notes\n");
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "no writer runs");
  // A symlinked parent directory: gen -> src/features.
  const root2 = repo();
  rmSync(join(root2, "gen"), { recursive: true });
  symlinkSync("src/features", join(root2, "gen"));
  const r2 = regen(root2);
  assert.equal(r2.code, 1, r2.out);
  assert.match(r2.out, /REGEN_SYMLINK gen\/index\.txt/);
  assert.ok(!existsSync(join(root2, "src/features/index.txt")));
});

/** A merge of `feat` into `main` with the ledger on: `feat` added and retired feature x (its ledger
 * keeps the line), `main` did not touch the ledger unless `bothLedger`. The index files conflict. */
function ledgerMerge({ bothLedger = false } = {}) {
  const root = repo();
  writeFileSync(join(root, "ledger.on"), "");
  stub(root, "ledger");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "ledger");
  git(root, "switch", "-q", "-c", "feat");
  writeFileSync(join(root, "src/features/x.txt"), "x\n");
  stub(root, "ledger");
  rmSync(join(root, "src/features/x.txt"));
  writeFileSync(join(root, "src/features/b.txt"), "b\n");
  generate(root);
  stub(root, "ledger");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "feat");
  git(root, "switch", "-q", "main");
  writeFileSync(join(root, "src/features/c.txt"), "c\n");
  generate(root);
  if (bothLedger) stub(root, "ledger");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "main");
  assert.notEqual(git(root, "merge", "--no-edit", "feat").code, 0, "the fixture merge must conflict");
  return root;
}

test("a cleanly merged generated file is restored from the index, not HEAD", () => {
  const root = ledgerMerge();
  assert.ok(!unmerged(root).includes("out/ledger.txt"));
  rmSync(join(root, "out/ledger.txt"));
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /bootstrap out\/ledger\.txt from the index/);
  assert.equal(read(root, "out/ledger.txt"), "a.txt\nb.txt\nc.txt\nx.txt\n", "feat's retired x survives");
});

test("a conflicted ledger is refused, never bootstrapped from one side", () => {
  const root = ledgerMerge({ bothLedger: true });
  assert.ok(unmerged(root).includes("out/ledger.txt"));
  const before = read(root, "out/ledger.txt");
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LEDGER_CONFLICT out\/ledger\.txt/);
  assert.equal(read(root, "out/ledger.txt"), before);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
});

test("emitter paths with a Windows separator are normalized", () => {
  const root = conflictedMerge();
  const r = regen(root, ["--merge"], { STUB_BACKSLASH: "1" });
  assert.equal(r.code, 0, r.out);
  assert.deepEqual(unmerged(root), []);
  assert.equal(read(root, "gen/mirror.txt"), "m:a.txt\nm:b.txt\nm:c.txt\n");
});

test("runs as main through a symlinked path", { skip: NO_LINKS }, () => {
  const dir = fixtureRoot({});
  symlinkSync(REGEN, join(dir, "regen-link.mjs"));
  const r = spawnSync(process.execPath, [join(dir, "regen-link.mjs"), "--bogus"], { encoding: "utf8" });
  assert.equal(r.status, 2, r.stdout + r.stderr);
  assert.match(r.stdout, /REGEN_USAGE/);
});

test("the default rows mark the two ledgers", async () => {
  const { ROWS } = await import("./regen.mjs");
  const ledgers = ROWS.flatMap((r) => r.outputs ?? []).filter((o) => typeof o === "object" && o.ledger).map((o) => o.path).sort();
  assert.deepEqual(ledgers, ["crates/fin-errors/tests/data/classes.txt", "packages/contracts/registry-ledger.txt"]);
});

test("the error catalogue rows declare what the landed exporter and ledger writer write", async () => {
  const { ROWS } = await import("./regen.mjs");
  const catalogue = ROWS.find((r) => r.name === "error catalogue");
  assert.deepEqual(catalogue.outputs, ["packages/contracts/errors.json", "packages/contracts/src/generated/errors.ts", "packages/contracts/src/generated/error-class.ts", "packages/preview/src/generated/error-class.ts"]);
  const ledger = ROWS.find((r) => r.name === "error class ledger");
  assert.equal(ledger.stage, 2);
  assert.ok(ROWS.indexOf(ledger) === ROWS.indexOf(catalogue) + 1);
  assert.deepEqual(ledger.run, ["cargo", "run", "--locked", "-q", "-p", "fin-errors", "--example", "export_catalogue", "--", "--ledger"]);
  assert.deepEqual(ledger.outputs, [{ path: "crates/fin-errors/tests/data/classes.txt", ledger: true }]);
});

// Second review fixes (2026-11-23).

/** Rewrites the (git-ignored) generator table: `edit` maps the default rows to new ones. */
function setRows(root, edit) {
  const mod = GENERATORS.replace(/export const rows = (\[[\s\S]*?\n\]);/, (_, rows) => `export const rows = (${edit})(${rows});`);
  writeFileSync(join(root, "gens.mjs"), mod);
}

/** Integration (`main`) bumps foo 1.0.0 -> `mainFoo` in Cargo.lock, the feature branch adds bar
 * (and moves foo to `featFoo` when given); `into` is the branch checked out for the merge. The
 * lock is `-merge` in the fixture so the two edits conflict; the feature lists conflict too. */
function lockMerge({ into, mainFoo = "1.0.1", featFoo = null, mainExtra = "", baseExtra = "", featExtra = "" }) {
  const root = repo();
  const extra = (e) => (e ? `\n${e}` : "");
  writeFileSync(join(root, ".gitattributes"), "Cargo.lock -merge\n");
  writeFileSync(join(root, "Cargo.lock"), `${LOCK_BASE}\n${cargoPkg("foo", "1.0.0")}${extra(baseExtra)}`);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "foo");
  git(root, "switch", "-q", "-c", "feat");
  writeFileSync(join(root, "src/features/b.txt"), "b\n");
  writeFileSync(join(root, "Cargo.lock"), `${LOCK_BASE}\n${cargoPkg("foo", featFoo ?? "1.0.0")}${extra(featExtra)}\n${cargoPkg("bar", "2.0.0")}`);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "feat");
  git(root, "switch", "-q", "main");
  writeFileSync(join(root, "src/features/c.txt"), "c\n");
  writeFileSync(join(root, "Cargo.lock"), `${LOCK_BASE}\n${cargoPkg("foo", mainFoo)}${extra(mainExtra)}`);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "main");
  if (into === "feat") git(root, "switch", "-q", "feat");
  assert.notEqual(git(root, "merge", "--no-edit", into === "feat" ? "main" : "feat").code, 0, "the fixture merge must conflict");
  assert.ok(unmerged(root).includes("Cargo.lock"));
  return root;
}

const fooVersion = (root) => read(root, "Cargo.lock").match(/name = "foo"\nversion = "([^"]*)"/)?.[1];

for (const into of ["feat", "main"]) {
  test(`lock_keeps_integration_upgrades (merging ${into === "feat" ? "integration into a feature" : "a feature into integration"})`, () => {
    const root = lockMerge({ into });
    const r = regen(root, ["--merge", "--lock"]);
    assert.equal(r.code, 0, r.out);
    assert.equal(fooVersion(root), "1.0.1", "integration's foo 1.0.1 is kept, not reverted to 1.0.0");
    assert.match(read(root, "Cargo.lock"), /name = "bar"/);
    assert.deepEqual(unmerged(root), []);
    assert.ok(staged(root).includes("Cargo.lock"));
  });
}

test("lock_refuses_a_resolver_that_moves_a_package_back", () => {
  // foo 1.0.0 is in a parent (the union check passes), but integration moved it to 1.0.1.
  const root = lockMerge({ into: "main" });
  const conflicted = read(root, "Cargo.lock");
  const r = regen(root, ["--merge", "--lock"], { STUB_LOCK_PIN: "foo 1.0.0" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LOCK_DOWNGRADE foo 1\.0\.0/);
  assert.equal(read(root, "Cargo.lock"), conflicted);
  assert.ok(unmerged(root).includes("Cargo.lock"));
});

test("lock_both_parents_moved_a_package: the higher version is required", () => {
  // main 1.0.1, feat 1.0.2: the stub keeps main's seed (1.0.1), lower than feat's.
  const root = lockMerge({ into: "main", featFoo: "1.0.2" });
  const r = regen(root, ["--merge", "--lock"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LOCK_DOWNGRADE foo 1\.0\.1/);
  assert.equal(regen(root, ["--merge", "--lock"], { STUB_LOCK_PIN: "foo 1.0.2" }).code, 0);
  assert.equal(fooVersion(root), "1.0.2");
});

test("lock_refuses_without_an_integration_parent", () => {
  const none = lockMerge({ into: "main" });
  const r = regen(none, ["--merge", "--lock"], { FIN_GATE_BASE: "" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_LOCK_NO_INTEGRATION/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
  // A base neither parent contains.
  const root = lockMerge({ into: "main" });
  const head = git(root, "rev-parse", "HEAD").stdout.trim();
  git(root, "merge", "--abort");
  git(root, "switch", "-q", "-c", "elsewhere", "HEAD~1");
  git(root, "commit", "-q", "--allow-empty", "-m", "elsewhere");
  git(root, "switch", "-q", "main");
  assert.equal(git(root, "rev-parse", "HEAD").stdout.trim(), head);
  git(root, "merge", "--no-edit", "feat");
  const r2 = regen(root, ["--merge", "--lock"], { FIN_GATE_BASE: "elsewhere" });
  assert.equal(r2.code, 1, r2.out);
  assert.match(r2.out, /REGEN_LOCK_NO_INTEGRATION/);
  assert.ok(unmerged(root).includes("Cargo.lock"));
});

test("not_regenerated_declared_output_is_refused", () => {
  // The export row declares out/extra.json but never writes it: HEAD's side must not be staged.
  const root = conflictedMerge({ "out/extra.json": ["main\n", "feat\n"] });
  setRows(root, `(rows) => rows.map((r) => (r.name === "export" ? { ...r, outputs: [...r.outputs, "out/extra.json"] } : r))`);
  const before = read(root, "out/extra.json");
  const stagedBefore = staged(root);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NOT_REGENERATED out\/extra\.json/);
  assert.equal(read(root, "out/extra.json"), before, "the conflict is left as it was");
  assert.ok(unmerged(root).includes("out/extra.json"));
  assert.deepEqual(staged(root), stagedBefore, "nothing staged");
});

test("a stray file at a declared output no row writes is refused, never staged", () => {
  // The export row declares out/flags.json but never writes it; a stray copy on disk must not
  // reach the merge commit as if it were generated (review 4).
  const root = conflictedMerge();
  setRows(root, `(rows) => rows.map((r) => (r.name === "export" ? { ...r, outputs: [...r.outputs, "out/flags.json"] } : r))`);
  writeFileSync(join(root, "out/flags.json"), "stray scratch\n");
  const stagedBefore = staged(root);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NOT_REGENERATED out\/flags\.json/);
  assert.equal(read(root, "out/flags.json"), "stray scratch\n", "left as found");
  assert.deepEqual(staged(root), stagedBefore, "nothing staged");
});

test("plain_regen_in_a_conflicted_merge_refuses", () => {
  const root = conflictedMerge();
  const before = read(root, "gen/mirror.txt");
  const r = regen(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_USE_MERGE/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
  assert.equal(read(root, "gen/mirror.txt"), before);
});

test("lock_checked_after_each_row", () => {
  // The exporter changes the lock: the mirror (a later row) never runs.
  const plain = regen(repo(), [], { STUB_EXPORT_LOCK: "1" });
  assert.match(plain.out, /REGEN_LOCK_CHANGED/);
  assert.ok(!plain.log.includes("mirror"), plain.log.join(","));
  const root = conflictedMerge(LOCK_EDIT);
  const r = regen(root, ["--merge", "--lock"], { STUB_EXPORT_LOCK: "1" });
  assert.match(r.out, /REGEN_LOCK_NEW_VERSION evil 9\.9\.9/);
  assert.ok(!r.log.includes("mirror"), r.log.join(","));
});

/** The generated files' bytes (null when missing). */
const generatedFiles = (root) => Object.fromEntries(["gen/index.txt", "gen/mirror.txt", "out/schema.json"].map((p) => [p, existsSync(join(root, p)) ? read(root, p) : null]));

test("fixpoint_failure_restores_the_generated_files", () => {
  const root = conflictedMerge();
  const before = generatedFiles(root);
  const stagedBefore = staged(root);
  const r = regen(root, ["--merge"], { STUB_READ_MIRROR: "1" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NOT_A_FIXPOINT/);
  assert.deepEqual(generatedFiles(root), before, "conflict markers are back");
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
  assert.deepEqual(staged(root), stagedBefore);
  // A failing generator in --merge restores them too.
  const r2 = regen(root, ["--merge"], { STUB_FAIL: "mirror" });
  assert.equal(r2.code, 1, r2.out);
  assert.deepEqual(generatedFiles(root), before);
  // Plain mode: a fixpoint failure puts back the files it started with.
  const clean = repo();
  writeFileSync(join(clean, "src/features/b.txt"), "b\n");
  const cleanBefore = generatedFiles(clean);
  assert.equal(regen(clean, [], { STUB_READ_MIRROR: "1" }).code, 1);
  assert.deepEqual(generatedFiles(clean), cleanBefore);
});

test("rows_run_in_stage_order_whatever_their_array_order", () => {
  const root = repo();
  setRows(root, "(rows) => [...rows].reverse()");
  const r = regen(root);
  assert.equal(r.code, 0, r.out);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), ["index", "export", "mirror", "index", "export", "mirror"]);
});

test("markers_in_the_index_are_refused", () => {
  const root = repo();
  writeFileSync(join(root, "gen/mirror.txt"), "<<<<<<< ours\nm:a.txt\n=======\nm:b.txt\n>>>>>>> theirs\n");
  git(root, "add", "gen/mirror.txt");
  const r = regen(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_MARKERS_STAGED gen\/mirror\.txt/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
});

for (const signal of ["SIGTERM", "SIGHUP"]) {
  // Windows: child.kill() terminates without running the handlers.
  test(`a signal restores the lock and the generated files (${signal})`, { skip: process.platform === "win32" }, async () => {
    const root = conflictedMerge(LOCK_EDIT);
    const conflicted = read(root, "Cargo.lock");
    const before = generatedFiles(root);
    rmSync(join(root, "log.txt"), { force: true });
    const child = spawn(process.execPath, [REGEN, "--root", root, "--generators", join(root, "gens.mjs"), "--merge", "--lock"], {
      cwd: root,
      env: { ...gitEnv(root), FIN_GATE_BASE: "main", FIN_GATE_HEAD: "", STUB_SLEEP: "export" },
      stdio: ["ignore", "pipe", "pipe"],
    });
    // `exit`, not `close`: a stub regen failed to stop would hold the pipes open for 60 s.
    const exited = new Promise((r) => child.on("exit", (c, s) => r(c ?? s)));
    const closed = new Promise((r) => child.on("close", r));
    try {
      let out = "";
      child.stdout.on("data", (d) => (out += d));
      child.stderr.on("data", (d) => (out += d));
      const sleeping = () => existsSync(join(root, "sleep.pid"));
      for (let i = 0; i < 200 && !sleeping(); i++) await new Promise((r) => setTimeout(r, 50));
      assert.ok(sleeping(), "the exporter started");
      child.kill(signal);
      const code = await exited;
      await Promise.race([closed, new Promise((r) => setTimeout(r, 5000))]); // regen's own output
      assert.notEqual(code, 0, out);
      assert.match(out, new RegExp(`REGEN_INTERRUPTED ${signal}`));
      assert.equal(read(root, "Cargo.lock"), conflicted);
      assert.deepEqual(generatedFiles(root), before);
      assert.ok(unmerged(root).includes("Cargo.lock"));
    } finally {
      // Our own processes, by PID: regen, and the stub it started (in case regen did not stop it).
      if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
      const pid = existsSync(join(root, "sleep.pid")) ? Number(read(root, "sleep.pid")) : 0;
      if (pid) {
        try {
          process.kill(pid, "SIGKILL");
        } catch {
          // already gone
        }
      }
      await closed;
    }
  });
}

// Third review fixes (2026-11-24).

for (const into of ["feat", "main"]) {
  test(`lock_refuses_a_lost_upgrade_beside_a_second_version (merging ${into === "feat" ? "integration into a feature" : "a feature into integration"})`, () => {
    // base foo 1.0.0; feat moves it to 1.0.1 and adds bar; main keeps 1.0.0 and adds a user of foo 2.0.0.
    // The stub keeps the seed: foo 1.0.0 and 2.0.0, and 1.0.0 is a version feat moved away from.
    const root = lockMerge({ into, mainFoo: "1.0.0", mainExtra: cargoPkg("foo", "2.0.0"), featFoo: "1.0.1" });
    const conflicted = read(root, "Cargo.lock");
    const r = regen(root, ["--merge", "--lock"]);
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /REGEN_LOCK_DOWNGRADE foo 1\.0\.0/);
    assert.equal(read(root, "Cargo.lock"), conflicted);
    assert.ok(unmerged(root).includes("Cargo.lock"));
  });
}

test("downgrades: a version one parent moved away from may not stay because the other holds it", async () => {
  const { downgrades, lockPackages } = await import("./regen/lock.mjs");
  const lock = (...vs) => lockPackages(vs.map((v) => cargoPkg("windows-sys", v)).join("\n"));
  const parents = { base: lock("0.52.0", "0.59.0"), ours: lock("0.52.0", "0.59.0", "0.60.0"), theirs: lock("0.52.0", "0.59.1") };
  assert.deepEqual(downgrades(lock("0.52.0", "0.59.0", "0.60.0"), parents).map((l) => l.split(" (")[0]), ["REGEN_LOCK_DOWNGRADE windows-sys 0.59.0"]);
  assert.deepEqual(downgrades(lock("0.52.0", "0.59.1", "0.60.0"), parents), []);
  // Swapped parents: the same verdict.
  const swapped = { ...parents, ours: parents.theirs, theirs: parents.ours };
  assert.equal(downgrades(lock("0.52.0", "0.59.0", "0.60.0"), swapped).length, 1);
});

test("merge_refuses_a_dirty_tree", () => {
  // An untracked source would reach the staged index without being in the merge commit.
  const root = conflictedMerge();
  writeFileSync(join(root, "src/features/z.txt"), "z\n");
  const before = generatedFiles(root);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_TREE_DIRTY[\s\S]*src\/features\/z\.txt/);
  assert.deepEqual(r.log.filter((l) => !l.startsWith("list-")), [], "nothing runs");
  assert.deepEqual(generatedFiles(root), before);
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"], "nothing staged");
  // An unstaged edit of a tracked file, too; staged it is part of the merge.
  rmSync(join(root, "src/features/z.txt"));
  writeFileSync(join(root, "notes.txt"), "edited\n");
  const r2 = regen(root, ["--merge"]);
  assert.equal(r2.code, 1, r2.out);
  assert.match(r2.out, /REGEN_TREE_DIRTY[\s\S]*notes\.txt/);
  git(root, "add", "notes.txt");
  const r3 = regen(root, ["--merge"]);
  assert.equal(r3.code, 0, r3.out);
  assert.equal(read(root, "gen/index.txt"), "a.txt\nb.txt\nc.txt\n");
});

test("write_if_changed_generators_count_as_regenerated", () => {
  // feat adds b, main adds b and c: the merged index and mirror equal HEAD's (the bootstrap), so the
  // emitters, which skip a write that changes nothing, write neither in either pass. Their check
  // modes report no drift, so the bootstrap is the regenerated result.
  const root = conflictedMerge({}, { mainFeatures: ["b", "c"] });
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
  const r = regen(root, ["--merge"], { STUB_IF_CHANGED: "1" });
  assert.equal(r.code, 0, r.out);
  assert.ok(r.log.includes("check-index") && r.log.includes("check-mirror"), r.log.join(","));
  assert.deepEqual(unmerged(root), []);
  assert.equal(read(root, "gen/index.txt"), "a.txt\nb.txt\nc.txt\n");
  assert.equal(read(root, "gen/mirror.txt"), "m:a.txt\nm:b.txt\nm:c.txt\n");
});

test("a bootstrap left unwritten is refused when the row's check mode reports drift", () => {
  const root = conflictedMerge({}, { mainFeatures: ["b", "c"] });
  const before = generatedFiles(root);
  const r = regen(root, ["--merge"], { STUB_IF_CHANGED: "1", STUB_CHECK_DRIFT: "1" });
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NOT_REGENERATED gen\/index\.txt/);
  assert.match(r.out, /REGEN_NOT_REGENERATED gen\/mirror\.txt/);
  assert.deepEqual(generatedFiles(root), before);
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
});

test("merge_without_a_merge_in_progress_refuses", () => {
  const root = repo();
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_NO_MERGE/);
  assert.deepEqual(r.log, [], "nothing runs, not even --list");
});

test("a conflicted generator is an unmerged source, not a failing generator", () => {
  const root = conflictedMerge({ "gen.mjs": [`${GEN}// main\n`, `${GEN}// feat\n`] });
  assert.ok(unmerged(root).includes("gen.mjs"));
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGEN_SOURCES_UNMERGED[\s\S]*gen\.mjs/);
  assert.doesNotMatch(r.out, /REGEN_GENERATOR_FAILED/);
  assert.deepEqual(r.log, [], "no --list runs");
});

// Fourth review fixes (2026-11-24).

test("the gen-registries rows declare their check mode: the same command without --write", async () => {
  const { ROWS } = await import("./regen.mjs");
  for (const row of ROWS.filter((r) => r.run.includes("scripts/gen-registries.mjs"))) {
    assert.deepEqual(row.check, row.run.filter((a) => a !== "--write"), row.name);
  }
  assert.ok(ROWS.filter((r) => r.check).every((r) => r.run.includes("scripts/gen-registries.mjs")));
});

for (const into of ["feat", "main"]) {
  test(`lock_refuses_a_downgrade_hidden_by_a_newer_major_line (merging ${into === "feat" ? "integration into a feature" : "a feature into integration"})`, () => {
    // base foo {1.0.0, 2.0.0}; feat {1.0.2, 2.0.0} + bar; main {1.0.1, 2.0.0}. The stub keeps the
    // integration seed: foo 1.0.1 on the 1.x line, below feat's 1.0.2; 2.0.0 must not hide it.
    const two = cargoPkg("foo", "2.0.0");
    const root = lockMerge({ into, baseExtra: two, featFoo: "1.0.2", featExtra: two, mainFoo: "1.0.1", mainExtra: two });
    const conflicted = read(root, "Cargo.lock");
    const r = regen(root, ["--merge", "--lock"]);
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /REGEN_LOCK_DOWNGRADE foo 1\.0\.1/);
    assert.equal(read(root, "Cargo.lock"), conflicted);
    assert.ok(unmerged(root).includes("Cargo.lock"));
    const ok = regen(root, ["--merge", "--lock"], { STUB_LOCK_PIN: "foo 1.0.2" });
    assert.equal(ok.code, 0, ok.out);
    assert.match(read(root, "Cargo.lock"), /name = "foo"\nversion = "1\.0\.2"[\s\S]*name = "foo"\nversion = "2\.0\.0"/);
  });
}

test("downgrades: one rule per semver-compatible line", async () => {
  const { downgrades, lockPackages } = await import("./regen/lock.mjs");
  const lock = (...pkgs) => lockPackages(pkgs.map(([n, v]) => cargoPkg(n, v)).join("\n"));
  const ws = (...vs) => lock(...vs.map((v) => ["windows-sys", v]));
  const codes = (lines) => lines.map((l) => l.split(" (")[0]);
  // The windows-sys shape: the result must hold 0.59.1 (feature) beside integration's 0.60.0.
  const parents = { base: ws("0.52.0", "0.59.0"), ours: ws("0.52.0", "0.59.1"), theirs: ws("0.52.0", "0.59.0", "0.60.0") };
  assert.deepEqual(codes(downgrades(ws("0.52.0", "0.59.0", "0.60.0"), parents)), ["REGEN_LOCK_DOWNGRADE windows-sys 0.59.0"]);
  assert.deepEqual(downgrades(ws("0.52.0", "0.59.1", "0.60.0"), parents), []);
  // A line both parents hold must stay; a line integration added must stay too.
  assert.deepEqual(codes(downgrades(ws("0.59.1", "0.60.0"), parents)), ["REGEN_LOCK_DOWNGRADE windows-sys 0.52.0"]);
  assert.deepEqual(codes(downgrades(ws("0.52.0", "0.59.1"), parents)), ["REGEN_LOCK_DOWNGRADE windows-sys 0.60.0"]);
  // A line one parent dropped from the base may go.
  const dropped = { base: ws("0.52.0", "0.59.0"), ours: ws("0.59.0"), theirs: ws("0.52.0", "0.59.0") };
  assert.deepEqual(downgrades(ws("0.59.0"), dropped), []);
  // 0.x lines are per minor, 0.0.x per patch: each parent added its own line, so both stay.
  const zero = { base: lock(), ours: lock(["z", "0.0.1"], ["y", "0.1.0"]), theirs: lock(["z", "0.0.2"], ["y", "0.2.0"]) };
  assert.deepEqual(codes(downgrades(lock(["z", "0.0.2"], ["y", "0.2.0"]), zero)), ["REGEN_LOCK_DOWNGRADE z 0.0.1", "REGEN_LOCK_DOWNGRADE y 0.1.0"]);
  assert.deepEqual(downgrades(lock(["z", "0.0.1"], ["z", "0.0.2"], ["y", "0.1.0"], ["y", "0.2.0"]), zero), []);
});

test("downgrades: a version one parent dropped while the other kept it unchanged may stay", async () => {
  const { downgrades, lockPackages } = await import("./regen/lock.mjs");
  const lock = (...pkgs) => lockPackages(pkgs.map(([n, v]) => cargoPkg(n, v)).join("\n"));
  const parents = { base: lock(["foo", "1.0.0"]), ours: lock(), theirs: lock(["foo", "1.0.0"], ["b", "1.0.0"]) };
  assert.deepEqual(downgrades(lock(["foo", "1.0.0"], ["b", "1.0.0"]), parents), []);
  assert.deepEqual(downgrades(lock(["foo", "1.0.0"], ["b", "1.0.0"]), { ...parents, ours: parents.theirs, theirs: parents.ours }), []);
});

for (const op of ["rebase", "cherry-pick"]) {
  test(`a conflicted ${op} is refused in both modes`, () => {
    const root = conflictedMerge({}, { op });
    assert.ok(unmerged(root).length);
    const before = generatedFiles(root);
    for (const args of [[], ["--merge"]]) {
      const r = regen(root, args);
      assert.equal(r.code, 1, r.out);
      assert.match(r.out, new RegExp(`REGEN_NOT_A_MERGE ${op}: resolve generated files by hand or redo it as a merge`));
      assert.doesNotMatch(r.out, /REGEN_USE_MERGE|REGEN_NO_MERGE/);
      assert.deepEqual(r.log, [], "nothing runs");
      assert.deepEqual(generatedFiles(root), before);
    }
  });
}

// Windows: process.kill(ppid, "SIGTERM") terminates without running the handlers.
test("a signal during the last row is not lost: the run is undone", { skip: process.platform === "win32" }, () => {
  const root = conflictedMerge(LOCK_EDIT);
  const conflicted = read(root, "Cargo.lock");
  const before = generatedFiles(root);
  const r = regen(root, ["--merge", "--lock"], { STUB_KILL_PARENT: "mirror" });
  assert.equal(r.code, 143, r.out);
  assert.match(r.out, /REGEN_INTERRUPTED SIGTERM/);
  assert.equal(read(root, "Cargo.lock"), conflicted);
  assert.deepEqual(generatedFiles(root), before);
  assert.ok(unmerged(root).includes("Cargo.lock"));
  assert.deepEqual(unmerged(root).filter((p) => p !== "Cargo.lock"), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
});
