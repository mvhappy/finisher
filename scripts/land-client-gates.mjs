// The client gates in the merge queue (arch D49, #317): land-check.sh runs what preview.yml's
// client-gates job runs (the client-path and skew specs in headless Chromium, Electron and Electron
// with the open-codecs ffmpeg, then `check-client-gates.mjs --report`), on the queue machine,
// whenever land-plan.mjs selects them (`clientGates`).
//
//   node scripts/land-client-gates.mjs tools --cache <dir>   # land-check.sh's setup, before any step
//   node scripts/land-client-gates.mjs build                  # the "client-gates build" step
//   node scripts/land-client-gates.mjs run --cache <dir>      # the "client gates" step
//
// tools: what preview.yml installs, fetched once and kept, each checked the way CI checks it:
//   Playwright's chromium-headless-shell of the locked Playwright, under <cache>/ms-playwright
//   (`playwright install`, which keeps what it has; the revision is third_party/preview-tools.json's);
//   Electron's binary (its install.js, checked against its checksums.json; the zip is kept in
//   <cache>/electron); the open-codecs ffmpeg (fetch-electron-ffmpeg.mjs, SHA-256 checked, kept under
//   the target dir's `preview/`). Then the machine's part, which no script can fetch: lavapipe
//   (FIN_GPU=software) and every shared library the two shells load (`ldd`). Either missing exits
//   2, the land check's "the machine lacks a tool" code, naming the packages to install: never a
//   skip, and never this branch's fault.
// build: what the run reads, built beside the check's own builds (which it never rebuilds: `fin`,
//   fin-node, the wasm and its preview are the plan's steps before this one):
//   the fixture writer (`make_fixture`, as CI builds it); the harness page (build-preview.mjs);
//   the pinned previous client (build-skew-client.mjs: built once per pin and recipe, as CI keys
//   it, re-checked after; its old tree's target dir goes as in CI, other pins' builds go); the
//   servers one synthetic step ahead (build-skew-next.mjs, each class kept under a key of what CI's
//   cache keys it by plus the root manifest, cargo's config and third_party/, so a range that
//   changes none of it reuses them; their own target dirs stay, so a rebuild is incremental, and
//   count in the check's LAND_TARGET_MAX_GB). Below the skew builds' disk floor the step fails
//   naming the machine.
// run: Playwright on both specs with CI's FIN_REQUIRE_BROWSER=1 FIN_REQUIRE_BROWSER_GPU=1 (and the
//   check's FIN_GPU=software FIN_REQUIRE_GPU=1), no display (as CI), no retries (the config's 0 holds: nothing here
//   adds any), then `check-client-gates.mjs --report` on its JSON report, which fails on any skip,
//   failure, flaky result or step that did not run, in each shell. The step fails if either does,
//   and the land check never reruns it.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statfsSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { pnpmSync } from "./run-pnpm.mjs";

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
/** CI's env for both specs (preview.yml's client-gates job). */
export const RUN_ENV = Object.freeze({ FIN_REQUIRE_BROWSER: "1", FIN_REQUIRE_BROWSER_GPU: "1" });
/** What CI keys the servers one step ahead by (preview.yml, "Restore the servers one synthetic step ahead"). */
export const CI_SKEW_NEXT_INPUTS = Object.freeze([
  "Cargo.lock", "pnpm-lock.yaml", "rust-toolchain.toml", "crates", "packages/fin-node/package.json", "packages/fin-node/scripts",
  "scripts/build-skew-next.mjs", "scripts/build-wasm.mjs",
]);
/**
 * The land key's inputs: CI's, and what else the builds read (the root manifest's profiles and
 * patches, cargo's config, the vendored and submodule sources). CI's cache is evicted within days;
 * this one never is, so nothing they read may change under it.
 */
export const SKEW_NEXT_INPUTS = Object.freeze([...CI_SKEW_NEXT_INPUTS, "Cargo.toml", ".cargo", "third_party"]);
export const CLASSES = Object.freeze(["additive", "breaking"]);
/** Ubuntu 24.04 packages for the shells' libraries (preview.yml's apt line; Playwright's own list for the headless shell). */
export const LIB_PACKAGES = Object.freeze({
  "libgtk-3.so.0": "libgtk-3-0t64", "libnss3.so": "libnss3", "libnssutil3.so": "libnss3", "libsmime3.so": "libnss3", "libnspr4.so": "libnspr4",
  "libasound.so.2": "libasound2t64", "libgbm.so.1": "libgbm1", "libatk-1.0.so.0": "libatk1.0-0t64", "libatk-bridge-2.0.so.0": "libatk-bridge2.0-0t64",
  "libatspi.so.0": "libatspi2.0-0t64", "libcups.so.2": "libcups2t64", "libdrm.so.2": "libdrm2", "libxkbcommon.so.0": "libxkbcommon0",
  "libXcomposite.so.1": "libxcomposite1", "libXdamage.so.1": "libxdamage1", "libXfixes.so.3": "libxfixes3", "libXrandr.so.2": "libxrandr2",
  "libpango-1.0.so.0": "libpango-1.0-0", "libcairo.so.2": "libcairo2", "libdbus-1.so.3": "libdbus-1-3", "libexpat.so.1": "libexpat1",
  "libX11.so.6": "libx11-6", "libXext.so.6": "libxext6", "libxcb.so.1": "libxcb1", "libgio-2.0.so.0": "libglib2.0-0t64",
  "libglib-2.0.so.0": "libglib2.0-0t64", "libgobject-2.0.so.0": "libglib2.0-0t64", "libvulkan.so.1": "libvulkan1",
});
export const LAVAPIPE_DIRS = ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d", "/usr/local/share/vulkan/icd.d"];

