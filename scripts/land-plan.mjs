// The land check's plan (scripts/land-check.sh): which crates and packages a range touches, and
// the commands that test them the way .github/workflows/ci.yml does.
//
//   node scripts/land-plan.mjs [--root <dir>] [--base <rev>] [--head <rev>] [--changed <file>] [--json | --steps | --class]
//
// Changed files: `--changed` (or LAND_CHANGED_FILES) together with `git diff --name-only --no-renames
// base head` (base: `--base` or LAND_BASE; head: `--head`, LAND_HEAD, else HEAD), so a rename names
// its old path too. Prints the plan for a person; `--json` the whole plan (it runs nothing: with the
// selected `crates`, `packages`, their `packageDirs` and the `vitestDirs` the vitest step runs, "."
// for the whole suite; land-runner computes each entry's own plan with it); `--steps` one
// `<name>\t<group or ->\t<bash command>\t<rerun command or ->` line per step (land-check.sh runs a run of steps that
// share a group at the same time); `--class` `docs` or `code` (isDocs below).
//
// Selection (pure functions below, tested in land-plan.test.mjs), computed to a fixpoint:
// - Rust: a file in a workspace member (the longest manifest-dir prefix) selects it and its
//   transitive reverse dependencies among the members over normal and build edges, plus the
//   members that dev-depend on any of them (their tests, not their dependents). The root
//   manifest, Cargo.lock, the toolchain file, `.cargo/` and the test runner select every crate. A
//   file the sources of a crate or package name (scripts/land-refs.mjs) selects that crate or
//   package; compiled in (`include_str!`, a build script's input), its dependents too. A crate
//   patched from `third_party/` selects its dependents; vendored sources nothing names select
//   every crate and package. docs/ and the rest select nothing unless something names them.
// - TypeScript: a file in a pnpm package selects it and its dependents; the root package.json,
//   lockfile, workspace file, vitest config and root tsconfig select every package.
// - Client: the packages the client vitest projects test (CLIENT_TEST_DIRS) need no build. A range
//   that selects only those plans one vitest step on the two client projects, with no cargo or addon
//   step; with any other package selected the one vitest step runs them too. The client projects'
//   own files (CLIENT_TEST_FILES) select every client package.
// - Between them: the crates whose builds the TypeScript tests load or run select those packages
//   (RUST_TO_TS); finisherd or a package it builds on selects `fin`, whose online tests start
//   that finisherd from source on the fin-node addon. @finisher/preview selected (or fin-wasm, or
//   its build script) builds the browser wasm, which its tests load.
// - Lines: the default members are built once as CI builds them (`cargo test --release --no-run`,
//   one feature resolution, so a subset never rebuilds dependencies with other features) and only
//   the selected crates' test binaries run (scripts/land-rust-tests.mjs), while vitest runs beside
//   them; then the doc tests, CI's separate lines (SEPARATE_LINES) and the plugin tooling. Clippy
//   runs CI's lines when a Rust source changed (cached for the crates it did not touch). CI_STEPS places every step
//   of ci.yml's `ci` job: planned here, setup, or skipped with the reason.
// - Client gates (preview.yml's client-gates job, arch D49, #317; scripts/land-client-gates.mjs): on
//   when anything that reaches the server, the client or the wire is selected (CLIENT_GATE_CRATES,
//   CLIENT_GATE_PACKAGES, closed over their dependencies as above, so a fin-core or contracts change
//   counts) or a file the run reads changes (CLIENT_GATE_FILES). They select @finisher/preview (its
//   wasm build) and fin-node's production build, and run in the tests group; their tools are
//   land-check.sh's setup.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { scanRefs } from "./land-refs.mjs";

