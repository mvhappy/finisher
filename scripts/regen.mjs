// `pnpm regen` (#230, XCUT-8): runs every generator of the repository in the one regeneration
// order, each stage on disk before the next starts, then proves the result is a fixpoint.
//   0. lock (only with `--merge --lock`): re-resolve a conflicted Cargo.lock before any Cargo consumer.
//   1. source indexes: `gen-registries.mjs --stage index --write` (file names and text only).
//   2. exporters (a) core types, (b) eval types, (c) the error catalogue, (d) the command registry,
//      (e) the message keys.
//   3. mirrors: `gen-registries.mjs --stage mirror --write` (may read stage 2's output), then the
//      contracts' page-safe files (they load the contract, mirrors included).
//   4. fixpoint: stages 1-3 run again and must change no generated file (REGEN_NOT_A_FIXPOINT);
//      an exporter that read a mirror would see the new mirror and write something else.
// A row whose `input` does not exist yet is skipped (the sibling plans' exporters and emitters).
// Rows run sorted by stage (a stable sort: the array order within a stage).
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
// symlink is refused before anything is written (REGEN_SYMLINK). A broken file whose index copy
// (stage 0) carries conflict markers is refused (REGEN_MARKERS_STAGED: someone staged them).
// Every generated file that was unmerged or bootstrapped must be written by one of its rows in
// either pass, or end with other bytes than its bootstrap, or be confirmed by a declaring row's
// `check` mode (exit 0: no drift; a write-if-changed emitter whose correct result equals the
// bootstrap writes nothing); else REGEN_NOT_REGENERATED (a declared output its generator does not
// write, so the bootstrap would stand as the resolution). Any failure, or SIGHUP/SIGINT/SIGTERM
// (REGEN_INTERRUPTED, checked again before staging and before success), puts every generated file
// back as it was before the run, and with `--merge` their index entries too (conflicts stay
// conflicts), and the lock.
// Without `--merge`, a tree with any unmerged path is refused (REGEN_USE_MERGE). A rebase,
// cherry-pick or revert in progress (no MERGE_HEAD) is refused in both modes (REGEN_NOT_A_MERGE).
//
// `--merge`: inside a conflicted merge (no MERGE_HEAD: REGEN_NO_MERGE). Refuses
// (REGEN_SOURCES_UNMERGED) while any path outside the generated set is unmerged, since stage 2
// compiles the sources; a row's own `code` is checked before any `--list` runs. Refuses
// (REGEN_TREE_DIRTY) while `git status` shows anything but the merge's unmerged or staged paths
// (an untracked or unstaged source would be generated from but not committed); a generated file
// may be dirty (it is regenerated), a ledger only when it is bootstrapped from the index. Ignored
// files do not count. Afterwards stages exactly the generated set (never picks a side by hand). No generator may change Cargo.lock (cargo without
// `--locked`): REGEN_LOCK_CHANGED after the row that did, the lock is put back. `--lock` (opt-in,
// with `--merge`): seeds Cargo.lock from the integration side, runs `cargo update --workspace
// --offline`, and checks the result against both parents after the resolver and after every row
// (`scripts/regen/lock.mjs`: REGEN_LOCK_NO_INTEGRATION, REGEN_LOCK_NEW_VERSION, REGEN_LOCK_DOWNGRADE).
// `--generators <file.mjs>` replaces ROWS and LOCK by that module's `rows` and `lock` (the tests' stubs).
import { existsSync, lstatSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { checkInterrupted, Fail, git, has, runCommand, spawnCapture, trapSignals } from "./regen/common.mjs";
import { integrationStage, LOCK_FILE, lockGuard, lockStage } from "./regen/lock.mjs";

export { lockPackages } from "./regen/lock.mjs";

const GEN_REGISTRIES = "scripts/gen-registries.mjs";

/** The regeneration order. `run` is spawned at the root ("node" is this Node); `outputs` are the
 * files a row writes; `list` prints an emitter stage's declared files and their empty forms; `check`
 * (optional) is the row's check mode, exit 0 when its files on disk are current; `code` (default:
 * `input`) are the files and directories (`/`-terminated) the row runs, refused while unmerged
 * before any `list` runs. */
export const ROWS = [
  {
    stage: 1,
    name: "source indexes",
    input: GEN_REGISTRIES,
    run: ["node", GEN_REGISTRIES, "--stage", "index", "--write"],
    list: ["node", GEN_REGISTRIES, "--list", "--stage", "index"],
    check: ["node", GEN_REGISTRIES, "--stage", "index"],
    code: [GEN_REGISTRIES, "scripts/registries/"],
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
      "packages/plugin-sdk/src/generated/model.ts",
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
    outputs: ["packages/contracts/errors.json", "packages/contracts/src/generated/errors.ts", "packages/contracts/src/generated/error-class.ts", "packages/preview/src/generated/error-class.ts"],
  },
  {
    // The class ledger's owner write: `export_catalogue -- --ledger` adds every row's line.
    stage: 2,
    name: "error class ledger",
    input: "crates/fin-errors/examples/export_catalogue.rs",
    run: ["cargo", "run", "--locked", "-q", "-p", "fin-errors", "--example", "export_catalogue", "--", "--ledger"],
    outputs: [{ path: "crates/fin-errors/tests/data/classes.txt", ledger: true }],
  },
  {
    // P0 Task 6 (fc §2.4 gate 4): the handbook page's rows, read from `HOST_FEATURES`; the drift
    // gate is `scripts/check-handbook.mjs`.
    stage: 2,
    name: "plugin handbook",
    input: "crates/fin-plugin-api/examples/export_handbook.rs",
    run: ["cargo", "run", "--locked", "-q", "-p", "fin-plugin-api", "--example", "export_handbook"],
    outputs: ["docs/plugins/host-features.md"],
  },
  {
    // D54 (2026-11-23-arch-fin-commands.md): `fin schema --registry` and its sibling exports.
    stage: 2,
    name: "command registry",
    input: "scripts/check-registry.mjs",
    // `--no-history`: the name-history check is the gate's, not regeneration's (it needs the
    // integration ref, which a fresh clone may lack).
    run: ["node", "scripts/check-registry.mjs", "--write", "--no-history"],
    outputs: [
      "packages/contracts/registry.json",
      "packages/contracts/fin-outputs.json",
      "packages/contracts/fin-flags.json",
      { path: "packages/contracts/registry-ledger.txt", ledger: true },
    ],
  },
  {
    // sp9 Task 3: the first-party message keys with their arguments, and the source messages the
    // bundle loads, from messages/en/<area>.json. The generator imports `@finisher/i18n/core` by
    // name, so its code is that entry and what it reaches (scripts/i18n-generate.test.mjs holds the list).
    stage: 2,
    name: "message keys",
    input: "packages/i18n/scripts/generate.mjs",
    run: ["node", "packages/i18n/scripts/generate.mjs"],
    outputs: ["packages/i18n/src/generated/keys.ts", "packages/i18n/src/generated/source.ts"],
    code: [
      "packages/i18n/scripts/generate.mjs",
      "packages/i18n/package.json",
      "packages/i18n/src/catalogue.ts",
      "packages/i18n/src/core.ts",
      "packages/i18n/src/direction.ts",
      "packages/i18n/src/format.ts",
      "packages/i18n/src/intl.ts",
      "packages/i18n/src/locale.ts",
      "packages/i18n/src/pseudo.ts",
      "packages/i18n/messages/en/",
    ],
  },
  {
    stage: 3,
    name: "mirrors",
    input: GEN_REGISTRIES,
    run: ["node", GEN_REGISTRIES, "--stage", "mirror", "--write"],
    list: ["node", GEN_REGISTRIES, "--list", "--stage", "mirror"],
    check: ["node", GEN_REGISTRIES, "--stage", "mirror"],
    code: [GEN_REGISTRIES, "scripts/registries/"],
  },
  {
    // sp9 Task 5: the contracts as the page loads them, plain data and types with no `effect`. It
    // loads the contract's modules, which include mirrors (the RPC index is stage 1's, the model
    // and error schemas stage 2's), so it runs after them and nothing reads its output.
    stage: 3,
    name: "page contracts",
    input: "packages/contracts/scripts/generate-page.mjs",
    run: ["node", "packages/contracts/scripts/generate-page.mjs"],
    outputs: [
      "packages/contracts/src/page/generated/rpc.ts",
      "packages/contracts/src/page/generated/rules.ts",
      "packages/contracts/src/page/generated/kinds.ts",
      "packages/contracts/src/page/generated/client-context.ts",
      "packages/contracts/src/page/generated/error-details.ts",
      "packages/contracts/src/page/generated/kept-answers.ts",
    ],
    code: ["packages/contracts/scripts/", "scripts/i18n/source.mjs"],
  },
];

/** Stage 0: the lock resolver (`--merge --lock` only). */
export const LOCK = { input: "Cargo.lock", run: ["cargo", "update", "--workspace", "--offline"] };

const MARKERS = /^(<{7}|>{7}|\|{7}) |^={7}$/m;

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

const present = (root, row) => existsSync(join(root, row.input));
const slashes = (p) => p.replaceAll("\\", "/");

/** The rows in stage order; within a stage, the array order. */
export const byStage = (rows) => rows.map((row, i) => ({ row, i })).sort((a, b) => a.row.stage - b.row.stage || a.i - b.i).map(({ row }) => row);

/** The generated set of the rows that run: path -> { empty (null when none is declared), ledger, rows }. */
function inventory(root, rows) {
  const set = new Map();
  const add = (p, empty, ledger, row) => {
    const prev = set.get(p);
    set.set(p, { empty: empty ?? prev?.empty ?? null, ledger: ledger || !!prev?.ledger, rows: new Set([...(prev?.rows ?? []), row]) });
  };
  for (const row of rows) {
    for (const o of row.outputs ?? []) add(slashes(typeof o === "string" ? o : o.path), null, typeof o === "object" && !!o.ledger, row);
    if (!row.list) continue;
    const r = spawnCapture(root, row.list);
    if (r.status !== 0) throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} --list (exit ${r.status})\n${r.stdout}${r.stderr}`);
    let files;
    try {
      files = JSON.parse(r.stdout);
    } catch (e) {
      throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} --list printed no JSON: ${e.message}`);
    }
    for (const f of files) add(slashes(f.path), typeof f.empty === "string" ? f.empty : null, false, row);
  }
  return set;
}

