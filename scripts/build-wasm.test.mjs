import { spawnSync } from "node:child_process";
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { BUDGETS, PARITY_WASM, WASM_PROFILE, builtWasm, cargoArgs, checkBudget, installCommand, locateWasmBindgen, lockedVersion, moduleImports, outDir, parityDir, repoRoot, verifyWasmBindgen } from "./build-wasm.mjs";
import { loadMain, rasterHashesEqualUnderWasm } from "../crates/fin-wasm/tests/node/t0.mjs";
import { loadWorklet } from "../crates/fin-wasm/tests/node/a0.mjs";

const MAIN = join(outDir(), "fin_wasm_bg.wasm");
const WORKLET = join(outDir(), "fin_wasm_worklet.wasm");
const MiB = 1024 * 1024;

/** Tests that need the wasm build skip with a notice when it was not run; `FIN_REQUIRE_WASM=1` makes them fail. */
function needsBuild(t, path) {
  if (existsSync(path)) return false;
  const msg = `${path} is missing: run \`node scripts/build-wasm.mjs\` (FIN_REQUIRE_WASM=1 makes this a failure)`;
  if (process.env.FIN_REQUIRE_WASM === "1") assert.fail(msg);
  t.skip(msg);
  return true;
}

test("worklet_imports_nothing", (t) => {
  if (needsBuild(t, WORKLET)) return;
  const module = new WebAssembly.Module(readFileSync(WORKLET));
  assert.deepEqual(WebAssembly.Module.imports(module), [], "the worklet module must have an empty import section");
  assert.deepEqual(moduleImports(readFileSync(WORKLET)), []);
  // And it instantiates with no import object at all, as an AudioWorkletGlobalScope would.
  assert.ok(loadWorklet().exports.fin_worklet_version() >= 1);
});

test("main_build_instantiates", async (t) => {
  if (needsBuild(t, MAIN)) return;
  const wasm = await loadMain();
  assert.equal(typeof wasm.version(), "string");
  assert.match(wasm.version(), /^\d+\.\d+\.\d+/);
  // The main build's exact export set, so a stray export fails: each binding task that adds one
  // adds its name here (and asserts its own surface beside it, as the session's does in
  // crates/fin-wasm/tests/node/t0.mjs `node_session_exports_present`). `default` and `initSync`
  // are wasm-bindgen's loaders, not bindings.
  const LOADERS = ["default", "initSync"];
  assert.deepEqual(
    Object.keys(wasm).filter((k) => !LOADERS.includes(k)).sort(),
    ["Compositor", "FetchedFonts", "LottieTemplate", "ProxyChunk", "ProxyDemux", "Session", "SourceFrames", "blake3Hex", "captionRasterScale", "rasterCaption", "rasterImage", "rasterSvg", "schemaVersion", "version"],
  );
  // #720: the model schema the build reads and writes its edits at (the skew harness reads it).
  assert.ok(Number.isInteger(wasm.schemaVersion()) && wasm.schemaVersion() > 0, String(wasm.schemaVersion()));
  for (const k of LOADERS) assert.equal(typeof wasm[k], "function", k);
});

test("wasm_compositor_exports_present", async (t) => {
  if (needsBuild(t, MAIN)) return;
  // 6F Task 8: the compositor on WebGPU. Node has no WebGPU, so only the surface and the
  // argument check that runs before any GPU call are exercised here; rendering is the harness's.
  const wasm = await loadMain();
  assert.equal(typeof wasm.Compositor, "function", "the main build exports the Compositor class");
  assert.equal(typeof wasm.Compositor.open, "function", "Compositor.open");
  for (const m of ["renderReadback", "setPicture", "clearPictures", "adapterJson", "free", "renderToCanvas", "attachCanvas", "importVideoFrame", "importBitmap", "importTexture", "setFrame", "device", "warm"]) {
    assert.equal(typeof wasm.Compositor.prototype[m], "function", `Compositor.prototype.${m}`);
  }
  await assert.rejects(wasm.Compositor.open("rgb565"), (e) => e.code === "INVALID_ARGUMENT" && e.details.field === "canvasFormat" && e.details.value === "rgb565");
});