export const RUST_GLOBAL_FILES = new Set(["Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", "scripts/tmpfs-test-runner.sh"]);
export const RUST_GLOBAL_DIRS = [".cargo/"];
export const TS_GLOBAL_FILES = new Set(["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", "vitest.config.ts", "tsconfig.base.json", "tsconfig.json", ".node-version", ".npmrc"]);
/** Files whose change rebuilds the browser wasm (besides fin-wasm and its dependencies). */
export const WASM_FILES = new Set(["scripts/build-wasm.mjs", "scripts/build-wasm.test.mjs", "scripts/cache-root.mjs"]);
/** The gates' own tests (`node --test scripts/**`, ci.yml "Gate tests") run when these change. */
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
export const WASM_PACKAGE = "@finisher/preview";
/** Crates on the client path: the server (`fin` serves `fin look`), its addon and workers, the browser wasm, the fixture writer. */
export const CLIENT_GATE_CRATES = ["fin", "fin-node", "fin-workers", "fin-sandbox", "fin-wasm", "fin-codecs"];
/** Packages on it: the daemon, the client and the addon's package (contracts and core-types reach them as dependencies). */
export const CLIENT_GATE_PACKAGES = ["finisherd", "@finisher/preview", "@finisher/fin-node"];
/**
 * The client gates' group: the tests group, beside the Rust tests and vitest (owner, #317: not a
 * serial step). Its cargo work has its own target dir and core share (land-client-gates.mjs), the
 * skew builds come from a cache keyed by the pins, and it is never rerun.
 */
export const CLIENT_GATES_GROUP = "tests";
/**
 * Files the client gates read that no package or crate owns: the pins, the workflow they mirror,
 * the land check's own wiring of them, and every script the run starts with all it imports
 * (land-plan.test.mjs walks the imports, so the list cannot fall behind them).
 */
export const CLIENT_GATE_FILES = new Set([
  "third_party/skew-client.json", "third_party/preview-tools.json", ".github/workflows/preview.yml", "THIRD_PARTY_NOTICES.md", "scripts/land-check.sh",
  // build-skew-next.mjs stamps the addon it builds with fin-node's source stamp (#1103).
  "packages/fin-node/scripts/sources-stamp.mjs", "packages/fin-node/scripts/addon-copy.mjs", "packages/fin-node/source-stamp.js",
  ...["land-plan", "land-refs", "land-client-gates", "check-client-gates", "build-skew-client", "build-skew-next", "check-skew-pin", "fetch-electron-ffmpeg",
    "land-skew-cache", "build-preview", "check-vendored-notices", "build-wasm", "cache-root", "run-pnpm", "walk"].map((n) => `scripts/${n}.mjs`),
]);
/** The scripts the client gates start (land-client-gates.mjs and what it runs). */
export const CLIENT_GATE_ENTRIES = ["land-client-gates", "check-client-gates", "build-skew-client", "build-skew-next", "fetch-electron-ffmpeg", "build-preview", "build-wasm"].map((n) => `scripts/${n}.mjs`);
/**
 * The packages the client vitest projects test (client.vitest.config.ts's CLIENT_ROOTS): their tests
 * start no server and load no cargo-built binary, so a range that selects only these builds nothing.
 */
