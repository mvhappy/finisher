import { test } from "node:test";
import assert from "node:assert/strict";
import { parseArtifacts, runnerOf, testEnv, tmpfsWarning, TMPFS_FLOOR_MIB } from "./land-rust-tests.mjs";
import { fileURLToPath } from "node:url";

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
    const script = fileURLToPath(new URL("./land-rust-tests.mjs", import.meta.url));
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

test("tmpfsWarning: only on Linux, with no temp dir chosen, when /dev/shm is a tmpfs the runner cannot use (unwritable, or short of its floor)", () => {
  const shm = (freeMiB, type = 0x01021994) => () => ({ type, bavail: BigInt(freeMiB) * 256n, bsize: 4096n });
  const at = (o) => tmpfsWarning({ env: {}, platform: "linux", statfs: shm(472), writable: () => {}, ...o });
  assert.match(at({}), /\/dev\/shm has 472 MiB free, under .*512 MiB/);
  assert.equal(at({ statfs: shm(TMPFS_FLOOR_MIB) }), null);
  assert.equal(at({ statfs: shm(100, 0xef53) }), null, "not a tmpfs: the runner does nothing anyway");
  assert.equal(at({ statfs: () => { throw new Error("ENOENT"); } }), null);
  assert.equal(at({ env: { TMPDIR: "/tmp" } }), null, "a TMPDIR the runner keeps");
  assert.equal(at({ env: { FIN_TEST_TMPDIR: "/tmp" } }), null, "a chosen test temp dir");
  assert.equal(at({ platform: "darwin" }), null);
  const readOnly = { writable: () => { throw new Error("EACCES"); } };
  assert.match(at({ statfs: shm(4096), ...readOnly }), /\/dev\/shm is not writable/, "the runner skips an unwritable tmpfs whatever its room");
});