/** The generated set's paths for the rows that run at `root` (gates that do not read generated files import it). */
export const generatedPaths = (root, rows = ROWS) => new Set(inventory(root, byStage(rows.filter((row) => present(root, row)))).keys());

/** Declared outputs of the rows that are skipped (and not generated by a row that runs). */
function skippedOutputs(rows, set) {
  return rows.flatMap((row) => (row.outputs ?? []).map((o) => slashes(typeof o === "string" ? o : o.path))).filter((p) => !set.has(p));
}

/** REGEN_SOURCES_UNMERGED before any `--list`: a row's own code (`code`, default `input`; a
 * `/`-terminated entry is a directory) is unmerged, so its `--list` would fail on the markers. */
function refuseUnmergedCode(rows, unmerged) {
  const code = rows.flatMap((row) => row.code ?? [row.input]).map(slashes);
  const hit = [...unmerged].filter((p) => code.some((c) => (c.endsWith("/") ? p.startsWith(c) : p === c)));
  if (hit.length) throw new Fail(`REGEN_SOURCES_UNMERGED: resolve these first (regen runs them):\n${hit.map((p) => `  ${p}`).join("\n")}`);
}

const UNMERGED_XY = new Set(["DD", "AU", "UD", "UA", "DU", "AA", "UU"]);