export const CLIENT_TEST_DIRS = ["packages/ui", "packages/i18n", "packages/client-core", "apps/client", "apps/desktop"];
export const CLIENT_PROJECTS = ["client", "client-dom"];
/** The client projects' own files: a change runs every client package's tests (and the gate tests that prove the settings). */
export const CLIENT_TEST_FILES = new Set(["client.vitest.config.ts", "scripts/client-test/dom-setup.ts"]);
/** The plugin tooling, tested as one cargo call (one feature resolution) and two conformance runs. */
export const PLUGIN_CRATES = ["fin-plugin-test", "fin-plugin-cli", "example-rust-tools", "fin-plugin-sdk"];
export const PLUGIN_TS_DIR = "examples/plugins/ts-tools/";
export const PLUGIN_CONTENT_DIR = "examples/plugins/agent-content/";
export const PLUGIN_TS_PACKAGE = "@finisher/plugin-sdk";
/** CI's own lines for crates whose `test-hooks`/`testing` must not unify into the default members' build. */
export const SEPARATE_LINES = {
  "fin-node": "cargo test --release -p fin-node --features test-hooks --test render_facts",
  "fin-fetch": "cargo test --release -p fin-fetch",
  "fin-registry": "cargo test --release -p fin-registry --features test-hooks --lib atomic::",
  "fin-codecs": "cargo test --release -p fin-codecs --features testing -- --nocapture",
};
/** CI's clippy lines: the workspace ones whenever a crate is selected, a crate's own when it is. */
export const CLIPPY_LINES = ["cargo clippy --workspace --all-targets -- -D warnings", "cargo clippy -- -D warnings"];
export const CLIPPY_HOOK_LINES = {
  "fin-node": "cargo clippy -p fin-node --all-targets --features test-hooks -- -D warnings",
  "fin-jobhost": "cargo clippy -p fin-jobhost --all-targets --features test-hooks -- -D warnings",
  "fin-workers": "cargo clippy -p fin-workers --all-targets --features test-hooks -- -D warnings",
};
/** The land check's vitest run (land-vitest.mjs): vitest with a JSON report and its output kept for the rerun. */
export const VITEST_RUN = 'node scripts/land-vitest.mjs run "$LAND_VITEST_JSON" --passWithNoTests';
/** Members CI builds but never tests (`cargo build --release -p fin-store-xhost`). */
export const UNTESTED = new Set(["fin-store-xhost"]);
/** What the real-font and server tests read (ci.yml "Rust tests"); the cache path is the runner's. */
export const RUST_ENV = 'FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1';
/** Every step of ci.yml's `ci` job (its name up to " ("), and where the land check has it. */
export const CI_STEPS = {
  "actions/checkout": "setup: the runner's clone; land-check.sh initialises the submodules",
  "actions/setup-node": "setup: the machine's Node",
  "Install pnpm": "setup: the machine's pnpm",
  "Install dependencies": "plan: pnpm install --frozen-lockfile",
  "Install Rust toolchain from rust-toolchain.toml": "setup: rustup reads rust-toolchain.toml",
  "Install cmake and nasm": "setup: installed on the machine",
  "Check cmake": "setup: not Linux",
  "Install nasm": "setup: Windows",
  "Build fin-node": "plan: fin-node build",
  "Release binaries": "skip: a release-artifact check of the shipped binaries, not a test; CI runs it",
  "Build fin-node with test hooks": "plan: fin-node build:test",
  "Restore the warmed font cache": "plan: land_font_cache keeps a cache per catalog",
  "Warm the font cache": "plan: land_font_cache",
  Clippy: "plan: clippy",
  "Rust tests": "plan: rust build + rust tests + doc tests",
  "fin-node's test-hooks native tests": "plan: rust fin-node",
  "fin-fetch's tests": "plan: rust fin-fetch",
  "fin-registry's test hooks": "plan: rust fin-registry",
  "Plugin conformance": "plan: plugin conformance",
  "Codec conformance": "skip: a subset of the plugin conformance line (fin-plugin-test's tests), named in CI only for its log",
  "Codecs and platform codecs": "plan: rust fin-codecs",
  "Audio codecs": "skip: a subset of the fin-codecs line, named in CI only for its log",
  "Encode golden of this machine class": "skip: informational, asserts nothing without FIN_ENCODE_GOLDEN=1",
  "Install wasmtime": "skip: with the wasm32-wasip1 runs",
  "Eval, text and audio": "skip: wasm32-wasip1 determinism needs wasmtime; CI runs it",
  "Preview wasm builds and their checks": "plan: wasm build + wasm checks + vitest with FIN_REQUIRE_WASM=1",
  "Cross-host harness builds": "skip: a build of a member no test runs; CI builds it",
  "Restore the pinned Codex download": "skip: the pinned Codex is a dev/CI tool (#874): no landing fetches it",
  "Fetch the pinned Codex": "skip: a dev/CI tool (pnpm codex:pin, #874); CI checks the schema snapshot and runs the real-binary tests",
  "TypeScript tests": "plan: vitest",
  "Gate tests": "plan: gate tests",
  "End-to-end": "skip: pnpm e2e builds and drives whole servers (minutes per scenario); CI runs it",
  "cros-codecs trim is reproducible": "skip: downloads the pinned crates.io tarball; CI runs it",
  "wgpu-hal copy's MANIFEST equals the pinned tarball's hashes": "skip: downloads the pinned crates.io tarball; CI runs it",
  "Sandbox IOKit denials": "skip: a macOS runner diagnostic (#228); it tests nothing",
  "Install cargo-deny": "setup: installed on the machine",
  Gates: "plan: gates",
};

