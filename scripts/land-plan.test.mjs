import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join, posix } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { cargoTestInvocations, WORKFLOW } from "./check-ci-tests.mjs";
import { fileURLToPath } from "node:url";
import {
  changedFiles, CI_STEPS, CLIENT_GATE_ENTRIES, CLIENT_GATE_FILES, CLIENT_TEST_DIRS, CLIENT_TEST_FILES, VITEST_RUN, CLIPPY_HOOK_LINES, CLIPPY_LINES, cratesOf, dependents, isDocs, owner, patchedCrates, plan, SEPARATE_LINES, select,
} from "./land-plan.mjs";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

// A small workspace: core ← media ← {workers, node, compositor}; core ← wasm; core ← fin;
// fetch and the plugin tooling outside the defaults; codecs takes a patched registry crate.
const crate = (name, deps = [], { dir = `crates/${name}`, isDefault = true, registryDeps = [] } = {}) => ({ name, dir, deps, registryDeps, isDefault });
const CRATES = [
  crate("fin-core"),
  crate("fin-media", ["fin-core"]),
  crate("fin-workers", ["fin-media"]),
  crate("fin-wasm", ["fin-core"]),
  crate("fin", ["fin-core"]),
  crate("fin-node", ["fin-media"]),
  crate("fin-compositor"),
  crate("fin-jobhost"),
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
CRATES.find((c) => c.name === "fin-media").deps.push("fin-compositor");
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
  { path: "scripts/check-wasm-deps.mjs", owner: { kind: "crate", name: "fin-core" }, propagate: false },
  { path: "scripts/scrub-transcript.mjs", owner: { kind: "package", name: "finisherd" }, propagate: false },
];
const run = (changed, extra = {}) => plan({ changed, crates: CRATES, packages: PACKAGES, refs: REFS, patched: { "cros-codecs": "third_party/cros-codecs" }, submodules: ["third_party/svt-av1"], ...extra });
const names = (p) => p.steps.map((s) => s.name);
const cmd = (p, name) => p.steps.find((s) => s.name === name)?.run;
const RUN = 'FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 node scripts/land-rust-tests.mjs run';
const NFF = (line) => line.replace("cargo test", "cargo test --no-fail-fast");

test("docs- and scripts-only ranges select no crate or package: gates and the golden check only", () => {
  const p = run(["docs/specs/x.md", "scripts/gates.mjs", ".github/workflows/ci.yml", "README.md", "third_party/runtime.json"]);
  assert.deepEqual(p.crates, []);
  assert.deepEqual(p.packages, []);
  assert.deepEqual(names(p), ["golden-schema", "gate tests", "gates"]);
  assert.deepEqual(names(run(["docs/specs/x.md"])), ["golden-schema", "gates"]);
  // No wasm build planned: the gate tests never read one an earlier landing left behind.
  assert.equal(cmd(p, "gate tests"), 'FIN_WASM_DIR="$(mktemp -d)" pnpm test:gates');
});

test("with a wasm build planned, the gate tests run after it, on it", () => {
  const p = run(["scripts/build-wasm.mjs"]);
  assert.equal(p.wasm, true);
  const n = names(p);
  assert.ok(n.indexOf("gate tests") > n.indexOf("wasm checks"), n.join(", "));
  // And after the test-hooks build this plan makes: the gate tests that load it require it (fixture.mjs).
  assert.ok(n.indexOf("fin-node build:test") !== -1 && n.indexOf("gate tests") > n.indexOf("fin-node build:test"), n.join(", "));
  assert.equal(cmd(p, "gate tests"), "FIN_REQUIRE_TEST_HOOKS=1 pnpm test:gates");
});

test("a fin-core change selects its reverse dependencies over every edge kind, and the TS edges", () => {
  const p = run(["crates/fin-core/src/model/mod.rs"]);
  assert.deepEqual(p.crates, ["fin", "fin-core", "fin-media", "fin-node", "fin-store-xhost", "fin-wasm", "fin-workers"]);
  assert.deepEqual(p.packages, ["@finisher/eval", "@finisher/fin-node", "@finisher/plugin-sdk", "@finisher/preview", "finisherd"]);
  assert.equal(p.wasm, true);
  // Built once as CI builds the default members; only the selected crates' binaries run.
  assert.equal(cmd(p, "rust build"), "node scripts/land-rust-tests.mjs build");
  assert.equal(cmd(p, "rust tests"), `${RUN} fin-core fin-media fin-workers fin-wasm fin fin-node`);
  assert.equal(cmd(p, "rust fin-node"), NFF(SEPARATE_LINES["fin-node"]));
  assert.deepEqual(names(p), [
    "golden-schema", "gates", "clippy", "fin-node build", "fin-node build:test", "font cache", "rust build",
    "wasm build", "wasm checks", "client gates", "rust tests", "vitest", "doc tests", "rust fin-node",
  ]);
  // The tests run side by side, after every build they need.
  assert.deepEqual(p.steps.filter((s) => s.group).map((s) => [s.name, s.group]), [["client gates", "tests"], ["rust tests", "tests"], ["vitest", "tests"]]);
  assert.equal(cmd(p, "vitest"), `FIN_REQUIRE_WASM=1 FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 ${VITEST_RUN} packages/fin-node packages/plugin-sdk packages/preview packages/eval apps/finisherd`);
  assert.equal(cmd(p, "clippy"), [...CLIPPY_LINES, CLIPPY_HOOK_LINES["fin-node"], CLIPPY_HOOK_LINES["fin-workers"]].join(" && "));
  assert.ok(!p.steps.some((s) => s.run.includes("fin-store-xhost")), "the cross-host harness is never tested, as in CI");
});

