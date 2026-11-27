import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { cargoTestInvocations, WORKFLOW } from "./check-ci-tests.mjs";
import {
  compiledIn, cratesOf, dependents, owner, patchedCrates, plan, refsInLine, SEPARATE_LINES, select,
} from "./land-plan.mjs";

// A small workspace: core ← media ← workers; core ← wasm; core ← fin; node (cdylib) ← nothing;
// fetch and the plugin tooling outside the defaults; codecs takes a patched registry crate.
const crate = (name, deps = [], { dir = `crates/${name}`, isDefault = true, registryDeps = [] } = {}) => ({ name, dir, deps, registryDeps, isDefault });
const CRATES = [
  crate("fin-core"),
  crate("fin-media", ["fin-core"]),
  crate("fin-workers", ["fin-media"]),
  crate("fin-wasm", ["fin-core"]),
  crate("fin", ["fin-core"]),
  crate("fin-node", ["fin-media"]),
  crate("fin-registry"),
  crate("fin-codecs", [], { registryDeps: ["cros-codecs"] }),
  crate("fin-svt-sys"),
  crate("fin-fetch", [], { isDefault: false }),
  crate("fin-store-xhost", ["fin-core"], { isDefault: false }),
  crate("fin-plugin-sdk", [], { isDefault: false }),
  crate("fin-plugin-test", ["fin-plugin-sdk"], { isDefault: false }),
  crate("fin-plugin-cli", ["fin-plugin-test"], { isDefault: false }),
  crate("example-rust-tools", ["fin-plugin-sdk"], { dir: "examples/plugins/rust-tools", isDefault: false }),
];
const pkg = (name, dir, deps = []) => ({ name, dir, deps });
const PACKAGES = [
  pkg("@finisher/core-types", "packages/core-types"),
  pkg("@finisher/contracts", "packages/contracts", ["@finisher/core-types"]),
  pkg("@finisher/fin-node", "packages/fin-node", ["@finisher/core-types"]),
  pkg("@finisher/plugin-sdk", "packages/plugin-sdk", ["@finisher/core-types", "@finisher/fin-node"]),
  pkg("@finisher/preview", "packages/preview", ["@finisher/contracts", "@finisher/core-types"]),
  pkg("@finisher/eval", "packages/eval"),
  pkg("finisherd", "apps/finisherd", ["@finisher/contracts", "@finisher/core-types", "@finisher/fin-node"]),
];
const REFS = [
  { path: "third_party/svt-av1", owner: { kind: "crate", name: "fin-svt-sys" }, propagate: true },
  { path: "packages/contracts/limits.json", owner: { kind: "crate", name: "fin-media" }, propagate: true },
  { path: "apps/finisherd/src/media/preflight.ts", owner: { kind: "crate", name: "fin-wasm" }, propagate: false },
  { path: "crates/fin-registry/tests/data/classes.txt", owner: { kind: "package", name: "@finisher/contracts" }, propagate: false },
];
const run = (changed, extra = {}) => plan({ changed, crates: CRATES, packages: PACKAGES, refs: REFS, patched: { "cros-codecs": "third_party/cros-codecs" }, submodules: ["third_party/svt-av1"], ...extra });
const names = (p) => p.steps.map((s) => s.name);
const cmd = (p, name) => p.steps.find((s) => s.name === name)?.run;

test("docs- and scripts-only ranges select no crate or package: gates and the golden check only", () => {
  const p = run(["docs/specs/x.md", "scripts/gates.mjs", ".github/workflows/ci.yml", "README.md", "third_party/runtime.json"]);
  assert.deepEqual(p.crates, []);
  assert.deepEqual(p.packages, []);
  assert.deepEqual(names(p), ["golden-schema", "gate tests", "gates"]);
  assert.deepEqual(names(run(["docs/specs/x.md"])), ["golden-schema", "gates"]);
});

test("a fin-core change selects its reverse dependencies over every edge kind, and the TS edges", () => {
  const p = run(["crates/fin-core/src/model/mod.rs"]);
  assert.deepEqual(p.crates, ["fin", "fin-core", "fin-media", "fin-node", "fin-store-xhost", "fin-wasm", "fin-workers"]);
  // fin → finisherd and eval; fin-node and fin-workers → the addon package and eval; fin-wasm → preview.
  assert.deepEqual(p.packages, ["@finisher/eval", "@finisher/fin-node", "@finisher/plugin-sdk", "@finisher/preview", "finisherd"]);
  assert.equal(p.wasm, true);
  assert.equal(cmd(p, "rust tests"), 'FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 cargo test --no-fail-fast --release -p fin-core -p fin-media -p fin-workers -p fin-wasm -p fin -p fin-node');
  assert.equal(cmd(p, "rust fin-node"), SEPARATE_LINES["fin-node"].replace("cargo test", "cargo test --no-fail-fast"));
  // fin's online tests load the production addon; everything else the test-hooks one.
  assert.deepEqual(names(p).slice(0, 5), ["golden-schema", "gates", "fin-node build", "fin-node build:test", "font cache"]);
  assert.ok(names(p).indexOf("wasm checks") < names(p).indexOf("vitest"));
  assert.equal(cmd(p, "vitest"), "FIN_REQUIRE_WASM=1 FIN_REQUIRE_SERVER=1 pnpm exec vitest run --passWithNoTests packages/fin-node packages/plugin-sdk packages/preview packages/eval apps/finisherd");
  // The cross-host harness is selected but never tested, as in CI.
  assert.ok(!p.steps.some((s) => s.run.includes("fin-store-xhost")));
});

