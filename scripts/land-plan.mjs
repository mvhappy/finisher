// The land check's plan (scripts/land-check.sh): which crates and packages a range touches, and
// the commands that test them the way .github/workflows/ci.yml does.
//
//   node scripts/land-plan.mjs [--root <dir>] [--base <rev>] [--head <rev>] [--changed <file>] [--json | --steps]
//
// Changed files: `--changed` (or LAND_CHANGED_FILES), else `git diff --name-only base head` (base:
// `--base` or LAND_BASE; head: `--head`, LAND_HEAD, else HEAD). Prints the plan for a person; `--json`
// the whole plan, `--steps` one `<name>\t<bash command>` line per step (what land-check.sh runs).
//
// Selection (pure functions below, tested in land-plan.test.mjs):
// - Rust: a file in a workspace member (the longest manifest-dir prefix) selects it and its
//   transitive reverse dependencies among the members (normal, dev and build edges). The root
//   manifest, Cargo.lock, the toolchain file, `.cargo/` and the test runner select every crate. A
//   file outside the members selects the crates whose sources name its path (`include_str!`, a
//   fixture they read, a `third_party/` tree a build script compiles; a crate patched from
//   `third_party/` selects its dependents); from a test file only that crate, from anything else
//   its dependents too. A `third_party/` change nobody names selects every crate and package.
//   docs/, scripts/ and the rest select nothing unless something names them.
// - TypeScript: a file in a pnpm package selects it and its dependents; the root package.json,
//   lockfile, workspace file, vitest config and root tsconfig select every package; a crate file
//   a package's sources name selects that package. Rust → TS: the crates whose builds the tests
//   load or run (RUST_TO_TS). TS → Rust: a change to finisherd or a package it builds on selects
//   `fin`, whose online tests start that finisherd from source.
// - Lines: the selected default members as one `cargo test --release` (all of them: no `-p`), then
//   CI's separate lines for the crates whose features must not unify (SEPARATE_LINES); the
//   cross-host harness stays out, as in CI. fin-wasm selected (or its build script changed): the
//   browser builds, the Node T0 checks and the preview tests with FIN_REQUIRE_WASM=1. A change
//   under scripts/ or .github/ (or a root package file) runs the gates' own tests too.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

export const RUST_GLOBAL_FILES = new Set(["Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", "scripts/tmpfs-test-runner.sh"]);
export const RUST_GLOBAL_DIRS = [".cargo/"];
export const TS_GLOBAL_FILES = new Set(["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", "vitest.config.ts", "tsconfig.base.json", "tsconfig.json", ".node-version", ".npmrc"]);
/** Files whose change rebuilds the browser wasm (besides fin-wasm and its dependencies). */
export const WASM_FILES = new Set(["scripts/build-wasm.mjs", "scripts/build-wasm.test.mjs", "scripts/cache-root.mjs"]);
/** The gates' own tests (`node --test scripts/**`, ci.yml "Gate tests") run when these change: the
 * scripts, and the workflow some of them read. */