/** What clippy reads: Rust sources, Cargo manifests, clippy config. */
export const lintInput = (f) => /\.rs$/.test(f) || /(^|\/)Cargo\.toml$/.test(f) || /(^|\/)\.?clippy\.toml$/.test(f);

const under = (file, dir) => dir === "" || file === dir || file.startsWith(dir.endsWith("/") ? dir : `${dir}/`);

/** The entry of `entries` (objects with `dir`) that contains `file` with the longest dir, or undefined. */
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

/** Workspace members from `cargo metadata --no-deps`: [{name, dir (repo-relative), deps, devDeps, registryDeps, isDefault}]. */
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
    // Normal and build edges carry a change on to the dependent's dependents; a dev edge reaches only
    // the dependent's own tests (devDeps: the members it depends on through dev edges alone).
    deps: [...new Set(p.dependencies.filter((d) => d.kind !== "dev").map((d) => d.name).filter((n) => names.has(n) && n !== p.name))],
    devDeps: [...new Set(p.dependencies.filter((d) => d.kind === "dev").map((d) => d.name))].filter(
      (n) => names.has(n) && n !== p.name && !p.dependencies.some((d) => d.name === n && d.kind !== "dev"),
    ),
    registryDeps: p.dependencies.filter((d) => !d.path).map((d) => d.name),
    isDefault: defaults.has(p.id),
  }));
}

/**
 * The selection for `changed` files. `crates`: cratesOf(); `packages`: [{name, dir, deps}];
 * `refs`: [{path, owner: {kind: "crate"|"package", name}, propagate}] (land-refs.mjs);
 * `patched`: {crate name → third_party dir}; `submodules`: the submodule paths (.gitmodules).
 */
export function select({ changed, crates, packages, refs = [], patched = {}, submodules = [] }) {
  const crateDeps = new Map(crates.map((c) => [c.name, c.deps]));
  const pkgDeps = new Map(packages.map((p) => [p.name, p.deps]));
  const rust = new Set(); // closed over reverse dependencies
  const rustOnly = new Set(); // a test of this crate reads the file: no dependents
  const ts = new Set();
  const tsOnly = new Set(); // a package's sources read the file: not its dependents
  const why = [];
  const namedBy = new Map(); // "crate x" → the first changed file its sources name
  // rustChanged: a Rust source, a Cargo manifest or a clippy config changed (or a global trigger),
  // not only a crate's test data or a file elsewhere its tests read: clippy reads nothing else.
  const flags = { wasm: false, plugins: false, gateTests: false, rustChanged: false, clientGates: false };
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
    if (CLIENT_TEST_FILES.has(f)) {
      for (const pkg of packages) if (CLIENT_TEST_DIRS.includes(pkg.dir)) ts.add(pkg.name);
      why.push(`${f}: every client package`);
    }
    if (WASM_FILES.has(f)) flags.wasm = true;
    if (CLIENT_GATE_FILES.has(f)) flags.clientGates = true;
    if (GATE_TEST_DIRS.some((d) => under(f, d)) || TS_GLOBAL_FILES.has(f) || CLIENT_TEST_FILES.has(f)) flags.gateTests = true;
    if (under(f, PLUGIN_TS_DIR)) {
      flags.plugins = true;
      ts.add(PLUGIN_TS_PACKAGE);
    }
    if (under(f, PLUGIN_CONTENT_DIR)) flags.plugins = true;
    const c = owner(f, crates);
    if (c) rust.add(c.name);
    if (c && lintInput(f)) flags.rustChanged = true;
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
      if (lintInput(f)) flags.rustChanged = true;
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
  if (allRust) {
    flags.rustChanged = true;
    for (const c of crates) rust.add(c.name);
  }
  if (allTs) for (const p of packages) ts.add(p.name);
  // The edges between the two sides feed each other (fin-node → @finisher/fin-node → finisherd
  // → fin): iterate to a fixpoint.
  const serverClosure = closureDown(SERVER_PACKAGE, pkgDeps);
  let rustClosed;
  let tsClosed;
  for (let size = -1; ; ) {
    rustClosed = dependents(rust, crateDeps);
    // A dev-only dependent tests against the changed crate, but its own dependents never see it.
    for (const c of crates) if ((c.devDeps ?? []).some((d) => rustClosed.has(d))) rustClosed.add(c.name);
    for (const n of rustOnly) rustClosed.add(n);
    for (const n of rustClosed) for (const pkg of RUST_TO_TS[n] ?? []) if (pkgDeps.has(pkg)) ts.add(pkg);
    if (rustClosed.has(WASM_CRATE)) flags.wasm = true;
    if (flags.wasm && pkgDeps.has(WASM_PACKAGE)) ts.add(WASM_PACKAGE);
    const tsDeps = dependents(ts, pkgDeps);
    if ([...tsDeps].some((n) => serverClosure.has(n)) && crateDeps.has(SERVER_CRATE)) rust.add(SERVER_CRATE);
    tsClosed = new Set([...tsDeps, ...tsOnly]);
    // The preview tests load the browser build (ignored files survive between landings).
    if (tsClosed.has(WASM_PACKAGE)) flags.wasm = true;
    // The client gates run the client on its wasm build: they select the client package.
    if (CLIENT_GATE_CRATES.some((n) => rustClosed.has(n)) || CLIENT_GATE_PACKAGES.some((n) => tsClosed.has(n))) flags.clientGates = true;
    if (flags.clientGates && pkgDeps.has(WASM_PACKAGE)) ts.add(WASM_PACKAGE);
    const now = rust.size + ts.size + rustClosed.size + tsClosed.size + Number(flags.wasm);
    if (now === size) break;
    size = now;
  }
  if (PLUGIN_CRATES.some((n) => rustClosed.has(n)) || ts.has(PLUGIN_TS_PACKAGE)) flags.plugins = true;
  return {
    crates: [...rustClosed].filter((n) => crateDeps.has(n)).sort(),
    packages: [...tsClosed].filter((n) => pkgDeps.has(n)).sort(),
    ...flags,
    allCrates: rustClosed.size === crates.length,
    allPackages: tsClosed.size === packages.length,
    why,
  };
}