/** REGEN_TREE_DIRTY (`--merge`): a path `git status` shows that is neither unmerged nor staged
 * (untracked, or with unstaged changes), unless regen regenerates it from the sources. */
function refuseDirty(root, set, plan, dirtyGenerated) {
  const r = git(root, "status", "--porcelain=v1", "-z", "--untracked-files=all");
  if (!r.ok) throw new Fail(`REGEN_GIT_FAILED: git status\n${r.err}`);
  const fields = r.out.toString("utf8").split("\0");
  const bootstrapped = new Set(plan.map(([p]) => p));
  const bad = [];
  for (let i = 0; i < fields.length; i++) {
    const e = fields[i];
    if (!e) continue;
    const [x, y, p] = [e[0], e[1], e.slice(3)];
    if (x === "R" || x === "C") i++; // the rename's source path follows
    if (UNMERGED_XY.has(x + y) || y === " ") continue;
    const g = set.get(p);
    if (g && (!g.ledger || bootstrapped.has(p))) {
      dirtyGenerated.add(p); // it must be regenerated, or it is refused (never staged as found)
      continue;
    }
    bad.push(p);
  }
  if (bad.length) {
    throw new Fail(`REGEN_TREE_DIRTY ${bad.sort().join(" ")}\nregen --merge stages what it generates from the tree: stage these into the merge, or move them aside, first`);
  }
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

/** The bootstrap of each generated file that is unmerged, missing or carries conflict markers:
 * `[path, bytes, from]`. A broken file whose index copy has markers is refused before any write. */
function bootstrapPlan(root, set, unmerged) {
  const plan = [];
  const staged = [];
  for (const [p, { empty }] of set) {
    const full = join(root, p);
    const broken = unmerged.has(p) || !existsSync(full) || MARKERS.test(readFileSync(full, "utf8"));
    if (!broken) continue;
    if (!unmerged.has(p) && has(root, `:0:${p}`)) {
      const text = git(root, "show", `:0:${p}`).out;
      if (MARKERS.test(text.toString("utf8"))) staged.push(p);
      else plan.push([p, text, "the index"]);
    } else if (unmerged.has(p) && has(root, `HEAD:${p}`)) plan.push([p, git(root, "show", `HEAD:${p}`).out, "HEAD"]);
    else if (empty !== null) plan.push([p, empty, "its empty form"]);
    // else: an exporter's new output; the exporter writes it
  }
  if (staged.length) throw new Fail(staged.map((p) => `REGEN_MARKERS_STAGED ${p}`).join("\n") + "\nthe index holds conflict markers for these: unstage them (git restore --staged) or resolve by hand");
  return plan;
}

function bootstrap(root, plan) {
  for (const [p, text, from] of plan) {
    const full = join(root, p);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, text);
    console.log(`regen: bootstrap ${p} from ${from}`);
  }
}

