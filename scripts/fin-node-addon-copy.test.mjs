// packages/fin-node/scripts/addon-copy.mjs: the names and the skip decision build-test.mjs's
// addon copy uses in place of `napi build`'s hashing copy.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { addonNames, cargoBuild, hostTriple, needsCopy, stampOf, sweepTemps, tempPath } from "../packages/fin-node/scripts/addon-copy.mjs";

test("hostTriple reads rustc -vV's host line", () => {
  const out = "rustc 1.90.0 (abc 2025-01-01)\nbinary: rustc\nhost: x86_64-unknown-linux-gnu\nrelease: 1.90.0\n";
  assert.equal(hostTriple(out), "x86_64-unknown-linux-gnu");
  assert.equal(hostTriple("host: aarch64-pc-windows-msvc\r\nrelease: 1\r\n"), "aarch64-pc-windows-msvc");
  assert.equal(hostTriple("rustc 1.90.0\n"), null);
  assert.equal(hostTriple("host: \n"), null);
});

test("addonNames gives napi's --platform output name and the cdylib's file name", () => {
  const cases = {
    "x86_64-unknown-linux-gnu": ["libfin_node.so", "fin-node.linux-x64-gnu.node"],
    "aarch64-unknown-linux-gnu": ["libfin_node.so", "fin-node.linux-arm64-gnu.node"],
    "x86_64-apple-darwin": ["libfin_node.dylib", "fin-node.darwin-x64.node"],
    "aarch64-apple-darwin": ["libfin_node.dylib", "fin-node.darwin-arm64.node"],
    "x86_64-pc-windows-msvc": ["fin_node.dll", "fin-node.win32-x64-msvc.node"],
    "aarch64-pc-windows-msvc": ["fin_node.dll", "fin-node.win32-arm64-msvc.node"],
  };
  for (const [triple, [lib, out]] of Object.entries(cases)) assert.deepEqual(addonNames(triple), { lib, out }, triple);
  assert.equal(addonNames("x86_64-unknown-linux-gnu", "other").out, "other.linux-x64-gnu.node");
});

test("addonNames leaves every other host to napi", () => {
  for (const triple of ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-pc-windows-gnu", "x86_64-unknown-freebsd", "riscv64gc-unknown-linux-gnu", "toString", "__proto__", ""]) {
    assert.equal(addonNames(triple), null, triple);
  }
});

test("cargoBuild matches napi 3.10.9's cargo args and env", () => {
  const m = "../../crates/fin-node/Cargo.toml";
  const t = "x86_64-unknown-linux-gnu";
  assert.deepEqual(cargoBuild(t, m, "test-hooks", {}), {
    command: "cargo",
    args: ["build", "--features", "test-hooks", "--target", t, "--release", "--manifest-path", m],
    envs: {},
  });
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { RUSTFLAGS: "" }).envs, {});
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { RUSTFLAGS: "-Cx" , CARGO_BUILD_RUSTFLAGS: "-Cy" }).envs, { RUSTFLAGS: "-Cx" });
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { CARGO_BUILD_RUSTFLAGS: "-Cy" }).envs, { RUSTFLAGS: "-Cy" });
  assert.equal(cargoBuild(t, m, "test-hooks", { CARGO: "/opt/cargo" }).command, "/opt/cargo");
});

test("needsCopy skips only when the stamp matches the source and the output", () => {
  const src = "/t/x86_64-unknown-linux-gnu/release/libfin_node.so";
  const s = { size: 100, mtimeMs: 1000.5 };
  const d = { size: 100, mtimeMs: 2000.25 };
  const stamp = stampOf(src, s, d);
  assert.equal(needsCopy(stamp, src, s, d), false);
  assert.equal(needsCopy(JSON.parse(JSON.stringify(stamp)), src, s, d), false, "survives the JSON round trip");
  assert.equal(needsCopy(null, src, s, d), true, "no stamp");
  assert.equal(needsCopy("x", src, s, d), true, "garbage stamp");
  assert.equal(needsCopy(stamp, src, s, null), true, "no output");
  assert.equal(needsCopy(stamp, "/other/libfin_node.so", s, d), true, "another target dir");
  assert.equal(needsCopy(stamp, src, { ...s, size: 101 }, d), true, "source size");
  assert.equal(needsCopy(stamp, src, { ...s, mtimeMs: 1001 }, d), true, "source rebuilt");
  assert.equal(needsCopy(stamp, src, s, { ...d, mtimeMs: 3000 }), true, "output rewritten (napi fallback)");
  assert.equal(needsCopy(stamp, src, s, { ...d, size: 5 }), true, "output size");
});

test("tempPath is beside the output, ignored by .gitignore's pattern, and unique per process and call", () => {
  const dest = join("pkg", "test", "native", "fin-node.linux-x64-gnu.node");
  const a = tempPath(dest, 42, "abc");
  assert.equal(dirname(a), dirname(dest));
  assert.equal(basename(a), ".fin-node.linux-x64-gnu.node.42-abc.tmp");
  assert.match(basename(tempPath(join("o", "fin-workers"))), /^\.fin-workers\.\d+-[0-9a-f]{12}\.tmp$/);
  assert.notEqual(tempPath(dest), tempPath(dest));
  assert.notEqual(tempPath(dest, 1, "r"), tempPath(dest, 2, "r"));
});

test("sweepTemps removes only stale temp files of the named outputs", () => {
  const dir = mkdtempSync(join(tmpdir(), "addon-copy-"));
  try {
    const old = (Date.now() - 2 * 60 * 60 * 1000) / 1000;
    const files = [".fin-node.linux-x64-gnu.node.1-a.tmp", ".fin-workers.2-b.tmp", ".fin-node.stamp.3-c.tmp", ".fin-workers.fresh.tmp", ".other.1-a.tmp", "fin-node.linux-x64-gnu.node", ".fin-node.stamp"];
    for (const f of files) writeFileSync(join(dir, f), "");
    for (const f of files.filter((f) => f !== ".fin-workers.fresh.tmp")) utimesSync(join(dir, f), old, old);
    mkdirSync(join(dir, "sub"));
    const removed = sweepTemps(dir, ["fin-node", "fin-workers"]).map((p) => basename(p)).sort();
    assert.deepEqual(removed, [".fin-node.linux-x64-gnu.node.1-a.tmp", ".fin-node.stamp.3-c.tmp", ".fin-workers.2-b.tmp"]);
    assert.deepEqual(readdirSync(dir).sort(), [".fin-node.stamp", ".fin-workers.fresh.tmp", ".other.1-a.tmp", "fin-node.linux-x64-gnu.node", "sub"]);
    assert.deepEqual(sweepTemps(join(dir, "missing"), ["fin-node"]), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
