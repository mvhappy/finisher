import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ageCachePath, cacheRoot, checkoutId, isInside, repoRoot, wasmBindgenRoot } from "./cache-root.mjs";
import { writeCache } from "./check-crate-age.mjs";
import { renameSync as renameReal } from "node:fs";
import { checkoutTarget, targetRoot } from "./fetch-electron-ffmpeg.mjs";

const root = join(tmpdir(), "fin-cache-root-repo");
const outside = join(tmpdir(), "fin-cache-root-target");
const home = join(tmpdir(), "fin-cache-root-home");

test("the cache root follows CARGO_TARGET_DIR", () => {
  assert.equal(cacheRoot({ root, env: { CARGO_TARGET_DIR: outside, HOME: home } }), outside);
  assert.equal(ageCachePath("crate-age-cache.json", { root, env: { CARGO_TARGET_DIR: outside } }), join(outside, "crate-age-cache.json"));
  assert.equal(wasmBindgenRoot({ root, env: { CARGO_TARGET_DIR: outside }, version: "0.2.129" }), join(outside, "tools", "wasm-bindgen-0.2.129"));
  assert.equal(wasmBindgenRoot({ root, env: { CARGO_TARGET_DIR: outside, FIN_TOOLS_ROOT: home }, version: "0.2.129" }), home);
  assert.equal(targetRoot(root, { CARGO_TARGET_DIR: outside }), join(outside, "preview"));
  // CARGO_TARGET_DIR belongs to one checkout: no per-checkout part.
  assert.equal(checkoutTarget(root, { CARGO_TARGET_DIR: outside }), join(outside, "preview"));
  // A relative CARGO_TARGET_DIR is taken from the checkout's root, as scripts/e2e/lib.mjs
  // takes it (cargo takes it from the working directory).
  assert.equal(cacheRoot({ root, env: { CARGO_TARGET_DIR: "../fin-cache-root-target" } }), outside);
});

test("without CARGO_TARGET_DIR the cache root is the user cache dir", () => {
  const env = { HOME: home, LOCALAPPDATA: join(home, "AppData", "Local") };
  assert.equal(cacheRoot({ root, env, platform: "darwin" }), join(home, "Library", "Caches", "finisher"));
  assert.equal(cacheRoot({ root, env, platform: "linux" }), join(home, ".cache", "finisher"));
  assert.equal(cacheRoot({ root, env, platform: "win32" }), join(home, "AppData", "Local", "finisher"));
  assert.equal(cacheRoot({ root, env: { ...env, XDG_CACHE_HOME: join(home, "xdg") }, platform: "linux" }), join(home, "xdg", "finisher"));
  assert.equal(cacheRoot({ root, env: { ...env, XDG_CACHE_HOME: "relative" }, platform: "linux" }), join(home, ".cache", "finisher"));
});

test("the cache root is never inside the checkout", () => {
  const real = repoRoot();
  const cases = [
    { CARGO_TARGET_DIR: join(real, "target"), HOME: home },
    { CARGO_TARGET_DIR: "target", HOME: home },
    { CARGO_TARGET_DIR: join(real, "target"), XDG_CACHE_HOME: join(real, ".cache"), HOME: join(real, "home") },
    { HOME: home },
    {},
    process.env,
  ];
  for (const env of cases) {
    for (const platform of ["darwin", "linux", "win32"]) {
      const at = cacheRoot({ root: real, env, platform });
      assert.equal(isInside(at, real), false, `${JSON.stringify(env.CARGO_TARGET_DIR)} on ${platform}: ${at}`);
      assert.equal(isInside(ageCachePath("npm-age-cache.json", { root: real, env }), real), false);
      assert.equal(isInside(wasmBindgenRoot({ root: real, env: { ...env, FIN_TOOLS_ROOT: undefined }, version: "1" }), real), false);
    }
  }
  // A target dir inside the checkout is skipped for the next candidate.
  assert.equal(cacheRoot({ root: real, env: { CARGO_TARGET_DIR: join(real, "target"), HOME: home }, platform: "linux" }), join(home, ".cache", "finisher"));
});

test("isInside", () => {
  assert.equal(isInside(root, root), true);
  assert.equal(isInside(join(root, "target"), root), true);
  assert.equal(isInside(`${root}-target`, root), false);
  assert.equal(isInside(join(root, ".."), root), false);
  // A child folder whose name starts with two dots is inside.
  assert.equal(isInside(join(root, "..x"), root), true);
  assert.equal(isInside(join(root, "..x", "y"), root), true);
});

test("a CARGO_TARGET_DIR linked into the checkout counts as inside", () => {
  const base = mkdtempSync(join(tmpdir(), "fin-cache-link-"));
  try {
    const repo = join(base, "repo");
    mkdirSync(join(repo, "target"), { recursive: true });
    const link = join(base, "target-link");
    symlinkSync(join(repo, "target"), link, "dir");
    assert.equal(isInside(link, repo), true);
    assert.equal(isInside(join(link, "not-made-yet"), repo), true);
    const env = { CARGO_TARGET_DIR: link, HOME: home };
    assert.equal(cacheRoot({ root: repo, env, platform: "linux" }), join(home, ".cache", "finisher"));
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("wasm-bindgen gets one root per locked version", () => {
  const env = { HOME: home };
  const a = wasmBindgenRoot({ root, env, version: "0.2.129" });
  const b = wasmBindgenRoot({ root, env, version: "0.2.130" });
  assert.notEqual(a, b);
  assert.ok(a.endsWith(join("tools", "wasm-bindgen-0.2.129")), a);
});

test("a shared cache root gives each checkout its own Electron copy and results", () => {
  const env = { HOME: home };
  const other = join(tmpdir(), "fin-cache-root-repo-2");
  const mine = checkoutTarget(root, env);
  assert.notEqual(mine, checkoutTarget(other, env));
  assert.equal(mine, join(cacheRoot({ root, env }), "preview", checkoutId(root)));
  // The verified ffmpeg library stays shared.
  assert.equal(targetRoot(root, env), targetRoot(other, env));
  // FIN_PREVIEW_TARGET is the caller's own: used as given.
  assert.equal(checkoutTarget(root, { ...env, FIN_PREVIEW_TARGET: outside }), outside);
});

test("writeCache retries a busy rename once and leaves no temp file when it fails", () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-cache-write-"));
  try {
    const path = join(dir, "c.json");
    let calls = 0;
    const busyOnce = (from, to) => {
      calls += 1;
      if (calls === 1) throw Object.assign(new Error("busy"), { code: "EBUSY" });
      return renameReal(from, to);
    };
    writeCache(path, { a: 1 }, busyOnce);
    assert.equal(calls, 2);
    assert.deepEqual(JSON.parse(readFileSync(path, "utf8")), { a: 1 });
    const busy = () => {
      throw Object.assign(new Error("perm"), { code: "EPERM" });
    };
    assert.throws(() => writeCache(path, { a: 2 }, busy), /perm/);
    assert.deepEqual(readdirSync(dir), ["c.json"]);
    assert.ok(existsSync(path));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