/** Each generated file's bytes (null when missing). */
function snapshot(root, paths) {
  const s = new Map();
  for (const p of paths) s.set(p, existsSync(join(root, p)) ? readFileSync(join(root, p)) : null);
  return s;
}

const sameBytes = (a, b) => a === b || (a !== null && b !== null && a.equals(b));

/** Puts every file of the snapshot back as it was. */
function restore(root, snap) {
  for (const [p, bytes] of snap) {
    const full = join(root, p);
    const now = existsSync(full) ? readFileSync(full) : null;
    if (sameBytes(now, bytes)) continue;
    if (bytes === null) rmSync(full, { force: true });
    else {
      mkdirSync(dirname(full), { recursive: true });
      writeFileSync(full, bytes);
    }
  }
}

/** A file's write stamp: its mtime and bytes (null when missing). */
function stamp(full) {
  if (!existsSync(full)) return null;
  return { mtime: statSync(full, { bigint: true }).mtimeNs, bytes: readFileSync(full) };
}

const written = (a, b) => (a === null) !== (b === null) || (a !== null && (a.mtime !== b.mtime || !a.bytes.equals(b.bytes)));

/** One pass over the rows; returns path -> the rows that wrote it. The lock guard runs after each row. */
async function pass(root, rows, set, guard) {
  const paths = [...set.keys()];
  const writers = new Map();
  for (const row of rows) {
    const before = paths.map((p) => stamp(join(root, p)));
    console.log(`regen: stage ${row.stage} ${row.name}`);
    const r = await runCommand(root, row.run);
    if (r.status !== 0) throw new Fail(`REGEN_GENERATOR_FAILED ${row.name} (exit ${r.status ?? r.signal ?? r.error?.message})`);
    guard.check();
    paths.forEach((p, i) => {
      if (!written(before[i], stamp(join(root, p)))) return;
      if (!writers.has(p)) writers.set(p, new Set());
      writers.get(p).add(row);
    });
  }
  return writers;
}