test("a Rust change under fin-node, fin-workers or the media stack selects fin too (fixpoint) and the production addon", () => {
  for (const f of ["crates/fin-node/src/lib.rs", "crates/fin-workers/src/main.rs", "crates/fin-compositor/src/lib.rs"]) {
    const p = run([f]);
    assert.ok(p.packages.includes("finisherd"), f);
    assert.ok(p.crates.includes("fin"), `${f}: fin's online tests run finisherd on that addon`);
    assert.ok(names(p).includes("fin-node build"), f);
    assert.match(cmd(p, "rust tests"), / fin$| fin /, f);
  }
});

test("a fin-wasm-only change: its native tests, the browser builds and the preview package", () => {
  const p = run(["crates/fin-wasm/tests/golden/fonts.json"]);
  assert.deepEqual(p.crates, ["fin-wasm"]);
  assert.deepEqual(p.packages, ["@finisher/preview"]);
  // fin-wasm is the client: the client gates run, on fin-node's production build too.
  assert.deepEqual(names(p), [
    "golden-schema", "gates", "fin-node build", "fin-node build:test", "font cache", "rust build", "wasm build", "wasm checks", "client gates",
    "rust tests", "vitest", "doc tests",
  ]);
  assert.equal(cmd(p, "rust tests"), `${RUN} fin-wasm`);
  assert.match(cmd(p, "vitest"), /^FIN_REQUIRE_WASM=1 .* packages\/preview$/);
});

test("the client gates run for anything that reaches the server, the client or the wire, and nothing else", () => {
  const on = [
    "crates/fin-core/src/model/mod.rs", "crates/fin/src/main.rs", "crates/fin-node/src/lib.rs", "crates/fin-workers/src/main.rs", "crates/fin-wasm/src/lib.rs",
    "crates/fin-codecs/src/lib.rs", "crates/fin-compositor/src/lib.rs", "packages/contracts/errors.json", "packages/core-types/src/index.ts",
    "packages/fin-node/index.js", "packages/preview/src/index.ts", "packages/preview/harness/specs/skew.spec.ts", "apps/finisherd/src/main.ts",
    "third_party/skew-client.json", "third_party/preview-tools.json", ".github/workflows/preview.yml", "scripts/build-skew-next.mjs",
    "scripts/land-client-gates.mjs", "scripts/check-client-gates.mjs", "Cargo.lock", "pnpm-lock.yaml", "third_party/libfoo/src/x.c",
  ];
  for (const f of on) assert.equal(run([f]).clientGates, true, f);
  const off = ["docs/specs/x.md", "scripts/gates.mjs", ".github/workflows/ci.yml", "crates/fin-jobhost/src/lib.rs", "crates/fin-registry/src/lib.rs", "crates/fin-fetch/src/lib.rs", "packages/eval/src/x.ts", "examples/plugins/rust-tools/src/main.rs"];
  for (const f of off) {
    const p = run([f]);
    assert.equal(p.clientGates, false, f);
    assert.ok(!names(p).some((n) => n.startsWith("client")), f);
  }
});

test("a spec-only change (the red-run demo's: one assertion in client-path.spec.ts) runs the client gates, in the real tree", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  for (const f of ["packages/preview/harness/specs/client-path.spec.ts", "packages/preview/harness/specs/skew.spec.ts", "packages/preview/harness/gate-steps.json"]) {
    const changed = join(fixtureRoot({ "c.txt": `${f}\n.work/demo.md\n` }), "c.txt");
    const r = spawnSync(process.execPath, ["scripts/land-plan.mjs", "--json", "--changed", changed], { cwd: root, encoding: "utf8", env: { ...baseEnv, LAND_BASE: "" } });
    assert.equal(r.status, 0, r.stderr);
    const p = JSON.parse(r.stdout);
    assert.equal(p.clientGates, true, f);
    const gates = p.steps.find((s) => s.name === "client gates");
    assert.deepEqual([gates?.group, gates?.rerun], ["tests", ""], `${f}: in the tests group, never rerun`);
  }
  // And in the fixture workspace, by ownership alone.
  assert.equal(run(["packages/preview/harness/specs/client-path.spec.ts"]).clientGates, true);
});