test("raster_hashes_equal_under_wasm", async (t) => {
  if (needsBuild(t, MAIN)) return;
  // 6F Task 10: the raster corpus's T0 hashes (PNG, WebP) under the wasm32 main build.
  const lines = rasterHashesEqualUnderWasm(await loadMain());
  assert.ok(lines.filter((l) => l.startsWith("ok ")).length >= 9, lines.join("\n"));
});

/** Runs one of fin-wasm's Node check files as its own entry point (its `node:test` checks run only then, #419). */
function runChecks(t, file, needs) {
  if (needsBuild(t, needs)) return;
  // Its own run, not a subtest of this one (`NODE_TEST_CONTEXT`), reporting TAP's counts.
  const { NODE_TEST_CONTEXT: _, ...env } = process.env;
  const r = spawnSync(process.execPath, ["--test-reporter=tap", join(repoRoot(), "crates/fin-wasm/tests/node", file)], { encoding: "utf8", env, maxBuffer: 64 * MiB });
  // The caller's working directory is kept: a relative `FIN_WASM_DIR` names the same build here.
  assert.equal(r.status, 0, `${file} failed (status ${r.status}${r.error ? `, ${r.error.message}` : ""}):\n${r.stdout}\n${r.stderr}`);
  // `node:test` reports its own counts: no check may fail, and some must have run.
  assert.match(r.stdout, /^# fail 0$/m, r.stdout);
  assert.match(r.stdout, /^# pass [1-9]\d*$/m, r.stdout);
}

test("t0_node_checks_pass", (t) => {
  // The wasm halves of the fin-wasm goldens (fonts, plan hashes, session errors, revisions, exports).
  runChecks(t, "t0.mjs", MAIN);
});

test("a0_node_checks_pass", (t) => {
  // The worklet's A0 run, ABI guards and caps (needs cargo for the corpus example).
  runChecks(t, "a0.mjs", WORKLET);
});

test("moduleImports_sees_an_import", () => {
  // (module (import "env" "f" (func)))
  const bytes = Uint8Array.from([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 2, 9, 1, 3, 101, 110, 118, 1, 102, 0, 0]);
  assert.deepEqual(moduleImports(bytes), [{ module: "env", name: "f", kind: "function" }]);
});

test("size_budget_enforced", () => {
  const dir = (main, worklet) =>
    fixtureRoot({ "fin_wasm_bg.wasm": Buffer.alloc(main), "fin_wasm_worklet.wasm": Buffer.alloc(worklet) });
  // 14 MiB since 6F Task 17's plan note (Lottie's plan in the main build).
  assert.deepEqual(BUDGETS, { main: 14 * MiB, worklet: 2 * MiB });
  assert.deepEqual(checkBudget(dir(14 * MiB, 2 * MiB)), [], "exactly at the budget passes");
  const main = checkBudget(dir(14 * MiB + 1, 1024));
  assert.equal(main.length, 1);
  assert.match(main[0], /fin_wasm_bg\.wasm.*14680065.*14680064/s);
  const worklet = checkBudget(dir(1024, 2 * MiB + 1));
  assert.equal(worklet.length, 1);
  assert.match(worklet[0], /fin_wasm_worklet\.wasm/);
  assert.equal(checkBudget(dir(15 * MiB, 3 * MiB)).length, 2);
  assert.match(checkBudget(fixtureRoot({}))[0], /missing/);
});

test("locked_version_is_read_from_cargo_lock", () => {
  const lock = '[[package]]\nname = "wasm-bindgen-futures"\nversion = "0.4.79"\n\n[[package]]\nname = "wasm-bindgen"\nversion = "0.2.129"\n';
  const root = fixtureRoot({ "Cargo.lock": lock });
  assert.equal(lockedVersion(root, "wasm-bindgen"), "0.2.129");
  assert.throws(() => lockedVersion(root, "nope"), /nope/);
  // The real lock agrees with Task 2's record of the CLI pin.
  const pins = JSON.parse(readFileSync(join(repoRoot(), "third_party/preview-tools.json"), "utf8"));
  assert.equal(lockedVersion(repoRoot(), "wasm-bindgen"), pins.wasmBindgenCli.version);
});

const posix = process.platform === "win32" ? { skip: "needs a shell script" } : {};

function fakeTool(version) {
  const root = fixtureRoot({});
  const path = join(root, "tools", "bin", "wasm-bindgen");
  mkdirSync(join(root, "tools", "bin"), { recursive: true });
  writeFileSync(path, `#!/bin/sh\necho "wasm-bindgen ${version}"\n`);
  chmodSync(path, 0o755);
  return { root, path };
}

test("wasm_bindgen_found_by_env_then_tools_root", posix, () => {
  const { root, path } = fakeTool("0.2.129");
  assert.equal(locateWasmBindgen({ root, env: { WASM_BINDGEN: path } }).path, path);
  assert.equal(locateWasmBindgen({ root, env: { FIN_TOOLS_ROOT: join(root, "tools") } }).path, path);
  // The default tools root is `tools/wasm-bindgen-<locked version>/` under the cache root
  // (CARGO_TARGET_DIR here), never the checkout: another version's install is not taken.
  const repoLocal = fixtureRoot({});
  const targetDir = fixtureRoot({});
  const bin = join(targetDir, "tools/wasm-bindgen-0.2.129/bin");
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, "wasm-bindgen"), "#!/bin/sh\n");
  chmodSync(join(bin, "wasm-bindgen"), 0o755);
  const env = { CARGO_TARGET_DIR: targetDir };
  assert.equal(locateWasmBindgen({ root: repoLocal, env, lockedVersion: "0.2.129" }).path, join(bin, "wasm-bindgen"));
  assert.throws(() => locateWasmBindgen({ root: repoLocal, env, lockedVersion: "0.2.130" }), /wasm-bindgen 0\.2\.130 not found at .*wasm-bindgen-0\.2\.130/);
});

