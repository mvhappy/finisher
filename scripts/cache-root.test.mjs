import { test } from "node:test";
import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ageCachePath, cacheRoot, isInside, repoRoot, toolsRoot } from "./cache-root.mjs";
import { targetRoot } from "./fetch-electron-ffmpeg.mjs";

const root = join(tmpdir(), "fin-cache-root-repo");
const outside = join(tmpdir(), "fin-cache-root-target");
const home = join(tmpdir(), "fin-cache-root-home");

test("the cache root follows CARGO_TARGET_DIR", () => {
  assert.equal(cacheRoot({ root, env: { CARGO_TARGET_DIR: outside, HOME: home } }), outside);
  assert.equal(ageCachePath("crate-age-cache.json", { root, env: { CARGO_TARGET_DIR: outside } }), join(outside, "crate-age-cache.json"));
  assert.equal(toolsRoot({ root, env: { CARGO_TARGET_DIR: outside } }), join(outside, "tools"));
  assert.equal(toolsRoot({ root, env: { CARGO_TARGET_DIR: outside, FIN_TOOLS_ROOT: home } }), home);
  assert.equal(targetRoot(root, { CARGO_TARGET_DIR: outside }), join(outside, "preview"));
  // A relative CARGO_TARGET_DIR is taken from the checkout, as cargo does.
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
      assert.equal(isInside(toolsRoot({ root: real, env: { ...env, FIN_TOOLS_ROOT: undefined } }), real), false);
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
});
