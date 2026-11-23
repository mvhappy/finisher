// `pnpm regen` (#230, XCUT-8): runs every generator of the repository in the one regeneration
// order, each stage on disk before the next starts, then proves the result is a fixpoint.
//   0. lock (only with `--merge --lock`): re-resolve a conflicted Cargo.lock before any Cargo consumer.
//   1. source indexes: `gen-registries.mjs --stage index --write` (file names and text only).
//   2. exporters (a) core types, (b) eval types, (c) the error catalogue, (d) the command registry.
//   3. mirrors: `gen-registries.mjs --stage mirror --write` (may read stage 2's output).
//   4. fixpoint: stages 1-3 run again and must change no generated file (REGEN_NOT_A_FIXPOINT);
//      an exporter that read a mirror would see the new mirror and write something else.
// A row whose `input` does not exist yet is skipped (the sibling plans' exporters and emitters).
//
// The generated set is the union of the declared `outputs` of every row that runs and the declared
// files of every emitter that runs (`gen-registries.mjs --list --stage <s>` prints `[{ path, empty }]`);
// a skipped row's outputs are not in it. An output is a path or `{ path, ledger: true }`: a ledger is
// an append-only file that is also an input of its own write (the class and name ledgers). Before
// stage 1 every generated file that is unmerged, missing or carries conflict markers is restored to
// a bootstrap: a cleanly merged file from the index (stage 0, so merged history survives); an
// unmerged one from HEAD, or for a file HEAD lacks, the emitter's empty form; so stage 2 compiles
// while a mirror it includes is not yet regenerated. No exporter may read a mirror (stage 4 proves
// it). An unmerged ledger is refused (REGEN_LEDGER_CONFLICT: its `merge=union` should have merged
// it; one side's copy would drop the other's lines). A generated path that is, or lies under, a
// symlink is refused before anything is written (REGEN_SYMLINK).
//
// `--merge`: inside a conflicted merge. Refuses (REGEN_SOURCES_UNMERGED) while any path outside the
// generated set is unmerged, since stage 2 compiles the sources; afterwards stages exactly the
// generated set (never picks a side by hand). No generator may change Cargo.lock (cargo without
// `--locked`): REGEN_LOCK_CHANGED, the lock is put back. With `--lock` the final lock is checked
// against both parents again right before staging, and any failure after the seed puts the
// conflicted lock back, still unmerged. `--lock` (opt-in, with `--merge`): takes our side of
// Cargo.lock (`:2:`), runs `cargo update --workspace --offline`, and fails closed when the result
// holds a `(name, version, source)` absent from both parents' locks (REGEN_LOCK_NEW_VERSION: the
// conflicted file is put back for hand resolution).
// `--generators <file.mjs>` replaces ROWS and LOCK by that module's `rows` and `lock` (the tests' stubs).
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const GEN_REGISTRIES = "scripts/gen-registries.mjs";

/** The regeneration order. `run` is spawned at the root ("node" is this Node); `outputs` are the
 * files a row writes; `list` prints an emitter stage's declared files and their empty forms. */
export const ROWS = [
  {
    stage: 1,
    name: "source indexes",
    input: GEN_REGISTRIES,
    run: ["node", GEN_REGISTRIES, "--stage", "index", "--write"],
    list: ["node", GEN_REGISTRIES, "--list", "--stage", "index"],
  },
  {
    stage: 2,
    name: "core types",
    input: "packages/core-types/scripts/generate.mjs",
    run: ["node", "packages/core-types/scripts/generate.mjs"],
    outputs: [
      "packages/core-types/schema/fin-core.schema.json",
      "packages/core-types/src/generated/index.ts",
      "packages/contracts/src/generated/schemas.ts",
    ],
  },
  {
    stage: 2,
    name: "eval types",
    input: "packages/eval/scripts/generate.mjs",
    run: ["node", "packages/eval/scripts/generate.mjs"],
    outputs: ["packages/eval/src/generated/eval-types.ts"],
  },
  {
    // D51 (2026-11-23-arch-errors.md): fin-errors' `export_catalogue`, wrapped by its exporter.
    stage: 2,
    name: "error catalogue",
    input: "packages/core-types/scripts/generate-errors.mjs",
    run: ["node", "packages/core-types/scripts/generate-errors.mjs"],
    outputs: [
      "packages/contracts/errors.json",
      "packages/contracts/src/generated/errors.ts",
      { path: "crates/fin-errors/tests/data/classes.txt", ledger: true },
    ],
  },
  {
    // D54 (2026-11-23-arch-fin-commands.md): `fin schema --registry` and its sibling exports.
    stage: 2,
    name: "command registry",
    input: "scripts/check-registry.mjs",
    run: ["node", "scripts/check-registry.mjs", "--write"],
    outputs: [
      "packages/contracts/registry.json",
      "packages/contracts/fin-outputs.json",
      "packages/contracts/fin-flags.json",
      { path: "packages/contracts/registry-ledger.txt", ledger: true },
    ],
  },
  {
    stage: 3,
    name: "mirrors",
    input: GEN_REGISTRIES,
    run: ["node", GEN_REGISTRIES, "--stage", "mirror", "--write"],
    list: ["node", GEN_REGISTRIES, "--list", "--stage", "mirror"],
  },
];

