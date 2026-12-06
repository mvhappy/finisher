import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { symlinkSync } from "node:fs";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot, lines, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-file-size.mjs", ["--root", root]);

test("source file over 600 lines violates", () => {
  const r = gate(fixtureRoot({ "crates/a/src/big.rs": lines(601) }));
  assert.equal(r.code, 1);
  assert.match(r.out, /big\.rs: 601 lines > 600/);
});

test("test file over 1500 lines violates", () => {
  const r = gate(fixtureRoot({ "packages/a/src/big.test.ts": lines(1501) }));
  assert.equal(r.code, 1);
  assert.match(r.out, /big\.test\.ts: 1501 lines > 1500/);
});

test("files at the limit pass", () => {
  const r = gate(fixtureRoot({ "crates/a/src/ok.rs": lines(600), "src/ok.test.ts": lines(1500) }));
  assert.equal(r.code, 0, r.out);
});

test("ignored directories are skipped", () => {
  const r = gate(
    fixtureRoot({
      "target/x.rs": lines(900),
      "node_modules/p/x.ts": lines(900),
      "packages/a/src/generated/types.ts": lines(900),
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("gitignored files in a git checkout are skipped", () => {
  const root = fixtureRoot({ ".gitignore": "build/\n", "build/gen.js": lines(900), "src/ok.ts": lines(10) });
  spawnSync("git", ["init", "-q"], { cwd: root });
  spawnSync("git", ["add", "-A"], { cwd: root });
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
});

test("works without a pwd binary on PATH (Windows-like environment)", () => {
  const root = fixtureRoot({ "src/ok.ts": lines(10) });
  spawnSync("git", ["init", "-q"], { cwd: root });
  const win = process.platform === "win32";
  const git = spawnSync(win ? "where" : "which", ["git"], { encoding: "utf8" }).stdout.split(/\r?\n/)[0].trim();
  // Windows: Git's cmd dir holds git.exe but no pwd; symlinks need Developer Mode there.
  let bin = dirname(git);
  if (!win) {
    bin = fixtureRoot({});
    symlinkSync(git, `${bin}/git`);
  }
  const r = spawnSync(process.execPath, [fileURLToPath(new URL("./check-file-size.mjs", import.meta.url)), "--root", root], {
    encoding: "utf8",
    env: { ...process.env, PATH: bin },
  });
  assert.equal(r.status, 0, r.stdout + r.stderr);
});

test("the vendored cros-codecs copy is upstream's code, not ours: exempt (6B-2 Task 2)", () => {
  const r = gate(fixtureRoot({ "third_party/cros-codecs/src/codec/av1/parser.rs": lines(4048), "crates/a/src/codec/av1/parser.rs": lines(601) }));
  assert.equal(r.code, 1);
  assert.match(r.out, /crates\/a\/src\/codec\/av1\/parser\.rs: 601 lines/);
  assert.doesNotMatch(r.out, /third_party/);
});

test("hand-written C under crates/ is capped; libvpx's generated config and third_party/ are not (6B-2 Task 9)", () => {
  const r = gate(fixtureRoot({
    "crates/a/shim/big.c": lines(601),
    "crates/fin-vpx-sys/shim/fin_vpx.h": lines(601),
    "crates/fin-vpx-sys/config/x86_64-unknown-linux-gnu/vpx_dsp_rtcd.h": lines(953),
    "third_party/libvpx/vp9/x.c": lines(900),
  }));
  assert.equal(r.code, 1);
  assert.match(r.out, /crates\/a\/shim\/big\.c: 601 lines/);
  assert.match(r.out, /crates\/fin-vpx-sys\/shim\/fin_vpx\.h: 601 lines/);
  assert.doesNotMatch(r.out, /config|third_party/);
});

test("a .tsx file of the client and desktop packages is capped as source, its test as a test", () => {
  const r = gate(fixtureRoot({
    "apps/client/src/Editor.tsx": lines(601),
    "apps/desktop/src/window.test.tsx": lines(1501),
    "packages/client-core/src/Session.tsx": lines(600),
    "packages/client-core/src/session.test.tsx": lines(1500),
  }));
  assert.equal(r.code, 1);
  assert.deepEqual(r.out.trim().split("\n").sort(), ["apps/client/src/Editor.tsx: 601 lines > 600", "apps/desktop/src/window.test.tsx: 1501 lines > 1500"]);
});