export const GATE_TEST_DIRS = ["scripts/", ".github/"];
/** Crates whose builds the TypeScript tests load or run, and the packages whose tests do. */
export const RUST_TO_TS = {
  // The test-hooks addon (packages/fin-node/test/native) with fin-workers and fin-sandbox-exec
  // beside it (copy-workers.mjs); the eval package runs it through FIN_NODE_BINARY_DIR.
  "fin-node": ["@finisher/fin-node", "@finisher/eval"],
  "fin-workers": ["@finisher/fin-node", "@finisher/eval"],
  "fin-sandbox": ["@finisher/fin-node", "@finisher/eval"],
  // Binaries the tests run from the target dir (apps/finisherd/test/support/fresh-bins.ts).
  fin: ["finisherd", "@finisher/eval"],
  "fin-eval": ["finisherd", "@finisher/eval"],
  "fin-agent-fakes": ["finisherd", "@finisher/eval"],
  "fin-wasm": ["@finisher/preview"],
};
/** The package whose source fin's online tests start (with the packages it builds on). */
export const SERVER_PACKAGE = "finisherd";
export const SERVER_CRATE = "fin";
export const WASM_CRATE = "fin-wasm";
/** The plugin tooling, tested as one cargo call (one feature resolution) and two conformance runs. */
export const PLUGIN_CRATES = ["fin-plugin-test", "fin-plugin-cli", "example-rust-tools", "fin-plugin-sdk"];
export const PLUGIN_TS_DIR = "examples/plugins/ts-tools/";
export const PLUGIN_TS_PACKAGE = "@finisher/plugin-sdk";
/** CI's own lines for crates whose `test-hooks`/`testing` must not unify into the default members' build. */
export const SEPARATE_LINES = {
  "fin-node": "cargo test --release -p fin-node --features test-hooks --test render_facts",
  "fin-fetch": "cargo test --release -p fin-fetch",
  "fin-registry": "cargo test --release -p fin-registry --features test-hooks --lib atomic::",
  "fin-codecs": "cargo test --release -p fin-codecs --features testing -- --nocapture",
};
/** Members CI builds but never tests (`cargo build --release -p fin-store-xhost`). */
export const UNTESTED = new Set(["fin-store-xhost"]);
/** What the real-font and server tests read (ci.yml "Rust tests"); the cache path is the runner's. */
export const RUST_ENV = 'FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1';

const under = (file, dir) => dir === "" || file === dir || file.startsWith(dir.endsWith("/") ? dir : `${dir}/`);

/** The entry of `dirs` (objects with `dir`) that contains `file` with the longest dir, or undefined. */
export function owner(file, entries) {
  let best;
  for (const e of entries) if (under(file, e.dir) && (best === undefined || e.dir.length > best.dir.length)) best = e;
  return best;
}

/** `start` plus everything that reaches it over `deps` (name → names it depends on). */
export function dependents(start, deps) {
  const rev = new Map();
  for (const [name, ds] of deps) for (const d of ds) rev.set(d, [...(rev.get(d) ?? []), name]);
  const seen = new Set(start);
  const stack = [...start];
  while (stack.length) for (const up of rev.get(stack.pop()) ?? []) if (!seen.has(up)) seen.add(up), stack.push(up);
  return seen;
}

/** Workspace members from `cargo metadata --no-deps`: [{name, dir (repo-relative), deps, isDefault}]. */
export function cratesOf(meta) {
  const root = meta.workspace_root;
  const members = new Set(meta.workspace_members);
  const defaults = new Set(meta.workspace_default_members ?? meta.workspace_members);
  const pkgs = meta.packages.filter((p) => members.has(p.id));
  const names = new Set(pkgs.map((p) => p.name));
  return pkgs.map((p) => ({
    name: p.name,
    dir: relative(root, p.manifest_path.replace(/[\\/]Cargo\.toml$/, "")).split("\\").join("/"),
    // Every edge kind; a registry dependency patched from the tree is named by `patched`.
    deps: [...new Set(p.dependencies.map((d) => d.name).filter((n) => names.has(n) && n !== p.name))],
    registryDeps: p.dependencies.filter((d) => !d.path).map((d) => d.name),
    isDefault: defaults.has(p.id),
  }));
}

/**
 * The selection for `changed` files. `crates`: cratesOf(); `packages`: [{name, dir, deps}];
 * `refs`: [{path, owner: {kind: "crate"|"package", name}, propagate}] (paths a crate's or package's
 * sources name); `patched`: {crate name → third_party dir} ([patch] entries of the root manifest);
 * `submodules`: the submodule paths (.gitmodules).
 */
