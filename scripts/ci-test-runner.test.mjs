import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { testArgs } from "./ci-test-runner.mjs";

const SCRIPT = fileURLToPath(new URL("./ci-test-runner.mjs", import.meta.url));
const WORKFLOW = fileURLToPath(new URL("../.github/workflows/ci.yml", import.meta.url));

test("fin-compositor's binaries with several GPU tests run one test at a time", () => {
  const exe = "D:\\a\\finisher\\finisher\\target\\release\\deps\\all-b2db03da7eeeeff7.exe";
  assert.deepEqual(testArgs("fin-compositor", exe, []), ["--test-threads=1"]);
  assert.deepEqual(testArgs("fin-compositor", "/t/release/deps/all-b2db03da7eeeeff7", ["--quiet"]), ["--test-threads=1", "--quiet"]);
  for (const t of ["gpu", "mask", "group", "frame_blend", "adjust"]) {
    assert.deepEqual(testArgs("fin-compositor", `deps/${t}-b2db03da7eeeeff7.exe`, []), ["--test-threads=1"]);
  }
});

test("the flag goes before a `--`, where libtest would read it as a filter", () => {
  assert.deepEqual(testArgs("fin-compositor", "deps/all-b2db03da7eeeeff7.exe", ["--", "x"]), ["--test-threads=1", "--", "x"]);
});

test("an explicit --test-threads is kept", () => {
  assert.deepEqual(testArgs("fin-compositor", "deps/all-b2db03da7eeeeff7.exe", ["--test-threads=4"]), ["--test-threads=4"]);
});

test("every other binary runs as cargo runs it", () => {
  const args = ["--quiet"];
  assert.deepEqual(testArgs("fin-workers", "deps/all-b2db03da7eeeeff7.exe", args), args);
  assert.deepEqual(testArgs("fin-compositor", "deps/caption-b2db03da7eeeeff7.exe", args), args);
  assert.deepEqual(testArgs("fin-compositor", "deps/fin_compositor-b2db03da7eeeeff7.exe", args), args);
  assert.deepEqual(testArgs(undefined, "deps/all-b2db03da7eeeeff7.exe", args), args);
});

test("the runner passes the arguments through and answers the binary's exit status", () => {
  const r = spawnSync(process.execPath, [SCRIPT, process.execPath, "-e", "console.log(JSON.stringify(process.argv.slice(1))); process.exit(3)", "a b"], {
    encoding: "utf8",
    env: { ...process.env, CARGO_PKG_NAME: "fin-core" },
  });
  assert.equal(r.status, 3);
  assert.deepEqual(JSON.parse(r.stdout), ["a b"]);
});

test("the runner reached through a link still runs the binary", () => {
  const dir = mkdtempSync(join(tmpdir(), "ci-test-runner-"));
  try {
    const link = join(dir, "runner.mjs");
    symlinkSync(SCRIPT, link);
    const r = spawnSync(process.execPath, [link, process.execPath, "-e", "process.exit(4)"], { encoding: "utf8" });
    assert.equal(r.status, 4);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("ci.yml's Rust tests step runs Windows test binaries through it", () => {
  assert.match(readFileSync(WORKFLOW, "utf8"), /CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER: node \$\{\{ github\.workspace \}\}\/scripts\/ci-test-runner\.mjs\n/);
});
