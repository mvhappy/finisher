// Tests for scripts/regen.mjs (#230, XCUT-8 Task 1): fixture repositories in a temp dir, the
// generators replaced by one stub script (`gen.mjs <role>`) through `--generators <file>`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot } from "./gate-helpers.mjs";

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
const GEN = String.raw`
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
const role = process.argv[2];
appendFileSync("log.txt", role + "\n");
if (process.env.STUB_FAIL === role) { console.error("stub " + role + " broke"); process.exit(3); }
const compiled = (p) => {
  if (!existsSync(p)) { console.error("compile: " + p + " is missing"); process.exit(4); }
  const t = readFileSync(p, "utf8");
  if (/^<{7} /m.test(t)) { console.error("compile: " + p + " has conflict markers"); process.exit(4); }
  return t;
};
const put = (p, t) => { mkdirSync(p.split("/").slice(0, -1).join("/"), { recursive: true }); writeFileSync(p, t); };
const pkg = (n, v) => "[[package]]\nname = \"" + n + "\"\nversion = \"" + v + "\"\nsource = \"registry+https://example.invalid/index\"\n";
if (role === "index") put("gen/index.txt", readdirSync("src/features").sort().map((f) => f + "\n").join(""));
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
if (role === "mirror") {
  const doc = JSON.parse(readFileSync("out/schema.json", "utf8"));
  put("gen/mirror.txt", doc.entries.map((e) => "m:" + e + "\n").join("") + (doc.mirror ? "seen " + doc.mirror.length + "\n" : ""));
}
if (role === "list-index") console.log(JSON.stringify([{ path: "gen/index.txt", empty: "" }]));
if (role === "list-mirror") console.log(JSON.stringify([{ path: process.env.STUB_BACKSLASH ? "gen\\mirror.txt" : "gen/mirror.txt", empty: "" }]));
if (role === "lock") {
  let t = readFileSync("Cargo.lock", "utf8");
  if (!t.includes("name = \"bar\"")) t += "\n" + pkg("bar", "2.0.0");
  if (process.env.STUB_LOCK_ADD) t += "\n" + pkg("evil", "9.9.9");
  writeFileSync("Cargo.lock", t);
}
`;

const GENERATORS = `
export const rows = [
  { stage: 1, name: "index", input: "gen.mjs", run: ["node", "gen.mjs", "index"], list: ["node", "gen.mjs", "list-index"] },
  { stage: 2, name: "export", input: "gen.mjs", run: ["node", "gen.mjs", "export"], outputs: ["out/schema.json"] },
  { stage: 2, name: "ledger", input: "ledger.on", run: ["node", "gen.mjs", "ledger"], outputs: [{ path: "out/ledger.txt", ledger: true }] },
  { stage: 2, name: "not yet", input: "crates/not-yet/export.rs", run: ["node", "gen.mjs", "not-yet"], outputs: ["out/not-yet.json"] },
  { stage: 3, name: "mirror", input: "gen.mjs", run: ["node", "gen.mjs", "mirror"], list: ["node", "gen.mjs", "list-mirror"] },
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
    env: { ...gitEnv(root), ...env },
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
    ".gitignore": "log.txt\n.git-empty-config\ngens.mjs\n",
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
function conflictedMerge(edit = {}) {
  const root = repo();
  git(root, "switch", "-q", "-c", "feat");
  writeFileSync(join(root, "src/features/b.txt"), "b\n");
  for (const [p, [, theirs]] of Object.entries(edit)) writeFileSync(join(root, p), theirs);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "feat");
  git(root, "switch", "-q", "main");
  writeFileSync(join(root, "src/features/c.txt"), "c\n");
  for (const [p, [ours]] of Object.entries(edit)) writeFileSync(join(root, p), ours);
  generate(root);
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "main");
  const m = git(root, "merge", "--no-edit", "feat");
  assert.notEqual(m.code, 0, "the fixture merge must conflict");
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
  writeFileSync(join(root, "notes.txt"), "edited, not staged\n");
  assert.deepEqual(unmerged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json"]);
  const r = regen(root, ["--merge"]);
  assert.equal(r.code, 0, r.out);
  assert.deepEqual(unmerged(root), []);
  assert.equal(read(root, "gen/index.txt"), "a.txt\nb.txt\nc.txt\n");
  assert.equal(read(root, "gen/mirror.txt"), "m:a.txt\nm:b.txt\nm:c.txt\n");
  // Staged: the merge's source (b, from feat) and the generated files; never notes.txt.
  assert.deepEqual(staged(root), ["gen/index.txt", "gen/mirror.txt", "out/schema.json", "src/features/b.txt"]);
  assert.match(git(root, "status", "--porcelain", "notes.txt").stdout, /^ M notes\.txt/);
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

test("the default rows: stage order, the four exporters, gen-registries per stage", async () => {
  const { ROWS, LOCK } = await import("./regen.mjs");
  const stages = ROWS.map((r) => r.stage);
  assert.deepEqual(stages, [...stages].sort((a, b) => a - b));
  assert.deepEqual(
    ROWS.filter((r) => r.stage === 2).map((r) => r.run.slice(0, 2).join(" ")),
    [
      "node packages/core-types/scripts/generate.mjs",
      "node packages/eval/scripts/generate.mjs",
      "node packages/core-types/scripts/generate-errors.mjs",
      "node scripts/check-registry.mjs",
    ],
  );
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

test("symlinked_generated_path_is_refused", () => {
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

test("runs as main through a symlinked path", () => {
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