test("missing_wasm_bindgen_names_the_exact_install", () => {
  const root = fixtureRoot({});
  assert.throws(
    () => locateWasmBindgen({ root, env: { CARGO_TARGET_DIR: join(root, "..", "elsewhere") }, lockedVersion: "0.2.129" }),
    (e) => {
      assert.ok(e.message.includes(installCommand("0.2.129", join(root, "..", "elsewhere", "tools", "wasm-bindgen-0.2.129"))), e.message);
      assert.match(e.message, /cargo install wasm-bindgen-cli --version =0\.2\.129 --locked --root /);
      return true;
    },
  );
  assert.throws(() => locateWasmBindgen({ root, env: { WASM_BINDGEN: join(root, "nope") }, lockedVersion: "0.2.129" }), /WASM_BINDGEN/);
});

test("wasm_bindgen_version_must_equal_the_lock", posix, () => {
  assert.equal(verifyWasmBindgen(fakeTool("0.2.129").path, "0.2.129"), "0.2.129");
  assert.throws(() => verifyWasmBindgen(fakeTool("0.2.130").path, "0.2.129"), /0\.2\.130.*0\.2\.129|0\.2\.129.*0\.2\.130/s);
});

test("locked_version_refuses_two_versions", () => {
  const root = fixtureRoot("build-wasm-two-locks");
  writeFileSync(join(root, "Cargo.lock"), '[[package]]\nname = "wasm-bindgen"\nversion = "0.2.129"\n\n[[package]]\nname = "wasm-bindgen"\nversion = "0.2.130"\n');
  assert.throws(() => lockedVersion(root, "wasm-bindgen"), /2 versions of wasm-bindgen/);
});