export function select({ changed, crates, packages, refs = [], patched = {}, submodules = [] }) {
  const crateDeps = new Map(crates.map((c) => [c.name, c.deps]));
  const pkgDeps = new Map(packages.map((p) => [p.name, p.deps]));
  const rust = new Set(); // closed over reverse dependencies below
  const rustOnly = new Set(); // a test of this crate reads the file: no dependents
  const ts = new Set();
  const tsOnly = new Set(); // a package's sources read the crate file: not its dependents
  const why = [];
  const namedBy = new Map(); // "crate x" → the first changed file its sources name
  let wasm = false;
  let plugins = false;
  let gateTests = false;
  let allRust = false;
  let allTs = false;
  for (const f of changed) {
    if (RUST_GLOBAL_FILES.has(f) || RUST_GLOBAL_DIRS.some((d) => under(f, d))) {
      allRust = true;
      why.push(`${f}: every crate`);
    }
    if (TS_GLOBAL_FILES.has(f)) {
      allTs = true;
      why.push(`${f}: every package`);
    }
    if (WASM_FILES.has(f)) wasm = true;
    if (GATE_TEST_DIRS.some((d) => under(f, d)) || TS_GLOBAL_FILES.has(f)) gateTests = true;
    if (under(f, PLUGIN_TS_DIR)) {
      plugins = true;
      ts.add(PLUGIN_TS_PACKAGE);
    }
    const c = owner(f, crates);
    if (c) rust.add(c.name);
    const p = owner(f, packages);
    if (p) ts.add(p.name);
    let named = false;
    for (const r of refs) {
      if (!under(f, r.path)) continue;
      if (r.owner.kind === "crate" && r.owner.name === c?.name) continue;
      if (r.owner.kind === "package" && r.owner.name === p?.name) continue;
      named = true;
      const key = `${r.owner.kind} ${r.owner.name}`;
      if (!namedBy.has(key)) namedBy.set(key, `${f} (it names ${r.path}${r.propagate ? ", compiled in" : ""})`);
      if (r.owner.kind === "package") tsOnly.add(r.owner.name);
      else (r.propagate ? rust : rustOnly).add(r.owner.name);
    }
    for (const [crate, dir] of Object.entries(patched)) {
      if (!under(f, dir)) continue;
      named = true;
      for (const m of crates) if (m.registryDeps.includes(crate)) rust.add(m.name);
    }
    // Vendored sources or a submodule pointer nothing names: every crate and package. A pin file
    // directly in third_party/ that no crate or package names is the gates' (check-model-pins, …).
    if (!c && !p && !named && under(f, "third_party") && (f.split("/").length > 2 || submodules.includes(f))) {
      allRust = allTs = true;
      why.push(`${f}: vendored, and nothing names it: every crate and package`);
    }
  }
  for (const [key, what] of namedBy) why.push(`${key}: ${what}`);
  if (allRust) for (const c of crates) rust.add(c.name);
  if (allTs) for (const p of packages) ts.add(p.name);
  // TS → Rust: fin's online tests start finisherd from source (with what it builds on).
  const serverClosure = closureDown(SERVER_PACKAGE, pkgDeps);
  if ([...ts].some((n) => serverClosure.has(n)) && crateDeps.has(SERVER_CRATE)) rust.add(SERVER_CRATE);
  const rustClosed = dependents(rust, crateDeps);
  for (const n of rustOnly) rustClosed.add(n);
  // Rust → TS.
  for (const n of rustClosed) for (const pkg of RUST_TO_TS[n] ?? []) if (pkgDeps.has(pkg)) ts.add(pkg);
  if (rustClosed.has(WASM_CRATE)) wasm = true;
  if (PLUGIN_CRATES.some((n) => rustClosed.has(n))) plugins = true;
  if (ts.has(PLUGIN_TS_PACKAGE)) plugins = true;
  if (wasm && pkgDeps.has("@finisher/preview")) ts.add("@finisher/preview");
  const tsClosed = dependents(ts, pkgDeps);
  for (const n of tsOnly) tsClosed.add(n);
  return {
    crates: [...rustClosed].filter((n) => crateDeps.has(n)).sort(),
    packages: [...tsClosed].filter((n) => pkgDeps.has(n)).sort(),
    wasm,
    plugins,
    gateTests,
    allCrates: rustClosed.size === crates.length,
    allPackages: tsClosed.size === packages.length,
    why,
  };
}

