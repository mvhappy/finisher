import { test } from "node:test";
import assert from "node:assert/strict";
import { builtExamples, parseArtifacts, runnerOf, testEnv } from "./land-rust-tests.mjs";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

const art = (o) => JSON.stringify({ reason: "compiler-artifact", manifest_path: "/w/crates/fin-a/Cargo.toml", profile: { test: true }, ...o });

test("parseArtifacts keeps the test executables (unit and integration), with their crate, and the native lib dirs", () => {
  const packages = new Map([["/w/crates/fin-a/Cargo.toml", { name: "fin-a", version: "0.1.0" }]]);
  const lines = [
    art({ target: { name: "fin_a", kind: ["lib"], src_path: "/w/crates/fin-a/src/lib.rs" }, executable: "/t/release/deps/fin_a-1" }),
    art({ target: { name: "golden", kind: ["test"], src_path: "/w/crates/fin-a/tests/golden.rs" }, executable: "/t/release/deps/golden-2" }),
    art({ target: { name: "fin_a", kind: ["lib"], src_path: "/w/crates/fin-a/src/lib.rs" }, executable: null, profile: { test: false } }),
    art({ target: { name: "demo", kind: ["example"], src_path: "/w/crates/fin-a/examples/demo.rs" }, executable: "/t/release/examples/demo", profile: { test: false } }),
    JSON.stringify({ reason: "build-script-executed", linked_paths: ["native=/t/release/build/x/out/lib", "/t/release/build/y/out"] }),
    "   Compiling fin-a v0.1.0",
    JSON.stringify({ reason: "build-finished", success: true }),
  ];
  const r = parseArtifacts(lines, packages);
  assert.deepEqual(r.tests.map((t) => [t.crate, t.version, t.target, t.exe]), [["fin-a", "0.1.0", "fin_a", "/t/release/deps/fin_a-1"], ["fin-a", "0.1.0", "golden", "/t/release/deps/golden-2"]]);
  assert.deepEqual(r.linked, ["/t/release/build/x/out/lib", "/t/release/build/y/out"]);
});

test("builtExamples names the built examples the TypeScript tests run (#1034)", () => {
  const ex = (name, executable) => art({ target: { name, kind: ["example"], src_path: `/w/crates/fin-a/examples/${name}.rs` }, executable, profile: { test: false } });
  const lines = [ex("make_fixture", "/t/release/examples/make_fixture"), ex("demo", "/t/release/examples/demo"), art({ target: { name: "make_fixture", kind: ["lib"], src_path: "/x" }, executable: "/t/x" }), "   Compiling", "{not json"];
  assert.deepEqual([...builtExamples(lines)], [["make_fixture", "/t/release/examples/make_fixture"]]);
  assert.deepEqual([...builtExamples([ex("make_fixture", null)])], []);
  assert.deepEqual([...builtExamples([])], []);
});

test("a build that built the make_fixture example succeeds, one that built none fails, naming it (#1034)", { skip: process.platform === "win32" && "sh fake cargo" }, async () => {
  const { mkdtempSync, writeFileSync, existsSync, chmodSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const { spawnSync } = await import("node:child_process");
  const dir = mkdtempSync(join(tmpdir(), "fin-land-tests-"));
  try {
    const cargo = join(dir, "cargo");
    writeFileSync(cargo, `#!/bin/sh\nif [ "$1" = metadata ]; then echo '{"packages":[],"target_directory":"${dir}"}'; exit 0; fi\nexit 0\n`);
    chmodSync(cargo, 0o755);
    const script = new URL("./land-rust-tests.mjs", import.meta.url).pathname;
    const env = { ...baseEnv, PATH: `${dir}:${process.env.PATH}`, CARGO_TARGET_DIR: dir };
    const b = spawnSync(process.execPath, [script, "build"], { encoding: "utf8", env });
    assert.equal(b.status, 1, b.stderr);
    assert.match(b.stderr, /did not build the example\(s\) make_fixture/);
    assert.equal(existsSync(join(dir, "land-tests.json")), false);
    const example = JSON.stringify({ reason: "compiler-artifact", manifest_path: "/w/Cargo.toml", profile: { test: false }, target: { name: "make_fixture", kind: ["example"], src_path: "/w/examples/make_fixture.rs" }, executable: "/t/release/examples/make_fixture" });
    writeFileSync(cargo, `#!/bin/sh\nif [ "$1" = metadata ]; then echo '{"packages":[],"target_directory":"${dir}"}'; exit 0; fi\necho '${example}'\nexit 0\n`);
    const ok = spawnSync(process.execPath, [script, "build"], { encoding: "utf8", env });
    assert.equal(ok.status, 0, ok.stderr);
    assert.equal(existsSync(join(dir, "land-tests.json")), true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("runnerOf reads the OS's runner from .cargo/config.toml", () => {
  const config = '# x\n[target.\'cfg(target_os = "linux")\']\nrunner = "scripts/tmpfs-test-runner.sh"\n[target.\'cfg(target_os = "macos")\']\nrunner = "scripts/mac.sh"\n';
  assert.equal(runnerOf(config, "linux"), "scripts/tmpfs-test-runner.sh");
  assert.equal(runnerOf(config, "darwin"), "scripts/mac.sh");
  assert.equal(runnerOf(config, "win32"), null);
});

test("testEnv gives a binary cargo's run-time variables and library path", () => {
  const t = { crate: "fin-a", version: "0.1.0", manifest: "/w/crates/fin-a/Cargo.toml", target: "fin-a" };
  const env = testEnv(t, { env: { LD_LIBRARY_PATH: "/usr/x", PATH: "/bin" }, targetDir: "/t", linked: ["/t/release/build/x/out", "/elsewhere"], sysrootLib: "/r/lib", platform: "linux" });
  assert.equal(env.CARGO_MANIFEST_DIR, "/w/crates/fin-a");
  assert.equal(env.CARGO_PKG_NAME, "fin-a");
  assert.equal(env.CARGO_CRATE_NAME, "fin_a");
  assert.equal(env.CARGO, "cargo");
  assert.equal(env.LD_LIBRARY_PATH, "/t/release/build/x/out:/t/release/deps:/t/release:/r/lib:/usr/x");
  assert.equal(env.PATH, "/bin");
});

test("a failed build removes the previous landing's list, so `run` cannot run old binaries", { skip: process.platform === "win32" && "sh fake cargo" }, async () => {
  const { mkdtempSync, writeFileSync, existsSync, chmodSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const { spawnSync } = await import("node:child_process");
  const dir = mkdtempSync(join(tmpdir(), "fin-land-tests-"));
  try {
    writeFileSync(join(dir, "land-tests.json"), '{"tests":[],"linked":[]}\n');
    const cargo = join(dir, "cargo");
    writeFileSync(cargo, `#!/bin/sh\nif [ "$1" = metadata ]; then echo '{"packages":[],"target_directory":"${dir}"}'; exit 0; fi\nexit 101\n`);
    chmodSync(cargo, 0o755);
    const script = new URL("./land-rust-tests.mjs", import.meta.url).pathname;
    const env = { ...baseEnv, PATH: `${dir}:${process.env.PATH}`, CARGO_TARGET_DIR: dir };
    const b = spawnSync(process.execPath, [script, "build"], { encoding: "utf8", env });
    assert.equal(b.status, 1, b.stderr);
    assert.equal(existsSync(join(dir, "land-tests.json")), false);
    const r = spawnSync(process.execPath, [script, "run", "fin-a"], { encoding: "utf8", env });
    assert.equal(r.status, 1);
    assert.match(r.stderr, /land-tests\.json is missing/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