function stage(root, paths) {
  const add = paths.filter((p) => existsSync(join(root, p)) || git(root, "ls-files", "--error-unmatch", "--", p).ok);
  if (!add.length) return;
  const r = git(root, "add", "-A", "--", ...add);
  if (!r.ok) throw new Fail(`REGEN_GIT_FAILED: git add\n${r.err}`);
  console.log(`regen: staged ${add.length} generated file(s)`);
}

/** The index entries of `paths` (`git ls-files -s` lines, unmerged stages included). */
function indexEntries(root, paths) {
  const r = git(root, "ls-files", "-s", "-z", "--", ...paths);
  if (!r.ok) throw new Fail(`REGEN_GIT_FAILED: git ls-files -s\n${r.err}`);
  return { paths, entries: r.out.toString("utf8").split("\0").filter(Boolean) };
}

/** Puts the index entries back: each path is removed (a mode-0 entry), then its old entries return. */
function restoreIndex(root, { paths, entries }) {
  const zero = paths.map((p) => `0 ${"0".repeat(40)} 0\t${p}`);
  const input = [...zero, ...entries].map((l) => `${l}\0`).join("");
  const r = spawnSync("git", ["update-index", "-z", "--index-info"], { cwd: root, input });
  if (r.status !== 0) console.log(`REGEN_GIT_FAILED: git update-index --index-info (the index is not restored)\n${r.stderr}`);
}

/** The operation in progress that is not a merge (rebase, cherry-pick, revert), or null. */
function notAMerge(root) {
  if (has(root, "MERGE_HEAD")) return null;
  const gitPath = (p) => {
    const r = git(root, "rev-parse", "--git-path", p);
    return r.ok && existsSync(resolve(root, r.out.toString("utf8").trim()));
  };
  if (has(root, "REBASE_HEAD") || gitPath("rebase-merge") || gitPath("rebase-apply")) return "rebase";
  if (has(root, "CHERRY_PICK_HEAD")) return "cherry-pick";
  if (has(root, "REVERT_HEAD")) return "revert";
  return null;
}

/** The required files no row wrote that a declaring row's check mode confirms (exit 0: no drift). */
async function confirmedByCheck(root, set, paths, guard) {
  const verdicts = new Map();
  const ok = new Set();
  for (const p of paths) {
    for (const row of set.get(p).rows) {
      if (!row.check) continue;
      if (!verdicts.has(row)) {
        console.log(`regen: check ${row.name} (its output equals the bootstrap)`);
        const r = await runCommand(root, row.check);
        guard.check();
        verdicts.set(row, r.status === 0);
      }
      if (verdicts.get(row)) ok.add(p);
    }
  }
  return ok;
}

/** Lets a signal that arrived while synchronous work ran reach its handler, then checks it. */
async function interruptPoint() {
  await new Promise((done) => setImmediate(done));
  checkInterrupted();
}