test("entry_points_run_from_a_path_with_spaces", async () => {
  // A script run directly must notice it is the entry point whatever its path looks like
  // (spaces, percent-encoding, Windows drive letters): copied into a directory with a space
  // and no repo around it, each one must try to build and fail, never exit 0 having done nothing.
  const { copyFileSync } = await import("node:fs");
  const dir = join(fixtureRoot("build-wasm-spaces"), "space dir", "scripts");
  mkdirSync(dir, { recursive: true });
  for (const name of ["build-wasm.mjs", "build-preview.mjs"]) {
    copyFileSync(join(repoRoot(), "scripts", name), join(dir, name));
    const r = spawnSync(process.execPath, [join(dir, name)], { encoding: "utf8", env: { ...process.env, WASM_BINDGEN: "/nonexistent/wasm-bindgen" } });
    assert.notEqual(r.status, 0, `${name} exited 0 from a path with a space: it did not run (stdout: ${r.stdout}, stderr: ${r.stderr})`);
  }
});

test("wasm_build_uses_the_wasm_release_profile_and_its_directory", () => {
  for (const features of [[], ["--no-default-features", "--features", "worklet"]]) {
    const args = cargoArgs(features);
    assert.equal(args[args.indexOf("--profile") + 1], "wasm-release");
    assert.ok(!args.includes("--release"), "--release would build the native profile");
    assert.deepEqual(args.slice(args.length - features.length), features);
  }
  assert.equal(WASM_PROFILE, "wasm-release");
  assert.equal(builtWasm(join("t", "x")), join("t", "x", "wasm32-unknown-unknown", "wasm-release", "fin_wasm.wasm"));
});

test("cargo_toml_defines_wasm_release_and_leaves_release_symbols_alone", () => {
  const toml = readFileSync(join(repoRoot(), "Cargo.toml"), "utf8");
  const section = (name) => toml.match(new RegExp(`^\\[profile\\.${name}\\]\\n((?:(?!\\[).*\\n?)*)`, "m"))?.[1];
  const wasm = section("wasm-release");
  assert.ok(wasm, "Cargo.toml has no [profile.wasm-release]");
  assert.match(wasm, /^inherits = "release"$/m);
  assert.match(wasm, /^codegen-units = 1$/m);
  assert.match(wasm, /^strip = "symbols"$/m);
  // Native release builds keep their symbols (check-release-binaries.mjs fails a stripped release).
  assert.doesNotMatch(section("release") ?? "", /strip/);
});

// 6F Task 21: the parity build (the CPU reference in the page) is the harness's alone: it lands
// outside the checkout's `dist/` and is refused there, and its features are `parity`.
test("parity_build_never_in_dist", () => {
  const root = repoRoot();
  const dist = join(root, "packages/preview/dist");
  const dir = parityDir(root, { ...process.env, FIN_PARITY_WASM_DIR: undefined });
  assert.ok(!dir.startsWith(dist), `${dir} is under dist/`);
  assert.notEqual(dir, outDir(root, { ...process.env, FIN_WASM_DIR: undefined }));
  for (const bad of [dist, join(dist, "wasm"), join(dist, "parity")]) assert.throws(() => parityDir(root, { FIN_PARITY_WASM_DIR: bad }), /must not go into/);
  assert.equal(parityDir(root, { FIN_PARITY_WASM_DIR: join(root, "..", "elsewhere") }), join(root, "..", "elsewhere"));
  assert.equal(PARITY_WASM, "fin_wasm_parity_bg.wasm");
  const args = cargoArgs(["--features", "parity"]);
  assert.deepEqual(args.slice(-2), ["--features", "parity"]);
  assert.ok(!args.includes("--no-default-features"), "parity is the main build plus the reference");
});