/**
 * The commands for a selection: [{name, group, run}] in order (`group`: steps run at the same time).
 * `land_*` are land-check.sh's functions. Every cargo test line is CI's plus `--no-fail-fast`, so a
 * rejected landing names all its failing tests at once (land-check.sh also runs every step after
 * a failed one).
 */
/**
 * The gate wiring: a change to one of these runs the full scope even in the presubmit check, since
 * the narrowed gates would not exercise what it changes (a cargo target in gates.mjs, the plan itself).
 */
export const GATE_WIRING = [
  "package.json", "deny.toml",
  "scripts/gates.mjs", "scripts/gate-runner.mjs", "scripts/check-clippy-config.mjs",
  "scripts/land-plan.mjs", "scripts/land-refs.mjs", "scripts/land-check.sh", "scripts/land-presubmit.sh",
  "scripts/land-presubmit-check.sh", "scripts/land-target-root.sh", "scripts/land-rust-tests.mjs", "scripts/land-vitest.mjs",
];
/** Whether a changed file feeds the typecheck though no package selects it: a declaration file, or an
 * .mjs with a sibling .d.mts (`typed`, from load(): the changed .mjs files that have one). */
const typeInput = (changed, typed = []) => typed.length > 0 || changed.some((f) => /\.d\.[mc]?ts$/.test(f));