/** Stage 0: the lock resolver (`--merge --lock` only). */
export const LOCK = { input: "Cargo.lock", run: ["cargo", "update", "--workspace", "--offline"] };

const LOCK_FILE = "Cargo.lock";
const MARKERS = /^(<{7}|>{7}|\|{7}) |^={7}$/m;

class Fail extends Error {
  constructor(message, code = 1) {
    super(message);
    this.code = code;
  }
}

function parseArgs(argv) {
  const opts = { root: process.cwd(), generators: null, merge: false, lock: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--merge") opts.merge = true;
    else if (a === "--lock") opts.lock = true;
    else if ((a === "--root" || a === "--generators") && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else throw new Fail(`REGEN_USAGE: unknown argument ${a}; usage: regen [--merge [--lock]] [--root <dir>] [--generators <file.mjs>]`, 2);
  }
  if (opts.lock && !opts.merge) throw new Fail("REGEN_USAGE: --lock re-resolves a conflicted Cargo.lock and needs --merge", 2);
  return opts;
}

function spawn(root, argv, opts = {}) {
  const [cmd, ...args] = argv;
  return spawnSync(cmd === "node" ? process.execPath : cmd, args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    ...opts,
  });
}

function git(root, ...args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "buffer", maxBuffer: 256 * 1024 * 1024 });
  return { ok: r.status === 0, out: r.stdout, err: r.stderr?.toString() ?? "" };
}