test("a fin-wasm-only change: its native tests, the browser builds and the preview package", () => {
  const p = run(["crates/fin-wasm/tests/golden/fonts.json"]);
  assert.deepEqual(p.crates, ["fin-wasm"]);
  assert.deepEqual(p.packages, ["@finisher/preview"]);
  assert.deepEqual(names(p), ["golden-schema", "gates", "fin-node build:test", "font cache", "rust tests", "wasm build", "wasm checks", "vitest"]);
  assert.match(cmd(p, "rust tests"), /cargo test --no-fail-fast --release -p fin-wasm$/);
  assert.match(cmd(p, "wasm build"), /^land_wasm_bindgen && node scripts\/build-wasm\.mjs$/);
  assert.match(cmd(p, "vitest"), /^FIN_REQUIRE_WASM=1 .* packages\/preview$/);
});

test("a TS-only change: the package and its dependents, fin for finisherd, and crates whose tests read the file", () => {
  const p = run(["apps/finisherd/src/media/preflight.ts"]);
  // fin's online tests start finisherd from source; fin-wasm's test reads preflight.ts (no dependents).
  assert.deepEqual(p.crates, ["fin", "fin-wasm"]);
  assert.ok(p.packages.includes("finisherd"));
  assert.ok(names(p).includes("codex pin"));
  const q = run(["packages/preview/src/index.ts"]);
  assert.deepEqual(q.crates, []);
  assert.deepEqual(q.packages, ["@finisher/preview"]);
  assert.deepEqual(names(q), ["golden-schema", "gates", "fin-node build:test", "vitest"]);
});

test("a file compiled into a crate selects its dependents; a package reading a crate file selects only that package", () => {
  const p = run(["packages/contracts/limits.json"]);
  assert.ok(p.crates.includes("fin-workers"), "fin-media include_str!s it: its dependents too");
  const q = run(["crates/fin-registry/tests/data/classes.txt"]);
  assert.deepEqual(q.crates, ["fin-registry"]);
  assert.deepEqual(q.packages, ["@finisher/contracts"], "not contracts' dependents: only its own test reads the file");
});

test("global triggers select everything; the default line then has no -p", () => {
  for (const f of ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml", "scripts/tmpfs-test-runner.sh"]) {
    const p = run([f]);
    assert.equal(p.crates.length, CRATES.length, f);
    assert.equal(cmd(p, "rust tests"), 'FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 cargo test --no-fail-fast --release', f);
  }
  for (const f of ["pnpm-lock.yaml", "package.json", "vitest.config.ts", "tsconfig.base.json", "pnpm-workspace.yaml"]) {
    const p = run([f]);
    assert.equal(p.packages.length, PACKAGES.length, f);
    assert.equal(cmd(p, "vitest"), "FIN_REQUIRE_SERVER=1 pnpm exec vitest run --passWithNoTests", f);
  }
});

test("vendored sources: a submodule selects the crate that builds it; a patched crate its dependents; an unnamed one everything", () => {
  assert.deepEqual(run(["third_party/svt-av1"]).crates, ["fin-svt-sys"]);
  assert.deepEqual(run(["third_party/cros-codecs/src/vp9.rs"]).crates, ["fin-codecs"]);
  assert.equal(cmd(run(["third_party/cros-codecs/src/vp9.rs"]), "rust fin-codecs"), SEPARATE_LINES["fin-codecs"].replace("cargo test", "cargo test --no-fail-fast"));
  const all = run(["third_party/new-lib/src/a.c"]);
  assert.equal(all.crates.length, CRATES.length);
  assert.equal(all.packages.length, PACKAGES.length);
});

test("CI's separate lines and the plugin tooling run only when selected", () => {
  assert.deepEqual(names(run(["crates/fin-fetch/src/lib.rs"])), ["golden-schema", "gates", "rust fin-fetch"]);
  const reg = run(["crates/fin-registry/src/atomic.rs"]);
  assert.deepEqual(names(reg).slice(-2), ["rust tests", "rust fin-registry"]);
  for (const f of ["crates/fin-plugin-sdk/src/lib.rs", "examples/plugins/rust-tools/src/main.rs", "examples/plugins/ts-tools/src/plugin.ts", "packages/plugin-sdk/src/index.ts"]) {
    const p = run([f]);
    assert.ok(names(p).includes("plugin conformance"), f);
    assert.match(cmd(p, "plugin conformance"), /cargo test --no-fail-fast --release -p fin-plugin-test -p fin-plugin-cli -p example-rust-tools -p fin-plugin-sdk/);
  }
});