/** A problem of the machine, not of the branch: the land check exits 2 for it. */
export class MachineLacks extends Error {}

/** Whether a lavapipe ICD file is in one of `dirs` (Mesa's `lvp_icd*.json`). */
export const lavapipeFound = (dirs = LAVAPIPE_DIRS) => dirs.some((d) => existsSync(d) && readdirSync(d).some((f) => /^lvp_icd.*\.json$/.test(f)));

/** The sonames `ldd`'s output reports as not found. */
export function missingLibs(lddOut) {
  return [...new Set([...lddOut.matchAll(/^\s*(\S+)\s+=>\s+not found\s*$/gm)].map((m) => m[1]))].sort();
}

/** The message for libraries a shell cannot load: the apt packages, when known. */
export function lacksMessage(what, libs) {
  const pkgs = [...new Set(libs.map((l) => LIB_PACKAGES[l]).filter(Boolean))].sort();
  const unknown = libs.filter((l) => !LIB_PACKAGES[l]);
  return `land-check: the queue machine lacks ${libs.join(", ")} (${what} loads them): ${pkgs.length ? `sudo apt-get install ${pkgs.join(" ")}` : "install them"}${unknown.length ? ` (and whatever ships ${unknown.join(", ")})` : ""}; not this branch's fault`;
}

/** The skew-next key: the git objects of SKEW_NEXT_INPUTS at HEAD, or null when one has local changes (no reuse then). */
export function skewNextKey(root, git = gitOut) {
  const dirty = git(root, ["status", "--porcelain", "--untracked-files=all", "--", ...SKEW_NEXT_INPUTS]);
  if (dirty === null || dirty.trim() !== "") return null;
  const ids = SKEW_NEXT_INPUTS.map((p) => `${p} ${git(root, ["rev-parse", `HEAD:${p}`])?.trim() ?? "-"}`);
  return createHash("sha256").update(ids.join("\n")).digest("hex");
}

/** The previous client's land key: the pin's commit and the recipe that built it (CI keys its cache by both). */
export const skewClientKey = (commit, recipe) => createHash("sha256").update(`${commit}\n`).update(recipe).digest("hex");

/** The step's verdict: the run's exit, else the report check's. */
export const verdict = (runStatus, reportStatus) => (runStatus !== 0 ? runStatus || 1 : reportStatus);

function gitOut(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  return r.status === 0 ? r.stdout : null;
}