/** `name` and everything it depends on (transitively). */
function closureDown(name, deps) {
  const seen = new Set();
  const stack = deps.has(name) ? [name] : [];
  while (stack.length) {
    const n = stack.pop();
    if (seen.has(n)) continue;
    seen.add(n);
    stack.push(...(deps.get(n) ?? []));
  }
  return seen;
}

/** The commands for a selection: [{name, run}] in order. `land_*` are land-check.sh's functions.
 * Every cargo test line is CI's plus `--no-fail-fast`: a rejected landing names all its failing
 * tests at once (land-check.sh also runs every step after a failed one). */
export function steps(sel, { crates, packages }) {
  const out = [];
  const add = (name, run) => out.push({ name, run });
  const picked = new Set(sel.crates);
  const defaults = crates.filter((c) => c.isDefault && !UNTESTED.has(c.name)).map((c) => c.name);
  const defaultPicked = defaults.filter((n) => picked.has(n));
  const tsTests = sel.packages.length > 0;
  add("golden-schema", "node scripts/check-golden-schema.mjs");
  if (sel.gateTests) add("gate tests", "pnpm test:gates");
  add("gates", "pnpm gates");
  // fin's online tests start finisherd on packages/fin-node's production addon (crates/fin/tests/support/mod.rs).
  if (picked.has(SERVER_CRATE)) add("fin-node build", "pnpm --filter @finisher/fin-node build");
  // The test-hooks addon: fin's font, plugin and registry tests and every vitest suite load it.
  if (picked.has(SERVER_CRATE) || tsTests) add("fin-node build:test", "pnpm --filter @finisher/fin-node build:test");
  if (defaultPicked.length > 0) {
    add("font cache", "land_font_cache");
    const sel2 = defaultPicked.length === defaults.length ? "" : ` ${defaultPicked.map((n) => `-p ${n}`).join(" ")}`;
    add("rust tests", `${RUST_ENV} cargo test --release${sel2}`);
  }
  for (const [crate, line] of Object.entries(SEPARATE_LINES)) if (picked.has(crate)) add(`rust ${crate}`, line);
  if (sel.plugins) {
    add("plugin conformance", [
      "node examples/plugins/ts-tools/build.mjs",
      `cargo test --release ${PLUGIN_CRATES.map((n) => `-p ${n}`).join(" ")}`,
      '"$CARGO_TARGET_DIR/release/fin-plugin" test examples/plugins/rust-tools --profile command --exec "$CARGO_TARGET_DIR/release/rust-tools"',
      '"$CARGO_TARGET_DIR/release/fin-plugin" test examples/plugins/ts-tools --profile command',
    ].join(" && "));
  }
  if (sel.wasm) {
    add("wasm build", "land_wasm_bindgen && node scripts/build-wasm.mjs");
    add("wasm checks", "node crates/fin-wasm/tests/node/t0.mjs && FIN_REQUIRE_WASM=1 node --test scripts/build-wasm.test.mjs");
  }
  if (tsTests) {
    if (sel.packages.includes(SERVER_PACKAGE)) add("codex pin", "pnpm codex:pin --check");
    const dirs = sel.allPackages ? "" : ` ${packages.filter((p) => sel.packages.includes(p.name)).map((p) => p.dir).join(" ")}`;
    const wasmEnv = sel.wasm ? "FIN_REQUIRE_WASM=1 " : "";
    add("vitest", `${wasmEnv}FIN_REQUIRE_SERVER=1 pnpm exec vitest run --passWithNoTests${dirs}`);
  }
  return out.map((s) => ({ ...s, run: s.run.replaceAll("cargo test --release", "cargo test --no-fail-fast --release") }));
}

/** The whole plan for `changed`. */
export function plan(input) {
  const sel = select(input);
  return { ...sel, steps: steps(sel, input) };
}

// ------------------------------------------------------------------------------------- I/O ---