test("every cargo test line the plan can emit is one of ci.yml's", () => {
  const ci = cargoTestInvocations(readFileSync(new URL(`../${WORKFLOW}`, import.meta.url), "utf8")).map((a) => a.join(" "));
  const p = run(["Cargo.lock", "examples/plugins/ts-tools/x.ts"]);
  const lines = p.steps.flatMap((s) => s.run.split(" && ")).map((l) => /cargo test --no-fail-fast (.*)$/.exec(l)?.[1]).filter(Boolean);
  assert.ok(lines.length >= 6);
  for (const l of lines) assert.ok(ci.includes(l), `not in ci.yml: cargo test ${l}`);
});

test("owner: the longest directory prefix wins, never a sibling with a common prefix", () => {
  const dirs = [{ dir: "crates/fin" }, { dir: "crates/fin-core" }];
  assert.equal(owner("crates/fin-core/src/a.rs", dirs).dir, "crates/fin-core");
  assert.equal(owner("crates/fin/src/a.rs", dirs).dir, "crates/fin");
  assert.equal(owner("crates/fin-x/a.rs", dirs), undefined);
});

test("dependents closes over reverse edges", () => {
  const deps = new Map([["a", []], ["b", ["a"]], ["c", ["b"]], ["d", []]]);
  assert.deepEqual([...dependents(["a"], deps)].sort(), ["a", "b", "c"]);
});

test("cratesOf reads cargo metadata --no-deps: dirs, workspace edges of every kind, defaults", () => {
  const meta = {
    workspace_root: "/w",
    workspace_members: ["a", "b"],
    workspace_default_members: ["a"],
    packages: [
      { id: "a", name: "fin-a", manifest_path: "/w/crates/fin-a/Cargo.toml", dependencies: [{ name: "serde" }] },
      { id: "b", name: "fin-b", manifest_path: "/w/crates/fin-b/Cargo.toml", dependencies: [{ name: "fin-a", path: "/w/crates/fin-a", kind: "dev" }, { name: "fin-b", path: "/w/crates/fin-b", kind: "dev" }] },
    ],
  };
  assert.deepEqual(cratesOf(meta), [
    { name: "fin-a", dir: "crates/fin-a", deps: [], registryDeps: ["serde"], isDefault: true },
    { name: "fin-b", dir: "crates/fin-b", deps: ["fin-a"], registryDeps: [], isDefault: false },
  ]);
});

test("references: repo-relative or through ../, comments skipped; compiled in only outside tests", () => {
  assert.deepEqual(refsInLine('pub const J: &str = include_str!("../../../packages/contracts/limits.json");'), ["packages/contracts/limits.json"]);
  assert.deepEqual(refsInLine('    .join("../../tests/fixtures/auth/handshake.json");'), ["tests/fixtures/auth/handshake.json"]);
  assert.deepEqual(refsInLine('let p = dir.join("tests/fixtures/x.json");'), [], "a crate's own tests/ dir");
  assert.deepEqual(refsInLine("// see packages/contracts/limits.json"), []);
  assert.deepEqual(refsInLine('"where": "apps/finisherd/src/main.ts:12",'), ["apps/finisherd/src/main.ts"]);
  assert.equal(compiledIn("crates/a/src/lib.rs", 'include_str!("../x")'), true);
  assert.equal(compiledIn("crates/a/tests/t.rs", 'include_str!("../x")'), false);
  assert.equal(compiledIn("crates/a/build.rs", 'let d = "third_party/x";'), true);
  assert.equal(compiledIn("crates/a/src/lib.rs", 'read("../x")'), false);
});

test("patchedCrates reads [patch.*] path entries", () => {
  const toml = '[workspace]\nmembers = []\n[patch.crates-io]\ncros-codecs = { path = "third_party/cros-codecs" }\nfoo = "1"\n[profile.dev]\nbar = { path = "x" }\n';
  assert.deepEqual(patchedCrates(toml), { "cros-codecs": "third_party/cros-codecs" });
});

test("select explains what selected everything", () => {
  const s = select({ changed: ["Cargo.lock"], crates: CRATES, packages: PACKAGES });
  assert.deepEqual(s.why, ["Cargo.lock: every crate"]);
});

test("land-check.sh with LAND_CHECK_PLAN=1 prints the plan of this tree and exits", { skip: process.platform === "win32" && "bash runner" }, () => {
  const changed = fixtureRoot({ "changed.txt": "docs/specs/x.md\ncrates/fin-wasm/tests/golden/fonts.json\n" });
  const root = new URL("..", import.meta.url).pathname;
  const r = spawnSync("bash", ["scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...process.env, LAND_CHECK_PLAN: "1", LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHANGED_FILES: join(changed, "changed.txt") },
  });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /land-plan: 2 changed file\(s\)/);
  assert.match(r.stdout, /crates: +fin-wasm\n/);
  assert.match(r.stdout, /wasm build: land_wasm_bindgen/);
  assert.doesNotMatch(r.stdout, /=== land-check/, "nothing ran");
});