/** Runs one row with its output passed through; a failure stops the run. */
function runRow(root, row) {
  console.log(`regen: stage ${row.stage} ${row.name}`);
  const r = spawn(root, row.run, { stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} (exit ${r.status ?? r.signal ?? r.error?.message})`);
}

const present = (root, row) => existsSync(join(root, row.input));
const slashes = (p) => p.replaceAll("\\", "/");

/** The generated set of the rows that run: path -> { empty (null when none is declared), ledger }. */
function inventory(root, rows) {
  const set = new Map();
  const add = (p, empty, ledger) => {
    const prev = set.get(p);
    set.set(p, { empty: empty ?? prev?.empty ?? null, ledger: ledger || !!prev?.ledger });
  };
  for (const row of rows) {
    for (const o of row.outputs ?? []) add(slashes(typeof o === "string" ? o : o.path), null, typeof o === "object" && !!o.ledger);
    if (!row.list) continue;
    const r = spawn(root, row.list);
    if (r.status !== 0) throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} --list (exit ${r.status})\n${r.stdout}${r.stderr}`);
    let files;
    try {
      files = JSON.parse(r.stdout);
    } catch (e) {
      throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} --list printed no JSON: ${e.message}`);
    }
    for (const f of files) add(slashes(f.path), typeof f.empty === "string" ? f.empty : null, false);
  }
  return set;
}

/** Declared outputs of the rows that are skipped (and not generated by a row that runs). */
function skippedOutputs(rows, set) {
  return rows.flatMap((row) => (row.outputs ?? []).map((o) => slashes(typeof o === "string" ? o : o.path))).filter((p) => !set.has(p));
}

/** REGEN_SYMLINK: a generated path, or a directory above it inside the root, is a symlink. */
function refuseSymlinks(root, paths) {
  const bad = [];
  for (const p of paths) {
    const parts = p.split("/");
    for (let i = 1; i <= parts.length; i++) {
      let st;
      try {
        st = lstatSync(join(root, ...parts.slice(0, i)));
      } catch {
        break; // missing: nothing below it exists either
      }
      if (st.isSymbolicLink()) {
        bad.push(p);
        break;
      }
    }
  }
  if (bad.length) throw new Fail(bad.map((p) => `REGEN_SYMLINK ${p}`).join("\n") + "\na generated path must not be or lie under a symlink (regen would write through it)");
}

function unmergedPaths(root) {
  const r = git(root, "diff", "--name-only", "-z", "--diff-filter=U");
  if (!r.ok) throw new Fail(`REGEN_GIT_FAILED: git diff --diff-filter=U\n${r.err}`);
  return [...new Set(r.out.toString("utf8").split("\0").filter(Boolean))].sort();
}

const has = (root, rev) => git(root, "cat-file", "-e", rev).ok;

/** Restores each generated file that is unmerged, missing or carries conflict markers. */
function bootstrap(root, set, unmerged) {
  for (const [p, { empty }] of set) {
    const full = join(root, p);
    const broken = unmerged.has(p) || !existsSync(full) || MARKERS.test(readFileSync(full, "utf8"));
    if (!broken) continue;
    let text = null;
    let from = null;
    if (!unmerged.has(p) && has(root, `:0:${p}`)) {
      text = git(root, "show", `:0:${p}`).out;
      from = "the index";
    } else if (unmerged.has(p) && has(root, `HEAD:${p}`)) {
      text = git(root, "show", `HEAD:${p}`).out;
      from = "HEAD";
    } else if (empty !== null) {
      text = empty;
      from = "its empty form";
    }
    if (text === null) continue; // an exporter's new output: the exporter writes it
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, text);
    console.log(`regen: bootstrap ${p} from ${from}`);
  }
}

function snapshot(root, set) {
  const s = new Map();
  for (const p of set.keys()) s.set(p, existsSync(join(root, p)) ? readFileSync(join(root, p), "utf8") : null);
  return s;
}

/** Cargo.lock's packages as `name version source` keys. */
export function lockPackages(text) {
  const keys = new Map();
  for (const block of text.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const field = (k) => block.match(new RegExp(`^${k} = "([^"]*)"`, "m"))?.[1] ?? "";
    const name = field("name");
    if (!name) continue;
    keys.set(`${name} ${field("version")} ${field("source")}`, { name, version: field("version") });
  }
  return keys;
}