test("every script the client gates start, and all it imports, selects them", () => {
  const seen = new Set();
  const stack = [...CLIENT_GATE_ENTRIES];
  while (stack.length) {
    const f = stack.pop();
    if (seen.has(f)) continue;
    seen.add(f);
    const src = readFileSync(new URL(`../${f}`, import.meta.url), "utf8");
    for (const m of src.matchAll(/(?:from|import\()\s*["'](\.{1,2}\/[^"']+)["']/g)) stack.push(posix.normalize(posix.join(posix.dirname(f), m[1])));
  }
  for (const f of seen) assert.ok(CLIENT_GATE_FILES.has(f), `${f} (a client-gates script imports it) is not in CLIENT_GATE_FILES`);
  assert.ok(seen.size > CLIENT_GATE_ENTRIES.length, "the walk followed imports");
});

test("the client gates run in the tests group, after every build they read, with no rerun", () => {
  for (const f of ["crates/fin/src/main.rs", "apps/finisherd/src/main.ts", "third_party/skew-client.json", "packages/core-types/src/index.ts"]) {
    const p = run([f]);
    // The client package and its wasm are selected; so is fin-node's production build.
    assert.ok(p.packages.includes("@finisher/preview") && p.wasm, f);
    const n = names(p);
    for (const before of ["fin-node build", "fin-node build:test", "rust build", "wasm build"]) assert.ok(n.indexOf(before) !== -1 && n.indexOf(before) < n.indexOf("client gates"), `${f}: ${before}`);
    const gates = p.steps.find((s) => s.name === "client gates");
    assert.deepEqual([gates.run, gates.group, gates.rerun], ['land_wasm_bindgen && node scripts/land-client-gates.mjs gates --cache "$cache"', "tests", ""], f);
    // One run of the group: the steps beside it are its neighbours in the plan.
    const grouped = p.steps.filter((s) => s.group === "tests").map((s) => s.name);
    assert.deepEqual(n.slice(n.indexOf("client gates"), n.indexOf("client gates") + grouped.length), grouped, f);
    assert.ok(!n.includes("client-gates build"), f);
  }
});

test("@finisher/preview selected without fin-wasm still builds the wasm its tests load", () => {
  for (const f of ["packages/core-types/src/index.ts", "packages/contracts/errors.json", "packages/preview/src/index.ts"]) {
    const p = run([f]);
    assert.ok(p.packages.includes("@finisher/preview"), f);
    assert.equal(p.wasm, true, f);
    assert.ok(names(p).includes("wasm build"), f);
    assert.match(cmd(p, "vitest"), /^FIN_REQUIRE_WASM=1 /, f);
  }
});

test("a TS-only change: the package and its dependents, fin for finisherd, and crates whose tests read the file", () => {
  const p = run(["apps/finisherd/src/media/preflight.ts"]);
  assert.deepEqual(p.crates, ["fin", "fin-wasm"]);
  assert.ok(p.packages.includes("finisherd"));
  // The pinned Codex is a dev/CI tool (#874): no landing downloads it.
  assert.ok(!names(p).includes("codex pin"));
  assert.ok(!p.steps.some((s) => s.run.includes("codex:pin")));
  assert.ok(!names(p).includes("clippy"), "no Rust source changed: nothing new to lint");
  const q = run(["packages/eval/src/index.ts"]);
  assert.deepEqual(q.crates, []);
  assert.deepEqual(q.packages, ["@finisher/eval"]);
  // The default members are still built (vitest runs fin and the fakes from the target dir), and
  // the font cache is warmed (vitest's real-font tests read it under FIN_REQUIRE_FONTS=1).
  assert.deepEqual(names(q), ["golden-schema", "gates", "fin-node build:test", "font cache", "rust build", "vitest"]);
});

test("scripts a test reads select that test's crate or package (and the gate tests)", () => {
  const p = run(["scripts/check-wasm-deps.mjs"]);
  assert.deepEqual(p.crates, ["fin-core"], "named from a test: no dependents");
  assert.ok(names(p).includes("gate tests"));
  const q = run(["scripts/scrub-transcript.mjs"]);
  assert.ok(q.packages.includes("finisherd"));
});

test("a file compiled into a crate selects its dependents; a package reading a crate file selects only that package", () => {
  const p = run(["packages/contracts/limits.json"]);
  assert.ok(p.crates.includes("fin-workers"), "fin-media include_str!s it: its dependents too");
  const q = run(["crates/fin-registry/tests/data/classes.txt"]);
  assert.deepEqual(q.crates, ["fin-registry"]);
  assert.deepEqual(q.packages, ["@finisher/contracts"], "not contracts' dependents: only its own test reads the file");
});

test("global triggers select everything", () => {
  for (const f of ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml", "scripts/tmpfs-test-runner.sh"]) {
    const p = run([f]);
    assert.equal(p.crates.length, CRATES.length, f);
    assert.match(cmd(p, "rust tests"), / fin-core .* fin-svt-sys$/, f);
  }
  for (const f of ["pnpm-lock.yaml", "package.json", "vitest.config.ts", "tsconfig.base.json", "pnpm-workspace.yaml"]) {
    const p = run([f]);
    assert.equal(p.packages.length, PACKAGES.length, f);
    assert.equal(cmd(p, "vitest"), `FIN_REQUIRE_WASM=1 FIN_REQUIRE_SERVER=1 FIN_FONT_CACHE="$FIN_LAND_FONT_CACHE" FIN_REQUIRE_FONTS=1 ${VITEST_RUN}`, f);
  }
});

// The client side: ui and client-core build on the contracts; the client app on both and on i18n;
// the desktop app on the client app.
const CLIENT_SIDE = [
  pkg("@finisher/ui", "packages/ui", ["@finisher/contracts"]),
  pkg("@finisher/i18n", "packages/i18n"),
  pkg("@finisher/client-core", "packages/client-core", ["@finisher/contracts"]),
  pkg("@finisher/client", "apps/client", ["@finisher/ui", "@finisher/client-core", "@finisher/i18n"]),
  pkg("@finisher/desktop", "apps/desktop", ["@finisher/client"]),
];
const runClient = (changed) => run(changed, { packages: [...PACKAGES, ...CLIENT_SIDE] });
const CLIENT_VITEST = `${VITEST_RUN} --project client --project client-dom`;

test("a client package's change runs the client projects on it and its dependents, and builds nothing", () => {
  const p = runClient(["packages/ui/src/components/Button.tsx"]);
  assert.deepEqual(p.packages, ["@finisher/client", "@finisher/desktop", "@finisher/ui"]);
  assert.deepEqual(p.crates, []);
  assert.deepEqual(names(p), ["golden-schema", "gates", "vitest"]);
  const step = p.steps.find((s) => s.name === "vitest");
  assert.deepEqual(step, { name: "vitest", group: "tests", run: `${CLIENT_VITEST} packages/ui apps/client apps/desktop`, rerun: 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"' });
  assert.deepEqual(p.vitestDirs, ["packages/ui", "apps/client", "apps/desktop"]);
  assert.equal(isDocs(p), false);
  // A leaf: only itself. A package with no dependents among the apps' closure: itself and the apps.
  assert.equal(cmd(runClient(["apps/desktop/src/main.ts"]), "vitest"), `${CLIENT_VITEST} apps/desktop`);
  assert.equal(cmd(runClient(["packages/i18n/src/en.ts"]), "vitest"), `${CLIENT_VITEST} packages/i18n apps/client apps/desktop`);
  // The presubmit's scope still typechecks them.
  assert.match(cmd(plan({ changed: ["packages/ui/src/index.ts"], crates: CRATES, packages: [...PACKAGES, ...CLIENT_SIDE] }, { scope: "diff" }), "gates"), / --ts$/);
});

test("a change that reaches a server package keeps the builds: one vitest step, the client packages' dirs in it", () => {
  const p = runClient(["packages/contracts/src/x.ts"]);
  for (const name of ["@finisher/ui", "@finisher/client-core", "@finisher/client", "@finisher/desktop", "finisherd"]) assert.ok(p.packages.includes(name), name);
  for (const step of ["fin-node build:test", "font cache", "rust build"]) assert.ok(names(p).includes(step), step);
  assert.equal(names(p).filter((n) => n === "vitest").length, 1);
  assert.match(cmd(p, "vitest"), /^FIN_REQUIRE_WASM=1 FIN_REQUIRE_SERVER=1 .* packages\/ui packages\/client-core apps\/client apps\/desktop$/);
  assert.doesNotMatch(cmd(p, "vitest"), /--project/);
});

test("the client projects' own files select every client package, and their proofs in the gate tests", () => {
  for (const f of CLIENT_TEST_FILES) {
    const p = runClient([f]);
    assert.deepEqual(p.packages, ["@finisher/client", "@finisher/client-core", "@finisher/desktop", "@finisher/i18n", "@finisher/ui"], f);
    assert.deepEqual(names(p), ["golden-schema", "gate tests", "gates", "vitest"], f);
    assert.equal(cmd(p, "vitest"), `${CLIENT_VITEST} packages/ui packages/i18n packages/client-core apps/client apps/desktop`, f);
  }
  for (const f of CLIENT_TEST_FILES) assert.ok(existsSync(fileURLToPath(new URL(`../${f}`, import.meta.url))), f);
});

test("the plan's client dirs are the client projects' roots", async () => {
  const { CLIENT_ROOTS } = await import("../client.vitest.config.ts");
  assert.deepEqual(CLIENT_TEST_DIRS, CLIENT_ROOTS);
});

test("vendored sources: a submodule selects the crate that builds it; a patched crate its dependents; an unnamed one everything", () => {
  assert.deepEqual(run(["third_party/svt-av1"]).crates, ["fin-svt-sys"]);
  assert.deepEqual(run(["third_party/cros-codecs/src/vp9.rs"]).crates, ["fin-codecs"]);
  assert.equal(cmd(run(["third_party/cros-codecs/src/vp9.rs"]), "rust fin-codecs"), NFF(SEPARATE_LINES["fin-codecs"]));
  const all = run(["third_party/new-lib/src/a.c"]);
  assert.equal(all.crates.length, CRATES.length);
  assert.equal(all.packages.length, PACKAGES.length);
});

test("scope diff (the presubmit check): gates and clippy of what the range selects; the rest as the runner's", () => {
  const changed = ["crates/fin-core/src/lib.rs"];
  const full = run(changed);
  const diff = plan({ changed, crates: CRATES, packages: PACKAGES, refs: REFS, patched: { "cros-codecs": "third_party/cros-codecs" }, submodules: ["third_party/svt-av1"] }, { scope: "diff" });
  assert.deepEqual(names(diff), names(full), "the same steps, in the same order");
  for (const s of full.steps) if (s.name !== "gates" && s.name !== "clippy") assert.equal(cmd(diff, s.name), s.run, s.name);
  assert.match(cmd(diff, "gates"), new RegExp(` --scope diff --crates "${diff.crates.join(",")}" --ts$`));
  assert.doesNotMatch(cmd(full, "gates"), /--scope/, "the runner's gates are every gate");
  assert.match(cmd(diff, "clippy"), new RegExp(`^cargo clippy ${diff.crates.map((c) => `-p ${c}`).join(" ")} --all-targets -- -D warnings`));
  assert.doesNotMatch(cmd(diff, "clippy"), /--workspace/);
  // cargo deny only when the lock or deny.toml changed; the typecheck only with a TypeScript package.
  const lock = plan({ changed: ["Cargo.lock", "crates/fin-errors/src/lib.rs"], crates: CRATES, packages: PACKAGES, refs: REFS }, { scope: "diff" });
  assert.match(cmd(lock, "gates"), / --deny$/);
  const rustOnly = plan({ changed: ["crates/fin-errors/src/lib.rs"], crates: CRATES, packages: PACKAGES, refs: REFS }, { scope: "diff" });
  if (rustOnly.packages.length === 0) assert.doesNotMatch(cmd(rustOnly, "gates"), / --ts/);
});

test("scope diff falls back to full when the range changes the gate wiring itself", () => {
  for (const wiring of ["scripts/gates.mjs", "scripts/land-plan.mjs", "scripts/land-check.sh", "scripts/land-presubmit-check.sh", "scripts/check-clippy-config.mjs", "deny.toml"]) {
    const p = plan({ changed: [wiring, "crates/fin-core/src/lib.rs"], crates: CRATES, packages: PACKAGES, refs: REFS }, { scope: "diff" });
    assert.doesNotMatch(cmd(p, "gates"), /--scope/, wiring);
  }
});

test("scope diff: a declaration file, or an .mjs with a .d.mts beside it, is a typecheck input (--ts)", () => {
  const diff = (changed, typed = []) => cmd(plan({ changed, crates: CRATES, packages: PACKAGES, refs: REFS, typed }, { scope: "diff" }), "gates");
  assert.match(diff(["scripts/fixture-fonts.d.mts"]), / --ts/);
  assert.match(diff(["scripts/fixture-fonts.mjs"], ["scripts/fixture-fonts.mjs"]), / --ts/);
  assert.doesNotMatch(diff(["docs/guide.md"]), / --ts/);
});

test("scope diff: clippy in both of CI's forms, the second for the selected default members", () => {
  const p = plan({ changed: ["crates/fin-core/src/lib.rs"], crates: CRATES, packages: PACKAGES, refs: REFS }, { scope: "diff" });
  const lines = cmd(p, "clippy").split(" && ");
  const defaults = p.crates.filter((c) => CRATES.some((k) => k.name === c && k.isDefault));
  assert.equal(lines[0], `cargo clippy ${p.crates.map((c) => `-p ${c}`).join(" ")} --all-targets -- -D warnings`);
  assert.equal(lines[1], `cargo clippy ${defaults.map((c) => `-p ${c}`).join(" ")} -- -D warnings`);
});

test("clippy runs for Rust sources, manifests and clippy config only, never for a crate's test data", () => {
  assert.ok(!names(run(["crates/fin-registry/tests/data/vectors.json"])).includes("clippy"));
  assert.ok(!names(run(["crates/fin-wasm/tests/golden/fonts.json"])).includes("clippy"));
  for (const f of ["crates/fin-registry/src/lib.rs", "crates/fin-registry/Cargo.toml", "crates/fin-registry/clippy.toml", "crates/fin-registry/build.rs", "Cargo.lock"]) {
    assert.ok(names(run([f])).includes("clippy"), f);
  }
});

test("CI's separate lines, clippy's test-hooks lines and the plugin tooling run only when selected", () => {
  assert.deepEqual(names(run(["crates/fin-fetch/src/lib.rs"])), ["golden-schema", "gates", "clippy", "rust fin-fetch"]);
  assert.equal(cmd(run(["crates/fin-fetch/src/lib.rs"]), "clippy"), CLIPPY_LINES.join(" && "));
  assert.equal(cmd(run(["crates/fin-jobhost/src/lib.rs"]), "clippy"), [...CLIPPY_LINES, CLIPPY_HOOK_LINES["fin-jobhost"]].join(" && "));
  const reg = run(["crates/fin-registry/src/atomic.rs"]);
  assert.deepEqual(names(reg).slice(-3), ["rust tests", "doc tests", "rust fin-registry"]);
  for (const f of ["crates/fin-plugin-sdk/src/lib.rs", "examples/plugins/rust-tools/src/main.rs", "examples/plugins/ts-tools/src/plugin.ts", "examples/plugins/agent-content/roles/pacer.json", "packages/plugin-sdk/src/index.ts"]) {
    const p = run([f]);
    assert.ok(names(p).includes("plugin conformance"), f);
    assert.match(cmd(p, "plugin conformance"), /cargo test --no-fail-fast --release -p fin-plugin-test -p fin-plugin-cli -p example-rust-tools -p fin-plugin-sdk/);
    assert.match(cmd(p, "plugin conformance"), /examples\/plugins\/agent-content --profile content/);
  }
});

// A `run:` value in YAML quotes is the same command (check-ci-tests' parser reads only bare ones).
const ciText = () => readFileSync(new URL(`../${WORKFLOW}`, import.meta.url), "utf8").replace(/^(\s*-?\s*run:\s*)"(.*)"\s*$/gm, "$1$2");

test("every cargo test and clippy line the plan emits is one of ci.yml's (the default members' build is `cargo test --release`)", () => {
  const ci = cargoTestInvocations(ciText()).map((a) => a.join(" "));
  assert.ok(ci.includes("--release"), "ci.yml tests the default members with `cargo test --release`");
  const p = run(["Cargo.lock", "examples/plugins/ts-tools/x.ts"]);
  const lines = p.steps.flatMap((s) => s.run.split(" && "));
  const tests = lines.map((l) => /cargo test --no-fail-fast (.*)$/.exec(l)?.[1]).filter(Boolean);
  assert.ok(tests.length >= 6);
  for (const l of tests) assert.ok(ci.includes(l) || l === "--release --doc", `not in ci.yml: cargo test ${l}`);
  const clippy = lines.filter((l) => l.startsWith("cargo clippy"));
  assert.equal(clippy.length, CLIPPY_LINES.length + Object.keys(CLIPPY_HOOK_LINES).length);
  for (const l of clippy) assert.ok(ciText().includes(l), `not in ci.yml: ${l}`);
});

test("every step of ci.yml's ci job is placed: planned, setup, or skipped with a reason, and none is stale", () => {
  const job = /\n {2}ci:\n([\s\S]*?)(?=\n {2}[a-z][\w-]*:\n|$)/.exec(ciText())[1];
  const keys = [...job.matchAll(/^ {6}- (?:name: (.+)|uses: ([^@\s]+))/gm)].map((m) => (m[1] ?? m[2]).replace(/ \(.*$/, "").trim());
  assert.ok(keys.length > 20);
  for (const k of keys) assert.match(CI_STEPS[k] ?? "", /^(plan|setup|skip): ./, `ci.yml step "${k}" is not placed in land-plan.mjs CI_STEPS`);
  for (const k of Object.keys(CI_STEPS)) assert.ok(keys.includes(k), `CI_STEPS names "${k}", which ci.yml no longer has`);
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

test("a dev-only dependent runs its tests against the change; its own dependents are not selected", () => {
  const crates = [crate("fin-wasm"), crate("fin-store"), crate("fin-node", ["fin-store"]), crate("fin-build", [])];
  crates[1].devDeps = ["fin-wasm"];
  crates[3].deps = ["fin-wasm"]; // a normal (or build) edge carries on
  const p = select({ changed: ["crates/fin-wasm/src/lib.rs"], crates, packages: PACKAGES });
  assert.deepEqual(p.crates, ["fin-build", "fin-store", "fin-wasm"]);
  const q = select({ changed: ["crates/fin-store/src/lib.rs"], crates, packages: PACKAGES });
  assert.deepEqual(q.crates, ["fin-node", "fin-store"]);
});

test("cratesOf reads cargo metadata --no-deps: dirs, normal/build edges, dev-only edges, defaults", () => {
  const meta = {
    workspace_root: "/w",
    workspace_members: ["a", "b", "c"],
    workspace_default_members: ["a"],
    packages: [
      { id: "a", name: "fin-a", manifest_path: "/w/crates/fin-a/Cargo.toml", dependencies: [{ name: "serde" }] },
      { id: "b", name: "fin-b", manifest_path: "/w/crates/fin-b/Cargo.toml", dependencies: [{ name: "fin-a", path: "/w/crates/fin-a", kind: "dev" }, { name: "fin-b", path: "/w/crates/fin-b", kind: "dev" }] },
      { id: "c", name: "fin-c", manifest_path: "/w/crates/fin-c/Cargo.toml", dependencies: [{ name: "fin-a", path: "/w/crates/fin-a", kind: "build" }, { name: "fin-b", path: "/w/crates/fin-b", kind: null }, { name: "fin-b", path: "/w/crates/fin-b", kind: "dev" }] },
    ],
  };
  assert.deepEqual(cratesOf(meta), [
    { name: "fin-a", dir: "crates/fin-a", deps: [], devDeps: [], registryDeps: ["serde"], isDefault: true },
    { name: "fin-b", dir: "crates/fin-b", deps: [], devDeps: ["fin-a"], registryDeps: [], isDefault: false },
    { name: "fin-c", dir: "crates/fin-c", deps: ["fin-a", "fin-b"], devDeps: [], registryDeps: [], isDefault: false },
  ]);
});

test("patchedCrates reads [patch.*] path entries", () => {
  const toml = '[workspace]\nmembers = []\n[patch.crates-io]\ncros-codecs = { path = "third_party/cros-codecs" }\nfoo = "1"\n[profile.dev]\nbar = { path = "x" }\n';
  assert.deepEqual(patchedCrates(toml), { "cros-codecs": "third_party/cros-codecs" });
});

test("select explains what selected everything", () => {
  const s = select({ changed: ["Cargo.lock"], crates: CRATES, packages: PACKAGES });
  assert.deepEqual(s.why, ["Cargo.lock: every crate"]);
});

test("changedFiles unions the runner's list with the diff without rename detection (a rename names its old path)", () => {
  const root = fixtureRoot({ "crates/a/src/lib.rs": "pub fn a() {}\n" });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" }).stdout.trim();
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "a");
  const base = git("rev-parse", "HEAD");
  git("mv", "crates/a", "crates/b");
  git("commit", "-q", "-m", "b");
  const listed = join(fixtureRoot({ "c.txt": "crates/b/src/lib.rs\nREADME.md\n" }), "c.txt");
  assert.deepEqual(changedFiles(root, { base, head: "HEAD", changedFile: listed }), ["README.md", "crates/a/src/lib.rs", "crates/b/src/lib.rs"]);
});

test("land-check.sh with LAND_CHECK_PLAN=1 prints the plan of this tree and exits", { skip: process.platform === "win32" && "bash runner" }, () => {
  const changed = fixtureRoot({ "changed.txt": "docs/specs/x.md\ncrates/fin-wasm/tests/golden/fonts.json\n" });
  const root = fileURLToPath(new URL("..", import.meta.url));
  const r = spawnSync("bash", ["scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...baseEnv, LAND_CHECK_PLAN: "1", LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHANGED_FILES: join(changed, "changed.txt") },
  });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /land-plan: 2 changed file\(s\)/);
  // The crates that build on fin-wasm or dev-depend on it change with the graph: fin-wasm is one.
  assert.match(r.stdout, /crates: +(\S+ )*fin-wasm( \S+)*\n/);
  assert.match(r.stdout, /packages: .*@finisher\/preview/);
  assert.match(r.stdout, /wasm build: land_wasm_bindgen/);
  assert.doesNotMatch(r.stdout, /=== land-check/, "nothing ran");
});

/** A throwaway repository holding only land-check.sh (it needs no planner with LAND_CHECK_STEPS). */
function shellRepo() {
  const src = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");
  const root = fixtureRoot({ "scripts/land-check.sh": src("land-check.sh"), "scripts/land-target-root.sh": src("land-target-root.sh"), "tracked.txt": "x\n" });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  return root;
}
const runShell = (root, steps, dir, env = {}) => {
  const file = join(fixtureRoot({ "steps.tsv": `${steps.map((s) => s.join("\t")).join("\n")}\n` }), "steps.tsv");
  return spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...baseEnv, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: dir, ...env },
  });
};

test("land-check.sh runs a group's steps at the same time, every step after a failure, and fails at the end", { skip: process.platform === "win32" && "bash runner" }, () => {
  const dir = fixtureRoot({});
  const mark = (n) => `date +%s%N > ${join(dir, n)}`;
  const r = runShell(shellRepo(), [
    ["first", "-", "echo one"],
    ["a", "tests", `${mark("a.start")}; sleep 1; ${mark("a.end")}`],
    ["b", "tests", `${mark("b.start")}; sleep 1; exit 3`],
    ["after", "-", `${mark("after")}`],
  ], dir);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  const t = (n) => BigInt(readFileSync(join(dir, n), "utf8").trim());
  assert.ok(t("b.start") < t("a.end") && t("a.start") < t("a.end"), "a and b overlapped");
  assert.ok(t("after") >= t("a.end"), "the step after the group waited for it, and ran after b failed");
  const summary = r.stdout.slice(r.stdout.indexOf("land-check summary"));
  assert.match(summary, /first +ok .*\n.*a +ok .*\n.*b +FAILED \(exit 3\).*\n.*after +ok .*\n.*tree clean +ok/);
  assert.match(summary, /land-check: FAILED \(exit 1\)/);
});

test("land-check.sh scopes the gate env to the gates step, as CI does: the gate tests never see it", { skip: process.platform === "win32" && "bash runner" }, () => {
  const dir = fixtureRoot({});
  const probe = '[ -z "${FIN_SKEW_PIN_MAINLINE:-}" ] && [ -z "${FIN_GATE_BASE:-}" ] && [ -z "${FIN_GATE_HEAD:-}" ] && [ "$LAND_SKEW_PIN_MAINLINE" = 1 ]';
  const r = runShell(shellRepo(), [["probe", "-", probe]], dir, { LAND_ENTRIES: "1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const quiet = runShell(shellRepo(), [["probe", "-", '[ -z "$LAND_SKEW_PIN_MAINLINE" ]']], dir, { LAND_ENTRIES: "" });
  assert.equal(quiet.status, 0, "by hand (no LAND_ENTRIES) the mainline rule stays off");
});

test("the gates step carries CI's gate env; the gate tests step does not", () => {
  const p = run(["scripts/gates.mjs"]);
  assert.equal(cmd(p, "gates"), 'FIN_GATE_BASE="$LAND_BASE" FIN_GATE_HEAD="$LAND_HEAD" FIN_SKEW_PIN_MAINLINE="$LAND_SKEW_PIN_MAINLINE" pnpm gates');
  assert.doesNotMatch(cmd(p, "gate tests"), /FIN_GATE|FIN_SKEW/);
});

test("LAND_CHECK_SERIAL=1 runs a group's steps one after another", { skip: process.platform === "win32" && "bash runner" }, () => {
  const dir = fixtureRoot({});
  const mark = (n) => `date +%s%N > ${join(dir, n)}`;
  const r = runShell(shellRepo(), [
    ["a", "tests", `${mark("a.start")}; sleep 1; ${mark("a.end")}`],
    ["b", "tests", `${mark("b.start")}; exit 3`],
    ["after", "-", "true"],
  ], dir, { LAND_CHECK_SERIAL: "1" });
  assert.equal(r.status, 1);
  const t = (n) => BigInt(readFileSync(join(dir, n), "utf8").trim());
  assert.ok(t("b.start") >= t("a.end"), "b started after a ended");
  assert.match(r.stdout, /b +FAILED \(exit 3\).*\n.*after +ok/);
});

test("two checks warming one font catalog at once: both pass, one cache stays, no warm dir is left", { skip: process.platform === "win32" && "bash runner" }, () => {
  const cache = fixtureRoot({});
  // A fake cargo: `cargo run … -- <dir>` fills <dir> slowly.
  const bin = fixtureRoot({ cargo: '#!/bin/sh\nfor a; do d=$a; done\nmkdir -p "$d" && sleep 1 && echo "$$" > "$d/font"\n' });
  spawnSync("chmod", ["+x", join(bin, "cargo")]);
  const r = runShell(shellRepo(), [["a", "warm", "land_font_cache"], ["b", "warm", "land_font_cache"]], fixtureRoot({}), {
    LAND_CACHE_DIR: cache, PATH: `${bin}:${process.env.PATH}`,
  });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const left = spawnSync("find", [join(cache, "font-cache"), "-mindepth", "1", "-maxdepth", "1"], { encoding: "utf8" }).stdout.trim().split("\n").map((p) => p.slice(p.lastIndexOf("/") + 1)).sort();
  assert.deepEqual(left, ["none", "none.ok"]);
  assert.match(readFileSync(join(cache, "font-cache", "none", "font"), "utf8"), /^\d+\n$/);
});

test("the disk step prunes every incremental cache (host and wasm32 profiles), then cargo cleans, and fails if that fails", { skip: process.platform === "win32" && "bash runner" }, () => {
  const target = fixtureRoot({ "release/incremental/a/x": "x", "wasm32-unknown-unknown/release/incremental/b/y": "y", "release/deps/keep": "k" });
  const log = join(fixtureRoot({}), "cargo.log");
  // As the real one: a successful `cargo clean` removes the target dir itself, and df then
  // measures a dir the step made again (it once measured nothing and refused the machine).
  const bin = (code) => {
    const d = fixtureRoot({ cargo: `#!/bin/sh\necho "cargo $*" >> ${log}\n[ ${code} -ne 0 ] || [ "$1" != clean ] || rm -rf "$CARGO_TARGET_DIR"\nexit ${code}\n` });
    spawnSync("chmod", ["+x", join(d, "cargo")]);
    return d;
  };
  const env = (code) => ({ LAND_TARGET_MAX_GB: "-1", LAND_MIN_FREE_GB: "0", PATH: `${bin(code)}:${process.env.PATH}` });
  const ok = runShell(shellRepo(), [["d", "-", "disk"]], target, env(0));
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  assert.equal(spawnSync("find", [target, "-name", "incremental"], { encoding: "utf8" }).stdout, "");
  assert.match(readFileSync(log, "utf8"), /cargo clean -q/);
  assert.ok(existsSync(target), "the target dir is made again after cargo clean");
  assert.match(ok.stdout, /free: \d+ GB here, \d+ GB at the target dir/);
  const bad = runShell(shellRepo(), [["d", "-", "disk"]], target, env(1));
  assert.equal(bad.status, 1);
  assert.match(bad.stdout + bad.stderr, /cargo clean of .* failed/);
});

test("land-check.sh fails when a step changed a tracked file", { skip: process.platform === "win32" && "bash runner" }, () => {
  const root = shellRepo();
  const ok = runShell(root, [["fine", "-", "echo ok > untracked.txt"]], fixtureRoot({}));
  assert.equal(ok.status, 0, ok.stdout);
  const r = runShell(root, [["edit", "-", "echo y > tracked.txt"]], fixtureRoot({}));
  assert.equal(r.status, 1);
  assert.match(r.stdout, /tracked files changed:\n M tracked.txt/);
  assert.match(r.stdout, /tree clean +FAILED/);
});

test("the real tree's plan: a script only imported indirectly selects the tests that reach it", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const planOf = (f) => {
    const changed = join(fixtureRoot({ "c.txt": `${f}\n` }), "c.txt");
    const r = spawnSync(process.execPath, ["scripts/land-plan.mjs", "--json", "--changed", changed], { cwd: root, encoding: "utf8", env: { ...baseEnv, LAND_BASE: "" } });
    assert.equal(r.status, 0, r.stderr);
    return JSON.parse(r.stdout);
  };
  assert.ok(planOf("scripts/output-conventions-lists.mjs").packages.includes("@finisher/contracts"));
  const walk = planOf("scripts/walk.mjs").packages;
  assert.ok(walk.includes("finisherd") && walk.includes("@finisher/eval"), walk.join(", "));
});

test("the plan names its packages' dirs and the dirs its vitest step runs (land-blame.mjs reads them)", () => {
  const p = run(["packages/eval/src/index.ts"]);
  assert.deepEqual(p.packageDirs, ["packages/eval"]);
  assert.deepEqual(p.vitestDirs, ["packages/eval"]);
  assert.match(cmd(p, "vitest"), / packages\/eval$/);
  const none = run(["docs/specs/x.md"]);
  assert.deepEqual([none.packageDirs, none.vitestDirs], [[], []]);
  // Every package: vitest runs unfiltered, the whole suite ("."), not only the package dirs.
  const all = run(["pnpm-lock.yaml"]);
  assert.deepEqual(all.vitestDirs, ["."]);
  assert.deepEqual(all.packageDirs, PACKAGES.map((x) => x.dir).sort());
  assert.ok(!/ packages\//.test(cmd(all, "vitest")));
});

test("land-check.sh runs no sccache: a server it started would live, and die, in land-runner's cgroup", { skip: process.platform === "win32" && "bash runner" }, () => {
  const probe = 'echo "w=${RUSTC_WRAPPER-unset} cw=${CARGO_BUILD_RUSTC_WRAPPER-unset} cc=${CC_x86_64_unknown_linux_gnu-unset} cxx=${CXX-unset} keep=${CC_aarch64_unknown_linux_gnu-unset}"';
  const r = runShell(shellRepo(), [["probe", "-", probe]], fixtureRoot({}), {
    RUSTC_WRAPPER: "sccache", CARGO_BUILD_RUSTC_WRAPPER: "/opt/bin/sccache", CC_x86_64_unknown_linux_gnu: "sccache cc", CXX: "/usr/local/bin/sccache c++", CC_aarch64_unknown_linux_gnu: "clang",
  });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /w=unset cw=unset cc=unset cxx=unset keep=clang\n/);
});

test("isDocs: nothing selected and only the quick steps; a missing field is code", () => {
  const docs = { crates: [], packages: [], steps: [{ name: "golden-schema" }, { name: "gates" }], wasm: false, plugins: false, gateTests: false, rustChanged: false, depsChanged: false };
  assert.equal(isDocs(docs), true);
  assert.equal(isDocs({ ...docs, depsChanged: true }), false, "cargo deny's inputs are never docs-only");
  assert.equal(isDocs({ ...docs, crates: ["fin-core"] }), false);
  assert.equal(isDocs({ ...docs, steps: [...docs.steps, { name: "vitest" }] }), false);
  assert.equal(isDocs({ ...docs, gateTests: true }), false);
  const { rustChanged: _, ...partial } = docs;
  assert.equal(isDocs(partial), false);
});

test("isDocs agrees with the planner on a docs-only and a code range", () => {
  const p = (changed) => plan({ changed, crates: CRATES, packages: PACKAGES });
  assert.equal(isDocs(p(["docs/guide.md"])), true);
  assert.equal(isDocs(p(["deny.toml"])), false, "a deny.toml change needs its check (cargo deny)");
  assert.equal(isDocs(p(["crates/fin-core/src/lib.rs"])), false);
});
