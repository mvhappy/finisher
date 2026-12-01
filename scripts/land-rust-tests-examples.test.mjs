import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { builtExamples } from "./land-rust-tests.mjs";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

const art = (o) => JSON.stringify({ reason: "compiler-artifact", manifest_path: "/w/crates/fin-a/Cargo.toml", profile: { test: true }, ...o });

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
    const script = fileURLToPath(new URL("./land-rust-tests.mjs", import.meta.url));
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