/** Stage 0. Returns `{ conflicted, parents }` when the lock was re-resolved (and must be staged). */
function lockStage(root, lock, unmerged) {
  if (!unmerged.has(LOCK_FILE)) {
    console.log("regen: stage 0 lock: Cargo.lock is not unmerged; nothing to resolve");
    return null;
  }
  const full = join(root, LOCK_FILE);
  const conflicted = readFileSync(full);
  const ours = git(root, "show", `:2:${LOCK_FILE}`);
  const theirs = git(root, "show", `:3:${LOCK_FILE}`);
  if (!ours.ok || !theirs.ok) throw new Fail(`REGEN_LOCK_NO_PARENTS: Cargo.lock has no ours/theirs stage to resolve from\n${ours.err}${theirs.err}`);
  const parents = new Set([...lockPackages(ours.out.toString("utf8")).keys(), ...lockPackages(theirs.out.toString("utf8")).keys()]);
  writeFileSync(full, ours.out);
  console.log("regen: stage 0 lock");
  const r = spawn(root, lock.run, { stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) {
    writeFileSync(full, conflicted);
    throw new Fail(`REGEN_GENERATOR_FAILED lock (exit ${r.status}); Cargo.lock is left conflicted for hand resolution`);
  }
  const state = { conflicted, parents };
  checkLockAdds(root, state);
  return state;
}

/** lock_adds_no_version: the lock on disk holds no package absent from both parents. */
function checkLockAdds(root, { conflicted, parents }) {
  const full = join(root, LOCK_FILE);
  const added = [...lockPackages(readFileSync(full, "utf8"))].filter(([k]) => !parents.has(k));
  if (added.length) {
    writeFileSync(full, conflicted);
    throw new Fail(
      added.map(([, p]) => `REGEN_LOCK_NEW_VERSION ${p.name} ${p.version}`).join("\n") +
        "\nCargo.lock is left conflicted for hand resolution (the re-resolve chose a version neither parent locks)",
    );
  }
}

/** Guards Cargo.lock through the generator passes. With a resolved lock: `check` re-runs the parent
 * rule on the final lock and `restore` puts the conflicted lock back. Without: no generator may
 * change it (REGEN_LOCK_CHANGED), and `restore` puts the bytes it started with back. */
function lockGuard(root, resolved) {
  const full = join(root, LOCK_FILE);
  if (resolved) return { check: () => checkLockAdds(root, resolved), restore: () => writeFileSync(full, resolved.conflicted) };
  const read = () => (existsSync(full) ? readFileSync(full) : null);
  const before = read();
  const same = () => {
    const now = read();
    return now === before || (now && before && now.equals(before));
  };
  const restore = () => {
    if (same()) return;
    if (before) writeFileSync(full, before);
    else rmSync(full, { force: true });
  };
  return {
    check: () => {
      if (same()) return;
      restore();
      throw new Fail("REGEN_LOCK_CHANGED: a generator changed Cargo.lock (cargo ran without --locked); it is put back. Update the lock first (or pass --merge --lock for a conflicted one)");
    },
    restore,
  };
}

function stage(root, paths) {
  const add = paths.filter((p) => existsSync(join(root, p)) || git(root, "ls-files", "--error-unmatch", "--", p).ok);
  if (!add.length) return;
  const r = git(root, "add", "-A", "--", ...add);
  if (!r.ok) throw new Fail(`REGEN_GIT_FAILED: git add\n${r.err}`);
  console.log(`regen: staged ${add.length} generated file(s)`);
}

export async function main(argv) {
  const opts = parseArgs(argv);
  const { root } = opts;
  let allRows = ROWS;
  let lock = LOCK;
  if (opts.generators) {
    const mod = await import(pathToFileURL(opts.generators).href);
    allRows = mod.rows;
    lock = mod.lock ?? LOCK;
  }
  for (const row of allRows) if (!present(root, row)) console.log(`regen: skip ${row.name} (no ${row.input})`);
  const rows = allRows.filter((row) => present(root, row));
  const set = inventory(root, rows);
  const unmerged = new Set(unmergedPaths(root));
  refuseSymlinks(root, [...set.keys(), ...(opts.lock ? [LOCK_FILE] : [])]);
  const ledgers = [...set].filter(([p, o]) => o.ledger && unmerged.has(p)).map(([p]) => p);
  if (ledgers.length) {
    throw new Fail(ledgers.map((p) => `REGEN_LEDGER_CONFLICT ${p}`).join("\n") + "\nan append-only ledger is unmerged (its merge=union line missing?): merge both sides' lines by hand; regen never takes one side");
  }
  if (opts.merge) {
    const handled = (p) => set.has(p) || (opts.lock && p === LOCK_FILE);
    const sources = [...unmerged].filter((p) => !handled(p));
    if (sources.length) {
      const skipped = new Set(skippedOutputs(allRows, set));
      throw new Fail(
        `REGEN_SOURCES_UNMERGED: resolve these first (stage 2 compiles them)${sources.includes(LOCK_FILE) ? "; or pass --lock for Cargo.lock" : ""}:\n${sources.map((p) => `  ${p}${skipped.has(p) ? " (output of a skipped generator)" : ""}`).join("\n")}`,
      );
    }
  }
  const resolved = opts.lock ? lockStage(root, lock, unmerged) : null;
  const guard = lockGuard(root, resolved);
  try {
    bootstrap(root, set, unmerged);
    const pass = () => {
      for (const row of rows) runRow(root, row);
    };
    pass();
    const first = snapshot(root, set);
    console.log("regen: stage 4 fixpoint");
    pass();
    const changed = [...snapshot(root, set)].filter(([p, t]) => first.get(p) !== t).map(([p]) => p);
    if (changed.length) {
      throw new Fail(changed.map((p) => `REGEN_NOT_A_FIXPOINT ${p}`).join("\n") + "\na second run changed these: a generator reads a file generated after it (an exporter read a mirror?)");
    }
    guard.check();
    if (opts.merge) stage(root, [...set.keys(), ...(resolved ? [LOCK_FILE] : [])]);
  } catch (e) {
    guard.restore();
    throw e;
  }
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch((e) => {
    console.log(e instanceof Fail ? e.message : `REGEN_FAILED: ${e.stack ?? e}`);
    process.exitCode = e instanceof Fail ? e.code : 1;
  });
}
