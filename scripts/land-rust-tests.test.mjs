import { test } from "node:test";
import assert from "node:assert/strict";
import { parseArtifacts, runnerOf, testEnv } from "./land-rust-tests.mjs";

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