function run(cmd, args, opts = {}) {
  console.log(`land-client-gates: ${cmd} ${args.join(" ")}`);
  const o = { cwd: ROOT, stdio: "inherit", ...opts };
  const r = cmd === "pnpm" ? pnpmSync(args, o) : spawnSync(cmd, args, o);
  if (r.error?.code === "ENOENT") throw new MachineLacks(`land-check: ${cmd} not found on PATH: the queue machine's environment is broken, not this branch`);
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed (${r.signal ?? `exit ${r.status}`})`);
}

const target = (env = process.env) => {
  if (!env.CARGO_TARGET_DIR) throw new Error("land-client-gates: CARGO_TARGET_DIR is not set (land-check.sh sets it)");
  return resolve(env.CARGO_TARGET_DIR);
};
const browsersPath = (cache) => join(resolve(cache), "ms-playwright");

/** The headless shell Playwright installed, at the pinned revision. */
export function headlessShell(cache, root = ROOT) {
  const rev = JSON.parse(readFileSync(join(root, "third_party/preview-tools.json"), "utf8")).chromiumRevision.revision;
  const dir = join(browsersPath(cache), `chromium_headless_shell-${rev}`);
  const exe = process.platform === "linux" ? join(dir, "chrome-headless-shell-linux64", "chrome-headless-shell") : null;
  return { rev, dir, exe };
}

function electronExe(root = ROOT) {
  return createRequire(join(root, "packages/preview/package.json"))("electron");
}

/** Throws MachineLacks when `exe` cannot load a library; an error when ldd cannot read it. */
export function checkLibs(what, exe, ldd = (f) => spawnSync("ldd", [f], { encoding: "utf8" })) {
  if (!exe || !existsSync(exe)) throw new Error(`land-client-gates: ${what} is not at ${exe}`);
  const r = ldd(exe);
  if (r.error?.code === "ENOENT") throw new MachineLacks("land-check: ldd not found on PATH: the queue machine's environment is broken, not this branch");
  const libs = missingLibs(`${r.stdout ?? ""}\n${r.stderr ?? ""}`);
  if (libs.length) throw new MachineLacks(lacksMessage(what, libs));
  if (r.error || r.status !== 0) throw new Error(`land-client-gates: ldd ${exe} failed (${r.error?.message ?? `exit ${r.status}`}): ${(r.stderr ?? "").trim()}`);
}

/** Setup: the browsers, Electron, ffmpeg, then the machine's libraries and lavapipe. */
export function tools({ cache, env = process.env }) {
  const pwEnv = { ...env, PLAYWRIGHT_BROWSERS_PATH: browsersPath(cache) };
  run("pnpm", ["--filter", "@finisher/preview", "exec", "playwright", "install", "chromium-headless-shell"], { env: pwEnv });
  const shell = headlessShell(cache);
  if (!existsSync(shell.dir)) throw new Error(`land-client-gates: playwright installed no chromium_headless_shell-${shell.rev} (third_party/preview-tools.json's revision) under ${browsersPath(cache)}`);
  run(process.execPath, ["packages/preview/node_modules/electron/install.js"], { env: { ...env, electron_config_cache: join(resolve(cache), "electron") } });
  run(process.execPath, ["scripts/fetch-electron-ffmpeg.mjs"], { env });
  if (process.platform !== "linux") return;
  if (!lavapipeFound())
    throw new MachineLacks("land-check: the queue machine lacks lavapipe (FIN_GPU=software; the server frames render on it): sudo apt-get install mesa-vulkan-drivers libvulkan1; not this branch's fault");
  checkLibs("Playwright's chromium-headless-shell", shell.exe);
  checkLibs("Electron", electronExe());
  console.log(`land-client-gates: tools ready (chromium-headless-shell r${shell.rev}, Electron ${electronExe()})`);
}

/** The previous client: built once per pin and recipe (its lockfile's packages fetched first, as CI does); other pins go. */
function buildSkewClient(env) {
  const pin = JSON.parse(readFileSync(join(ROOT, "third_party/skew-client.json"), "utf8"));
  const dir = join(target(env), "skew-client");
  const key = pin.commit ? skewClientKey(pin.commit, readFileSync(join(ROOT, "scripts/build-skew-client.mjs"))) : null;
  const keyFile = pin.commit ? join(dir, pin.commit, "land-key") : null;
  // Built by another recipe (or before the key existed): build-skew-client.mjs only re-checks a
  // finished build, so it goes, worktree and all.
  if (pin.commit && existsSync(join(dir, pin.commit, "built.json")) && (!existsSync(keyFile) || readFileSync(keyFile, "utf8").trim() !== key)) {
    run(process.execPath, ["scripts/build-skew-client.mjs", "--clean"], { env });
  }
  if (pin.commit && !existsSync(join(dir, pin.commit, "built.json"))) {
    freeDisk(dir, env);
    const lock = mkdtempSync(join(tmpdir(), "fin-skew-lock-"));
    try {
      for (const f of ["pnpm-lock.yaml", "pnpm-workspace.yaml"]) {
        const r = spawnSync("git", ["show", `${pin.commit}:${f}`], { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28 });
        if (r.status !== 0) throw new Error(`git show ${pin.commit}:${f} failed: ${r.stderr}`);
        writeFileSync(join(lock, f), r.stdout);
      }
      run("pnpm", ["fetch", "--loglevel", "error"], { cwd: lock, env });
    } finally {
      rmSync(lock, { recursive: true, force: true });
    }
  }
  run(process.execPath, ["scripts/build-skew-client.mjs"], { env });
  if (keyFile && existsSync(join(dir, pin.commit, "built.json"))) writeFileSync(keyFile, `${key}\n`);
  if (!existsSync(dir)) return;
  for (const name of readdirSync(dir)) {
    const at = join(dir, name);
    if (name === pin.commit) rmSync(join(at, "target"), { recursive: true, force: true });
    else {
      if (existsSync(join(at, "src"))) spawnSync("git", ["worktree", "remove", "--force", join(at, "src")], { cwd: ROOT });
      rmSync(at, { recursive: true, force: true });
    }
  }
  spawnSync("git", ["worktree", "prune"], { cwd: ROOT });
}

/**
 * The skew builds' own floor (FIN_SKEW_MIN_FREE_GB, default 25), checked first so a full disk reads
 * as the machine's problem (the builds' own refusal names no culprit).
 */
export function freeDisk(dir, env = process.env, statfs = statfsSync) {
  let at = resolve(dir);
  while (!existsSync(at)) at = dirname(at);
  const s = statfs(at);
  const gb = Math.floor((Number(s.bavail) * Number(s.bsize)) / 2 ** 30);
  const floor = Number(env.FIN_SKEW_MIN_FREE_GB ?? 25);
  if (gb < floor) throw new Error(`land-check: the queue machine has only ${gb} GB free at ${at} (the skew builds need ${floor}): free space on it; not this branch's fault`);
}

/** The servers one synthetic step ahead, each class rebuilt only when what it is built from changed. */
export function buildSkewNext({ env = process.env, key = skewNextKey(ROOT), runStep = run } = {}) {
  for (const cls of CLASSES) {
    const dir = join(target(env), "skew-next", cls);
    const keyFile = join(dir, "land-key");
    const built = existsSync(join(dir, "addon")) && existsSync(join(dir, "client", "wasm"));
    if (key !== null && built && existsSync(keyFile) && readFileSync(keyFile, "utf8").trim() === key) {
      console.log(`land-client-gates: skew-next ${cls}: kept (its inputs are unchanged)`);
      continue;
    }
    rmSync(keyFile, { force: true });
    if (runStep === run) freeDisk(dir, env);
    runStep(process.execPath, ["scripts/build-skew-next.mjs", "--class", cls], { env });
    if (key !== null) writeFileSync(keyFile, `${key}\n`);
  }
}

/** The run's builds. `fin` comes from the plan's rust build (a `-p fin` build here could relink it with other features). */
export function build({ env = process.env }) {
  const fin = join(target(env), "release", process.platform === "win32" ? "fin.exe" : "fin");
  if (!existsSync(fin)) throw new Error(`land-client-gates: ${fin} is missing: the plan's rust build step builds it before this one`);
  run("cargo", ["build", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture"], { env });
  run(process.execPath, ["scripts/build-preview.mjs"], { env });
  buildSkewClient(env);
  buildSkewNext({ env });
}

/**
 * The run's environment: CI's REQUIRE variables, the cached browsers, the report path, and no
 * display (CI has none; with one, fixtures.ts would put Electron on it instead of headless Ozone).
 */
export function runEnv(env, cache, report) {
  const out = { ...env, ...RUN_ENV, PLAYWRIGHT_BROWSERS_PATH: browsersPath(cache), PLAYWRIGHT_JSON_OUTPUT_NAME: report };
  delete out.DISPLAY;
  delete out.WAYLAND_DISPLAY;
  return out;
}

/** Both specs in every shell, then the report check; its exit status. */
export function runGates({ cache, env = process.env }) {
  const dir = mkdtempSync(join(tmpdir(), "fin-client-gates-"));
  const report = join(dir, "client-gates.json");
  try {
    const pwEnv = runEnv(env, cache, report);
    // CI's `pnpm --filter @finisher/preview harness client-path skew`, without the harness script's
    // build-preview.mjs (the build step ran it; a rewrite here would race the vitest beside this step).
    const args = ["--filter", "@finisher/preview", "exec", "playwright", "test", "-c", "harness/playwright.config.ts", "client-path", "skew", "--reporter=list,json"];
    console.log(`land-client-gates: pnpm ${args.join(" ")}`);
    const pw = pnpmSync(args, { cwd: ROOT, stdio: "inherit", env: pwEnv });
    const rc = pw.error ? 1 : (pw.status ?? 1);
    const chk = existsSync(report) ? spawnSync(process.execPath, ["scripts/check-client-gates.mjs", "--report", report], { cwd: ROOT, stdio: "inherit" }) : null;
    if (!chk) console.log(`land-client-gates: Playwright wrote no report at ${report}`);
    return verdict(rc, chk ? (chk.status ?? 1) : 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function arg(argv, name) {
  const i = argv.indexOf(name);
  return i === -1 ? undefined : argv[i + 1];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [cmd] = process.argv.slice(2);
  const cache = arg(process.argv, "--cache");
  try {
    if ((cmd === "tools" || cmd === "run") && !cache) throw new Error(`land-client-gates: ${cmd} needs --cache <dir>`);
    if (cmd === "tools") tools({ cache });
    else if (cmd === "build") build({});
    else if (cmd === "run") process.exitCode = runGates({ cache });
    else throw new Error("usage: node scripts/land-client-gates.mjs tools|build|run [--cache <dir>]");
  } catch (e) {
    console.error(e.message);
    process.exitCode = e instanceof MachineLacks ? 2 : 1;
  }
}