export function steps(sel, { crates, packages, changed = [], typed = [] }, { scope: asked = "full" } = {}) {
  // The presubmit's diff scope, unless the range changes the gate wiring itself.
  const scope = asked === "diff" && !changed.some((f) => GATE_WIRING.includes(f)) ? "diff" : "full";
  const out = [];
  const add = (name, run, group = "", rerun = "") => out.push({ name, group, run, rerun });
  const picked = new Set(sel.crates);
  const defaults = crates.filter((c) => c.isDefault && !UNTESTED.has(c.name)).map((c) => c.name);
  const defaultPicked = defaults.filter((n) => picked.has(n));
  // The tests that load the cargo-built addon and binaries: of every selected package but the client ones.
  const tsTests = packages.some((p) => sel.packages.includes(p.name) && !CLIENT_TEST_DIRS.includes(p.dir));
  const clientOnly = !tsTests && sel.packages.length > 0;
  add("golden-schema", "node scripts/check-golden-schema.mjs");
  // The gate tests read the browser build (build-wasm.test.mjs): after a fresh one when this plan
  // builds it, else against none (they skip), never a build an earlier landing left behind.
  if (sel.gateTests && !sel.wasm) add("gate tests", 'FIN_WASM_DIR="$(mktemp -d)" pnpm test:gates');
  // CI's gate env, on this step alone (ci.yml's gates step; land-check.sh sets the variables).
  // Scope diff (land submit's presubmit check: LAND_CHECK_SCOPE): the gates of what the range selects
  // (gates.mjs --scope diff); the merge queue's runner never sets it and runs them all.
  const gateScope = scope === "diff"
    ? ` --scope diff --crates "${sel.crates.join(",")}"${sel.packages.length > 0 || typeInput(changed, typed) ? " --ts" : ""}${changed.some((f) => f === "Cargo.lock" || f === "deny.toml") ? " --deny" : ""}`
    : "";
  add("gates", `FIN_GATE_BASE="$LAND_BASE" FIN_GATE_HEAD="$LAND_HEAD" FIN_SKEW_PIN_MAINLINE="$LAND_SKEW_PIN_MAINLINE" pnpm gates${gateScope}`);
  // Lints only when Rust changed: a crate selected through TypeScript has nothing new to lint.
  if (sel.rustChanged && sel.crates.length > 0) {
    // Scope diff: the selected crates (the changed ones and their dependents), not the whole workspace.
    // Both of CI's forms, as the full lines: --all-targets (dev-dependencies on, e.g. fin-core's own
    // test-work feature), and without it for the selected default members (code cfg'd off by those).
    const defaultSel = sel.crates.filter((c) => crates.some((k) => k.name === c && k.isDefault));
    const base = scope === "diff"
      ? [
          `cargo clippy ${sel.crates.map((c) => `-p ${c}`).join(" ")} --all-targets -- -D warnings`,
          ...(defaultSel.length > 0 ? [`cargo clippy ${defaultSel.map((c) => `-p ${c}`).join(" ")} -- -D warnings`] : []),
        ]
      : CLIPPY_LINES;
    add("clippy", [...base, ...Object.entries(CLIPPY_HOOK_LINES).filter(([c]) => picked.has(c)).map(([, l]) => l)].join(" && "));
  }
  // fin's online tests start finisherd on packages/fin-node's production addon (crates/fin/tests/support/mod.rs).
  // The client gates' finisherd loads it too (preview.yml's client-gates job builds both).
  if (picked.has(SERVER_CRATE) || sel.clientGates) add("fin-node build", "pnpm --filter @finisher/fin-node build");
  // The test-hooks addon: fin's font, plugin and registry tests and every vitest suite load it.
  const testHooks = picked.has(SERVER_CRATE) || tsTests;
  if (testHooks) add("fin-node build:test", "pnpm --filter @finisher/fin-node build:test");
  // Warmed for the Rust tests and for vitest's real-font tests (FIN_REQUIRE_FONTS=1 below).
  if (defaultPicked.length > 0 || tsTests) add("font cache", "land_font_cache");
  // The default members as CI builds them; also the fin, fin-eval and agent-fake binaries vitest
  // runs (CI=true: its fresh-bins setup builds nothing, as in CI).
  if (defaultPicked.length > 0 || tsTests) add("rust build", "node scripts/land-rust-tests.mjs build");
  if (sel.wasm) {
    add("wasm build", "land_wasm_bindgen && node scripts/build-wasm.mjs");
    add("wasm checks", "node crates/fin-wasm/tests/node/t0.mjs && FIN_REQUIRE_WASM=1 node --test scripts/build-wasm.test.mjs");
    // After a test-hooks build this plan made, the gate tests that load it fail rather than skip
    // (scripts/e2e/fixture.mjs); before or without one they skip a build an earlier landing left.
    if (sel.gateTests) add("gate tests", `${testHooks ? "FIN_REQUIRE_TEST_HOOKS=1 " : ""}pnpm test:gates`);
  }
  // In the tests group, after the builds it reads (rust build: `fin`; wasm build; fin-node's two);
  // its own builds run inside it. The tools are land-check.sh's setup ("client-gates tools").
  if (sel.clientGates) add("client gates", 'land_wasm_bindgen && node scripts/land-client-gates.mjs gates --cache "$cache"', CLIENT_GATES_GROUP);
  // The test binaries take no cargo lock, so vitest (whose setup's builds are no-ops by now) runs beside them.
  // Each test step names its rerun: only what failed, once, serially, after the group (land-check.sh).
  if (defaultPicked.length > 0) {
    add("rust tests", `${RUST_ENV} node scripts/land-rust-tests.mjs run ${defaultPicked.join(" ")}`, "tests", `${RUST_ENV} node scripts/land-rust-tests.mjs rerun`);
  }
  const dirs = sel.allPackages ? "" : ` ${vitestDirs(sel, packages).join(" ")}`;
  // Only client packages: their two projects, which build nothing and need none of the builds above.
  if (clientOnly) add("vitest", `${VITEST_RUN}${CLIENT_PROJECTS.map((n) => ` --project ${n}`).join("")}${dirs}`, "tests", 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"');
  if (tsTests) {
    const env = `${sel.wasm ? "FIN_REQUIRE_WASM=1 " : ""}FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 `;
    // The JSON report beside the default output names the failed files for the rerun.
    add("vitest", `${env}${VITEST_RUN}${dirs}`, "tests", `${env}node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"`);
  }
  // Every default member's doc tests: a `-p` subset would resolve other features (and rebuild).
  if (defaultPicked.length > 0) add("doc tests", `${RUST_ENV} cargo test --release --doc`);
  for (const [crate, line] of Object.entries(SEPARATE_LINES)) if (picked.has(crate)) add(`rust ${crate}`, line);
  if (sel.plugins) {
    add("plugin conformance", [
      "node examples/plugins/ts-tools/build.mjs",
      `cargo test --release ${PLUGIN_CRATES.map((n) => `-p ${n}`).join(" ")}`,
      '"$CARGO_TARGET_DIR/release/fin-plugin" test examples/plugins/rust-tools --profile command --exec "$CARGO_TARGET_DIR/release/rust-tools"',
      '"$CARGO_TARGET_DIR/release/fin-plugin" test examples/plugins/ts-tools --profile command',
      '"$CARGO_TARGET_DIR/release/fin-plugin" test examples/plugins/agent-content --profile content',
    ].join(" && "));
  }
  return out.map((s) => ({ ...s, run: s.run.replaceAll("cargo test --release", "cargo test --no-fail-fast --release") }));
}

/** The selected packages' dirs. */
const packageDirs = (sel, packages) => packages.filter((p) => sel.packages.includes(p.name)).map((p) => p.dir);

/** The dirs the vitest step runs: none without one, "." when it runs the whole suite unfiltered. */
export function vitestDirs(sel, packages) {
  if (sel.packages.length === 0) return [];
  return sel.allPackages ? ["."] : packageDirs(sel, packages);
}

/** The whole plan for `changed`; `packageDirs` and `vitestDirs` are for land-blame.mjs. */
export function plan(input, opts = {}) {
  const sel = select(input);
  // Cargo.lock or deny.toml: cargo deny's inputs, so never docs-only (its check runs the gates' cargo deny).
  const depsChanged = (input.changed ?? []).some((f) => f === "Cargo.lock" || f === "deny.toml");
  return { ...sel, depsChanged, packageDirs: packageDirs(sel, input.packages).sort(), vitestDirs: vitestDirs(sel, input.packages), steps: steps(sel, input, opts) };
}

/**
 * Whether a plan is docs only: it selects nothing and only the quick steps. land-runner's filter
 * (CLASSIFY_JS in land-runner) applies this rule to `--json`; land-presubmit-check.sh to `--class`.
 * Keep the two the same: a field missing from the plan makes it code.
 */
export function isDocs(p) {
  const quick = new Set(["golden-schema", "gates"]);
  const none = (x) => Array.isArray(x) && x.length === 0;
  return p.depsChanged === false && none(p.crates) && none(p.packages) && Array.isArray(p.steps) && p.steps.every((s) => quick.has(s.name)) &&
    p.wasm === false && p.plugins === false && p.gateTests === false && p.rustChanged === false;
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

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")} failed: ${(r.stderr ?? "").trim()}`);
  return r.stdout;
}

function arg(argv, name) {
  const i = argv.indexOf(name);
  return i === -1 ? undefined : argv[i + 1];
}

/** The changed files: the runner's list and the range's diff without rename detection, unioned. */
export function changedFiles(root, { base, head = "HEAD", changedFile }) {
  const out = new Set();
  if (changedFile) for (const f of readFileSync(changedFile, "utf8").split("\n")) if (f) out.add(f);
  if (base) for (const f of git(root, ["diff", "--name-only", "--no-renames", base, head]).split("\n")) if (f) out.add(f);
  if (!changedFile && !base) throw new Error("land-plan: give --base <rev> or --changed <file> (or LAND_BASE / LAND_CHANGED_FILES)");
  return [...out].sort();
}

/** Reads the tree at `root` and returns the plan's input and plan. */
export function load(root, opts = {}) {
  const changed = changedFiles(root, opts);
  const m = spawnSync("cargo", ["metadata", "-q", "--format-version", "1", "--no-deps", "--offline"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 });
  if (m.error?.code === "ENOENT") throw new Error(`land-check: cargo not found on PATH (${process.env.PATH}): the queue machine's environment is broken, not this branch`);
  if (m.error || m.status !== 0) throw new Error(`cargo metadata failed: ${m.error?.message ?? m.stderr}`);
  const crates = cratesOf(JSON.parse(m.stdout));
  const packages = pnpmPackages(root);
  const gm = join(root, ".gitmodules");
  const submodules = existsSync(gm) ? [...readFileSync(gm, "utf8").matchAll(/^\s*path\s*=\s*(\S+)/gm)].map((x) => x[1]) : [];
  const patched = patchedCrates(readFileSync(join(root, "Cargo.toml"), "utf8"));
  const typed = changed.filter((f) => f.endsWith(".mjs") && existsSync(join(root, f.replace(/\.mjs$/, ".d.mts"))));
  const input = { changed, crates, packages, refs: scanRefs(root, crates, packages), patched, submodules, typed };
  return { input, plan: plan(input, { scope: opts.scope }) };
}

/** A person's view of the plan. */
export function describe(p, changedCount) {
  const list = (xs, all) => (all ? `all (${xs.length})` : xs.length ? xs.join(" ") : "none");
  return [
    `land-plan: ${changedCount} changed file(s)`,
    ...p.why.map((w) => `  ${w}`),
    `  crates:   ${list(p.crates, p.allCrates)}`,
    `  packages: ${list(p.packages, p.allPackages)}`,
    `  wasm: ${p.wasm ? "yes" : "no"}, plugin tooling: ${p.plugins ? "yes" : "no"}, client gates: ${p.clientGates ? "yes" : "no"}`,
    "  steps:",
    ...p.steps.map((s) => `    ${s.name}${s.group ? ` [with the other ${s.group}]` : ""}: ${s.run}${s.rerun ? `\n      (what fails reruns once, serially: ${s.rerun})` : ""}`),
  ].join("\n");
}

function main(argv = process.argv) {
  const root = arg(argv, "--root") ?? process.cwd();
  const { input, plan: p } = load(root, {
    base: arg(argv, "--base") ?? process.env.LAND_BASE,
    head: arg(argv, "--head") ?? process.env.LAND_HEAD ?? "HEAD",
    changedFile: arg(argv, "--changed") ?? process.env.LAND_CHANGED_FILES,
    // Only land submit's presubmit check sets it (land-presubmit-check.sh); "full" otherwise.
    scope: arg(argv, "--scope") ?? (process.env.LAND_CHECK_SCOPE === "diff" ? "diff" : "full"),
  });
  if (argv.includes("--json")) console.log(JSON.stringify(p, null, 2));
  else if (argv.includes("--class")) console.log(isDocs(p) ? "docs" : "code");
  else if (argv.includes("--steps")) for (const s of p.steps) console.log(`${s.name}\t${s.group || "-"}\t${s.run}\t${s.rerun || "-"}`);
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