/** pnpm packages from pnpm-workspace.yaml's `packages:` globs (`dir/*` or a plain dir). */
export function pnpmPackages(root) {
  const yaml = readFileSync(join(root, "pnpm-workspace.yaml"), "utf8");
  const globs = [...yaml.matchAll(/^\s*-\s*["']?([^"'\s]+)["']?\s*$/gm)].map((m) => m[1]);
  const dirs = [];
  for (const g of globs) {
    if (g.endsWith("/*")) {
      const base = g.slice(0, -2);
      if (!existsSync(join(root, base))) continue;
      for (const d of readdirSync(join(root, base)).sort()) if (existsSync(join(root, base, d, "package.json"))) dirs.push(`${base}/${d}`);
    } else if (existsSync(join(root, g, "package.json"))) dirs.push(g);
  }
  const pkgs = dirs.map((dir) => ({ dir, json: JSON.parse(readFileSync(join(root, dir, "package.json"), "utf8")) }));
  const names = new Set(pkgs.map((p) => p.json.name));
  return pkgs.map(({ dir, json }) => {
    const all = { ...json.dependencies, ...json.devDependencies, ...json.peerDependencies, ...json.optionalDependencies };
    return { name: json.name, dir, deps: Object.keys(all).filter((n) => names.has(n) && n !== json.name) };
  });
}

/** `[patch.*]` entries of the root manifest whose path is in the tree: {crate → dir}. */
export function patchedCrates(manifest) {
  const out = {};
  let inPatch = false;
  for (const line of manifest.split("\n")) {
    const h = /^\s*\[([^\]]+)\]/.exec(line);
    if (h) inPatch = h[1].startsWith("patch.");
    const m = inPatch && /^\s*([A-Za-z0-9_-]+)\s*=\s*\{[^}]*\bpath\s*=\s*"([^"]+)"/.exec(line);
    if (m) out[m[1]] = m[2].replace(/\/$/, "");
  }
  return out;
}