/** The checks that run before anything is written. */
function refuse(root, opts, allRows, set, unmerged) {
  refuseSymlinks(root, [...set.keys(), ...(opts.lock ? [LOCK_FILE] : [])]);
  const ledgers = [...set].filter(([p, o]) => o.ledger && unmerged.has(p)).map(([p]) => p);
  if (ledgers.length) {
    throw new Fail(ledgers.map((p) => `REGEN_LEDGER_CONFLICT ${p}`).join("\n") + "\nan append-only ledger is unmerged (its merge=union line missing?): merge both sides' lines by hand; regen never takes one side");
  }
  if (!opts.merge) return;
  const handled = (p) => set.has(p) || (opts.lock && p === LOCK_FILE);
  const sources = [...unmerged].filter((p) => !handled(p));
  if (!sources.length) return;
  const skipped = new Set(skippedOutputs(allRows, set));
  throw new Fail(
    `REGEN_SOURCES_UNMERGED: resolve these first (stage 2 compiles them)${sources.includes(LOCK_FILE) ? "; or pass --lock for Cargo.lock" : ""}:\n${sources.map((p) => `  ${p}${skipped.has(p) ? " (output of a skipped generator)" : ""}`).join("\n")}`,
  );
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
  const rows = byStage(allRows.filter((row) => present(root, row)));
  const unmerged = new Set(unmergedPaths(root));
  const op = notAMerge(root);
  if (op && (opts.merge || unmerged.size)) throw new Fail(`REGEN_NOT_A_MERGE ${op}: resolve generated files by hand or redo it as a merge`);
  if (!opts.merge && unmerged.size) {
    throw new Fail(`REGEN_USE_MERGE: a merge is in progress (${[...unmerged].join(", ")}); run \`pnpm regen --merge\` (it refuses until the sources are resolved)`);
  }
  if (opts.merge && !has(root, "MERGE_HEAD")) throw new Fail("REGEN_NO_MERGE: --merge regenerates inside a merge in progress, and there is none (no MERGE_HEAD); run `pnpm regen`");
  refuseUnmergedCode(rows, unmerged);
  const set = inventory(root, rows);
  refuse(root, opts, allRows, set, unmerged);
  const plan = bootstrapPlan(root, set, unmerged);
  const dirtyGenerated = new Set();
  if (opts.merge) refuseDirty(root, set, plan, dirtyGenerated);
  const seed = opts.lock && unmerged.has(LOCK_FILE) ? integrationStage(root) : null;
  const before = snapshot(root, set.keys());
  const untrap = trapSignals();
  let guard = null;
  let index = null;
  try {
    const resolved = opts.lock ? await lockStage(root, lock, unmerged, seed) : null;
    guard = lockGuard(root, resolved);
    bootstrap(root, plan);
    const writers = [await pass(root, rows, set, guard)];
    const first = snapshot(root, set.keys());
    console.log("regen: stage 4 fixpoint");
    writers.push(await pass(root, rows, set, guard));
    const final = snapshot(root, set.keys());
    const changed = [...final].filter(([p, t]) => !sameBytes(first.get(p), t)).map(([p]) => p);
    if (changed.length) {
      throw new Fail(changed.map((p) => `REGEN_NOT_A_FIXPOINT ${p}`).join("\n") + "\na second run changed these: a generator reads a file generated after it (an exporter read a mirror?)");
    }
    const required = new Set([...plan.map(([p]) => p), ...[...unmerged].filter((p) => set.has(p)), ...dirtyGenerated]);
    const boot = new Map(plan.map(([p, text]) => [p, Buffer.from(text)]));
    const wrote = (p) => [...set.get(p).rows].some((row) => writers.some((w) => w.get(p)?.has(row)));
    const unwritten = [...required].filter((p) => !wrote(p) && sameBytes(final.get(p), boot.get(p) ?? before.get(p)));
    const confirmed = await confirmedByCheck(root, set, unwritten, guard);
    const stale = unwritten.filter((p) => !confirmed.has(p)).sort();
    if (stale.length) {
      throw new Fail(stale.map((p) => `REGEN_NOT_REGENERATED ${p}`).join("\n") + "\nno row that declares these wrote them, so the bootstrap would stand as the resolution; fix the row's outputs or its generator");
    }
    guard.check();
    await interruptPoint();
    if (opts.merge) {
      const paths = [...set.keys(), ...(resolved ? [LOCK_FILE] : [])];
      index = indexEntries(root, paths);
      stage(root, paths);
      await interruptPoint();
    }
  } catch (e) {
    guard?.restore();
    restore(root, before);
    if (index) restoreIndex(root, index);
    throw e;
  } finally {
    untrap();
  }
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch((e) => {
    console.log(e instanceof Fail ? e.message : `REGEN_FAILED: ${e.stack ?? e}`);
    process.exitCode = e instanceof Fail ? e.code : 1;
  });
}