const REF_TOP = "apps|packages|crates|third_party|vendor|evals|resources|testdata";
// A repo-relative path (`packages/contracts/limits.json`) or one reached through `../`
// (`../../tests/fixtures/auth`); `tests/` and `examples/` only through `../` (crates have their own).
const REF = new RegExp(`(?:^|[\\s"'\`(=,])(?:\\.\\./)*((?:${REF_TOP})/[\\w.@-]+(?:/[\\w.@-]+)*)|(?:\\.\\./)+((?:tests|examples)/[\\w.@-]+(?:/[\\w.@-]+)*)`, "g");
const COMMENT = /^\s*(?:\/\/|\/\*|\*|#)/;

/** The paths a source line names (`REF`), comments skipped. */
export function refsInLine(line) {
  if (COMMENT.test(line)) return [];
  const out = [];
  for (const m of line.matchAll(REF)) out.push((m[1] ?? m[2]).replace(/[.]+$/, ""));
  return out;
}

/** Whether a reference compiles the file into its crate (`include_str!` and kin, or a build
 * script's input): then the crate's dependents are selected too. Any other reference is a test
 * reading the file at run time (a fixture, a literal checked against TypeScript), which selects
 * only its own crate or package. */
export const compiledIn = (file, line) =>
  /(^|\/)build\.rs$/.test(file) || (!isTestFile(file) && /\binclude(?:_str|_bytes)?!\s*\(/.test(line));
/** An integration test, bench or `*_tests.rs` module: what it includes compiles into the test only. */
export const isTestFile = (path) => /(^|\/)(tests|benches)\//.test(path) || /(_tests|\/tests)\.rs$/.test(path);

/** The references of every tracked crate and package source, from `git grep` in `root`. */
export function scanRefs(root, crates, packages) {
  const owners = [...crates.map((c) => ({ kind: "crate", name: c.name, dir: c.dir })), ...packages.map((p) => ({ kind: "package", name: p.name, dir: p.dir }))];
  const r = spawnSync("git", ["grep", "-I", "-n", "-E", `(${REF_TOP}|tests|examples)/`, "--", ...owners.map((o) => o.dir), ":!*.md", ":!**/generated/**"], {
    cwd: root, encoding: "utf8", maxBuffer: 1 << 30,
  });
  if (r.status !== 0 && r.status !== 1) throw new Error(`git grep failed: ${r.stderr}`);
  const seen = new Set();
  const refs = [];
  for (const line of r.stdout.split("\n")) {
    const m = /^([^:]+):\d+:(.*)$/.exec(line);
    if (!m) continue;
    const o = owner(m[1], owners);
    if (!o) continue;
    for (const path of refsInLine(m[2])) {
      const propagate = o.kind === "crate" && compiledIn(m[1], m[2]);
      const key = `${o.kind}\0${o.name}\0${path}\0${propagate}`;
      // Its own files, or another crate's or package's whole directory (a generator's output
      // dir, a prose mention): no reference to a file.
      if (seen.has(key) || under(path, o.dir) || owners.some((x) => x.dir === path)) continue;
      seen.add(key);
      refs.push({ path, owner: { kind: o.kind, name: o.name }, propagate });
    }
  }
  return refs;
}

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")} failed: ${(r.stderr ?? "").trim()}`);
  return r.stdout;
}

function arg(argv, name) {
  const i = argv.indexOf(name);
  return i === -1 ? undefined : argv[i + 1];
}

/** Reads the tree at `root` and returns the plan's input and plan. */
export function load(root, { base, head = "HEAD", changedFile } = {}) {
  let changed;
  if (changedFile) changed = readFileSync(changedFile, "utf8").split("\n").filter(Boolean);
  else if (base) changed = git(root, ["diff", "--name-only", base, head]).split("\n").filter(Boolean);
  else throw new Error("land-plan: give --base <rev> or --changed <file> (or LAND_BASE / LAND_CHANGED_FILES)");
  const m = spawnSync("cargo", ["metadata", "-q", "--format-version", "1", "--no-deps", "--offline"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 });
  if (m.status !== 0) throw new Error(`cargo metadata failed: ${m.stderr}`);
  const crates = cratesOf(JSON.parse(m.stdout));
  const packages = pnpmPackages(root);
  const gm = join(root, ".gitmodules");
  const submodules = existsSync(gm) ? [...readFileSync(gm, "utf8").matchAll(/^\s*path\s*=\s*(\S+)/gm)].map((x) => x[1]) : [];
  const patched = patchedCrates(readFileSync(join(root, "Cargo.toml"), "utf8"));
  const input = { changed, crates, packages, refs: scanRefs(root, crates, packages), patched, submodules };
  return { input, plan: plan(input) };
}

/** A person's view of the plan. */
export function describe(p, changedCount) {
  const list = (xs, all) => (all ? `all (${xs.length})` : xs.length ? xs.join(" ") : "none");
  const lines = [
    `land-plan: ${changedCount} changed file(s)`,
    ...p.why.map((w) => `  ${w}`),
    `  crates:   ${list(p.crates, p.allCrates)}`,
    `  packages: ${list(p.packages, p.allPackages)}`,
    `  wasm: ${p.wasm ? "yes" : "no"}, plugin tooling: ${p.plugins ? "yes" : "no"}`,
    "  steps:",
    ...p.steps.map((s) => `    ${s.name}: ${s.run}`),
  ];
  return lines.join("\n");
}

function main(argv = process.argv) {
  const root = arg(argv, "--root") ?? process.cwd();
  const { input, plan: p } = load(root, {
    base: arg(argv, "--base") ?? process.env.LAND_BASE,
    head: arg(argv, "--head") ?? process.env.LAND_HEAD ?? "HEAD",
    changedFile: arg(argv, "--changed") ?? process.env.LAND_CHANGED_FILES,
  });
  if (argv.includes("--json")) console.log(JSON.stringify(p, null, 2));
  else if (argv.includes("--steps")) for (const s of p.steps) console.log(`${s.name}\t${s.run}`);
  else console.log(describe(p, input.changed.length));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (e) {
    console.error(e.message);
    process.exitCode = 2;
  }
}
