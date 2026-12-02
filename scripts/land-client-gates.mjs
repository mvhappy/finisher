// The client gates in the merge queue (arch D49, #317): land-check.sh runs what preview.yml's
// client-gates job runs (the client-path and skew specs in headless Chromium, Electron and Electron
// with the open-codecs ffmpeg, then `check-client-gates.mjs --report`), on the queue machine,
// whenever land-plan.mjs selects them (`clientGates`).
//
//   node scripts/land-client-gates.mjs tools --cache <dir>   # land-check.sh's setup, before any step
//   node scripts/land-client-gates.mjs gates --cache <dir>   # the "client gates" step, in the tests group
//
// tools: what preview.yml installs, fetched once and kept, each checked the way CI checks it:
//   Playwright's chromium-headless-shell of the locked Playwright, under <cache>/ms-playwright
//   (`playwright install`, which keeps what it has; the revision is third_party/preview-tools.json's);
//   Electron's binary (its install.js, checked against its checksums.json; the zip is kept in
//   <cache>/electron); the open-codecs ffmpeg (fetch-electron-ffmpeg.mjs, SHA-256 checked). Then the
//   machine's part, which no script can fetch: lavapipe (FIN_GPU=software) and every shared library
//   the two shells load (`ldd`). Either missing exits 75 (EX_TEMPFAIL), the land check's "the machine
//   is not fit" code, naming the packages to install: never a skip, and never this branch's fault.
// gates: beside the Rust tests and vitest (the plan's tests group), so its cargo work has its own
//   target dir, `<CARGO_TARGET_DIR>/client-gates` (gatesTarget): the check's own never sees a
//   lock or a rebuild from it, and its builds use LAND_CLIENT_GATES_JOBS (default 4) of the
//   machine's cores. It reads what the plan built before the group (`fin`, linked in from the
//   check's target; fin-node's two builds; the wasm), builds the fixture writer (`make_fixture`, as
//   CI builds it, and as the harness then finds it) and the harness page (build-preview.mjs; it
//   keeps dist/wasm, the one part vitest reads), and takes the skew builds (the pinned previous
//   client, the servers one synthetic step ahead) from land-skew-cache.mjs: keyed by the pins and
//   their recipe, so a batch that changes Rust reuses them, when they were built from a commit
//   that landed and export what this tree's builds export (acceptEntry); a miss builds them (the old tree
//   installed online, so this machine's pnpm can check its packages' age), below the skew builds'
//   disk floor failing as the machine's problem (exit 75, as build-skew-next.mjs's own refusal does). Then Playwright on both specs with CI's
//   FIN_REQUIRE_BROWSER=1 FIN_REQUIRE_BROWSER_GPU=1 (and the check's FIN_GPU=software
//   FIN_REQUIRE_GPU=1), no display (as CI), no retries (the config's 0 holds: nothing here adds
//   any), then `check-client-gates.mjs --report` on its JSON report, which fails on any skip,
//   failure, flaky result or step that did not run, in each shell. The step fails if either does,
//   and the land check never reruns it.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statfsSync, symlinkSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { MACHINE_FAULT_EXIT } from "./build-skew-next.mjs";
import { CacheFault, CLASSES as SKEW_CLASSES, jsSurface, restoreOrBuild, skewKey } from "./land-skew-cache.mjs";

/** The skew cache's dir under the check's cache: one per cache protocol, so no two revisions of it share a dir (#1047). */
export const SKEW_CACHE_DIR = "skew3";
import { pnpmSync } from "./run-pnpm.mjs";

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
/** CI's env for both specs (preview.yml's client-gates job). */
export const RUN_ENV = Object.freeze({ FIN_REQUIRE_BROWSER: "1", FIN_REQUIRE_BROWSER_GPU: "1" });
export const CLASSES = SKEW_CLASSES;
/** Cargo jobs of the step's builds, beside the Rust tests and vitest (LAND_CLIENT_GATES_JOBS). */
export const DEFAULT_JOBS = 4;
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

/** A problem of the machine, not of the branch: the step exits 75 (MACHINE_FAULT_EXIT) for it, and the land check requeues. */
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

/** The step's verdict: the run's exit, else the report check's. */
export const verdict = (runStatus, reportStatus) => (runStatus !== 0 ? runStatus || 1 : reportStatus);

const took = (start) => {
  const s = Math.round((Date.now() - start) / 1000);
  return `${Math.floor(s / 60)}m${String(s % 60).padStart(2, "0")}s`;
};

/** Runs a step's command, inheriting its output; throws MachineLacks for a missing command or a child that exits 75, an Error for any other failure. */
export function run(cmd, args, opts = {}) {
  console.log(`land-client-gates: ${cmd} ${args.join(" ")}`);
  const o = { cwd: ROOT, stdio: "inherit", ...opts };
  const start = Date.now();
  const r = cmd === "pnpm" ? pnpmSync(args, o) : spawnSync(cmd, args, o);
  console.log(`land-client-gates: took ${took(start)}: ${basename(cmd)} ${args.slice(0, 2).join(" ")}`);
  if (r.error?.code === "ENOENT") throw new MachineLacks(`land-check: ${cmd} not found on PATH: the queue machine's environment is broken, not this branch`);
  if (r.error) throw r.error;
  // A child that says the machine is not fit (build-skew-next.mjs's disk floor) is still the machine's, not a failure of this step.
  if (r.status === MACHINE_FAULT_EXIT) throw new MachineLacks(`land-check: ${basename(cmd)} ${args.slice(0, 2).join(" ")} reported the machine is not fit for it (exit ${MACHINE_FAULT_EXIT}; see its output above); not this branch's fault`);
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed (${r.signal ?? `exit ${r.status}`})`);
}

const target = (env = process.env) => {
  if (!env.CARGO_TARGET_DIR) throw new Error("land-client-gates: CARGO_TARGET_DIR is not set (land-check.sh sets it)");
  return resolve(env.CARGO_TARGET_DIR);
};
const browsersPath = (cache) => join(resolve(cache), "ms-playwright");
/** The step's own target dir, inside the check's (its size counts in LAND_TARGET_MAX_GB; `cargo clean` takes it too). */
export const gatesTarget = (env = process.env) => join(target(env), "client-gates");
/** The environment of the step's builds and run: its own target dir, its share of the cores. */
export function gatesEnv(env = process.env) {
  const jobs = Number(env.LAND_CLIENT_GATES_JOBS ?? DEFAULT_JOBS);
  if (!Number.isInteger(jobs) || jobs < 1) throw new Error(`land-client-gates: LAND_CLIENT_GATES_JOBS=${env.LAND_CLIENT_GATES_JOBS} is not a positive integer`);
  return { ...env, CARGO_TARGET_DIR: gatesTarget(env), CARGO_BUILD_JOBS: String(jobs) };
}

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
  run(process.execPath, ["scripts/fetch-electron-ffmpeg.mjs"], { env: gatesEnv(env) });
  if (process.platform !== "linux") return;
  if (!lavapipeFound())
    throw new MachineLacks("land-check: the queue machine lacks lavapipe (FIN_GPU=software; the server frames render on it): sudo apt-get install mesa-vulkan-drivers libvulkan1; not this branch's fault");
  checkLibs("Playwright's chromium-headless-shell", shell.exe);
  checkLibs("Electron", electronExe());
  console.log(`land-client-gates: tools ready (chromium-headless-shell r${shell.rev}, Electron ${electronExe()})`);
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
  if (gb < floor) throw new MachineLacks(`land-check: the queue machine has only ${gb} GB free at ${at} (the skew builds need ${floor}): free space on it; not this branch's fault`);
}

/** The exported names of a napi addon (`name`, and `Class.member` of its classes), read in a child node. */
export function addonSurface(file) {
  const code = `const m = require(process.argv[1]); const out = [];
for (const [k, v] of Object.entries(m)) { out.push(k); if (typeof v === "function" && v.prototype) for (const p of Object.getOwnPropertyNames(v.prototype)) if (p !== "constructor") out.push(k + "." + p); }
console.log(JSON.stringify(out.sort()));`;
  const r = spawnSync(process.execPath, ["-e", code, file], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`land-client-gates: cannot load ${file}: ${(r.stderr ?? "").trim().split("\n").at(-1)}`);
  return JSON.parse(r.stdout);
}

const nodeFile = (dir) => (existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith(".node")).map((f) => join(dir, f)) : []);
const differ = (a, b) => {
  const [x, y] = [new Set(a), new Set(b)];
  const d = [...[...x].filter((n) => !y.has(n)).map((n) => `-${n}`), ...[...y].filter((n) => !x.has(n)).map((n) => `+${n}`)];
  return d.length ? d.slice(0, 5).join(" ") + (d.length > 5 ? ` … ${d.length - 5} more` : "") : null;
};

/**
 * Whether commit `c` has landed: it is LAND_BASE (the target before this check, which land-check.sh
 * exports) or an ancestor of it. Not HEAD: a check's HEAD descends from batches still being checked,
 * whose builds must not serve before they land. No base: nothing counts as landed.
 */
const landedIn = (root, base) => (c) => Boolean(base) && spawnSync("git", ["merge-base", "--is-ancestor", c, base], { cwd: root }).status === 0;

/** Whether a cache entry was built from a commit that has landed (prune keeps those first). */
export function landedEntry({ root = ROOT, base = process.env.LAND_BASE, isAncestor = landedIn(root, base) } = {}) {
  return (stamp) => Boolean(stamp?.builtFrom) && isAncestor(stamp.builtFrom);
}

/**
 * The export surface of this tree's own builds (made before the tests group): the production
 * addon's and the wasm bindings'. It is part of the skew cache's key, so a landed change to either
 * is a new key, never a key whose entries this tree's JS cannot load (#1047 review).
 */
export function exportFingerprint({ root = ROOT, surface = addonSurface } = {}) {
  const own = nodeFile(join(root, "packages/fin-node"));
  const glue = join(root, "packages/preview/dist/wasm/fin_wasm.js");
  const addon = own.length === 1 ? surface(own[0]).join(" ") : `${own.length} addons`;
  const js = existsSync(glue) ? jsSurface(readFileSync(glue, "utf8")).join(" ") : "no wasm bindings";
  return `addon ${addon}\nwasm ${js}`;
}

/** Whether this check is the merge queue's runner (land-runner exports LAND_ENTRIES; a presubmit sets LAND_PRESUBMIT_RESULT): only it writes the skew cache. */
export const writesCache = (env) => Boolean(env.LAND_ENTRIES) && !env.LAND_PRESUBMIT_RESULT;

/**
 * Whether a cache entry may serve this tree (land-skew-cache.mjs `accept`): built from a commit that
 * has landed (LAND_BASE or an ancestor of it), and its addon and wasm bindings export what this tree's own
 * builds (made before the tests group) export, since this tree's JS loads them.
 */
export function acceptEntry({ root = ROOT, base = process.env.LAND_BASE, isAncestor = landedIn(root, base), surface = addonSurface } = {}) {
  return (entry, stamp) => {
    if (!stamp?.builtFrom) return "it names no commit it was built from";
    if (!isAncestor(stamp.builtFrom)) return `it was built from ${stamp.builtFrom.slice(0, 12)}, which has not landed (not LAND_BASE or an ancestor of it)`;
    const own = nodeFile(join(root, "packages/fin-node"));
    if (own.length !== 1) return `packages/fin-node holds ${own.length} .node files, not this tree's one production addon`;
    const glue = join(root, "packages/preview/dist/wasm/fin_wasm.js");
    if (!existsSync(glue)) return `${glue} is missing (the plan's wasm build makes it)`;
    const [wantAddon, wantJs] = [surface(own[0]), jsSurface(readFileSync(glue, "utf8"))];
    for (const cls of CLASSES) {
      const cached = nodeFile(join(entry, "skew-next", cls, "addon"));
      if (cached.length !== 1) return `the ${cls} addon dir holds ${cached.length} .node files`;
      const a = differ(surface(cached[0]), wantAddon);
      if (a) return `the cached ${cls} addon exports differ from this tree's (${a})`;
      const js = differ(jsSurface(readFileSync(join(entry, "skew-next", cls, "client", "wasm", "fin_wasm.js"), "utf8")), wantJs);
      if (js) return `the cached ${cls} wasm bindings differ from this tree's (${js})`;
    }
    return null;
  };
}

/**
 * The step's builds, in its own target dir: `fin` linked from the check's (a `-p fin` build could
 * relink it with other features), the fixture writer, the harness page, the skew builds (cached).
 */
export function prepare({ cache, env = process.env, runStep = run, skew = restoreOrBuild, accept = acceptEntry(), landed = landedEntry(), key = () => skewKey(ROOT, { extra: exportFingerprint() }) }) {
  const own = gatesEnv(env);
  const exe = process.platform === "win32" ? "fin.exe" : "fin";
  const fin = join(target(env), "release", exe);
  if (!existsSync(fin)) throw new Error(`land-client-gates: ${fin} is missing: the plan's rust build step builds it before the tests group`);
  mkdirSync(join(own.CARGO_TARGET_DIR, "release"), { recursive: true });
  rmSync(join(own.CARGO_TARGET_DIR, "release", exe), { force: true });
  symlinkSync(fin, join(own.CARGO_TARGET_DIR, "release", exe));
  runStep("cargo", ["build", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture"], { env: own });
  runStep(process.execPath, ["scripts/build-preview.mjs"], { env: own });
  const pin = JSON.parse(readFileSync(join(ROOT, "third_party/skew-client.json"), "utf8"));
  const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: ROOT, encoding: "utf8" }).stdout?.trim() || null;
  const start = Date.now();
  let freed = false;
  const roomFirst = () => freed || (freeDisk(own.CARGO_TARGET_DIR, own), (freed = true));
  let out;
  try {
    out = skew({
      root: ROOT, cacheDir: join(resolve(cache), SKEW_CACHE_DIR), target: own.CARGO_TARGET_DIR, commit: pin.commit, builtFrom: head, accept, landed,
      write: writesCache(env), keys: { next: key() },
      buildClient: () => {
        roomFirst();
        runStep(process.execPath, ["scripts/build-skew-client.mjs", "--clean"], { env: own });
        // Online (CI seeds the store and installs offline): this machine's pnpm checks each package's
        // release age, which needs metadata that `pnpm fetch` does not cache (ERR_PNPM_NO_OFFLINE_META).
        runStep(process.execPath, ["scripts/build-skew-client.mjs"], { env: { ...own, FIN_SKEW_CLIENT_ONLINE: "1" } });
      },
      buildNext: () => {
        roomFirst();
        for (const cls of CLASSES) runStep(process.execPath, ["scripts/build-skew-next.mjs", "--class", cls], { env: own });
      },
      // The builds' own trees (the old tree's worktree, the feature builds' target dirs) go once stored.
      cleanup: () => {
        runStep(process.execPath, ["scripts/build-skew-client.mjs", "--clean"], { env: own });
        rmSync(join(own.CARGO_TARGET_DIR, "skew-next"), { recursive: true, force: true });
      },
    });
  } catch (e) {
    // The cache's disk or lock: the machine's fault (exit 75, the check requeues), not the branch's.
    if (e instanceof CacheFault) throw new MachineLacks(e.message);
    throw e;
  }
  console.log(`land-client-gates: took ${took(start)}: the skew builds (restored or built)`);
  return out;
}

/** Each project's time per spec file in a Playwright JSON report: ["<project> <spec>: <n> tests, <time>"]. */
export function projectTimes(report) {
  const sums = new Map();
  const walk = (suite) => {
    for (const spec of suite.specs ?? []) {
      for (const t of spec.tests ?? []) {
        const key = `${t.projectName} ${basename(spec.file ?? suite.file ?? "?")}`;
        const ms = (t.results ?? []).reduce((a, r) => a + (r.duration ?? 0), 0);
        const [n, sum] = sums.get(key) ?? [0, 0];
        sums.set(key, [n + 1, sum + ms]);
      }
    }
    for (const s of suite.suites ?? []) walk(s);
  };
  for (const s of report.suites ?? []) walk(s);
  return [...sums].sort(([a], [b]) => a.localeCompare(b)).map(([k, [n, ms]]) => `${k}: ${n} tests, ${(ms / 1000).toFixed(1)}s`);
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

/** Both specs in every shell, then the report check; its exit status (`pw`, `check`: for the tests). */
export function runGates({
  cache, env = process.env,
  pw = (args, opts) => pnpmSync(args, opts),
  check = (report) => spawnSync(process.execPath, ["scripts/check-client-gates.mjs", "--report", report], { cwd: ROOT, stdio: "inherit" }),
}) {
  const dir = mkdtempSync(join(tmpdir(), "fin-client-gates-"));
  const report = join(dir, "client-gates.json");
  try {
    const pwEnv = runEnv(env, cache, report);
    // CI's `pnpm --filter @finisher/preview harness client-path skew`, without the harness script's
    // build-preview.mjs (prepare() ran it).
    const args = ["--filter", "@finisher/preview", "exec", "playwright", "test", "-c", "harness/playwright.config.ts", "client-path", "skew", "--reporter=list,json"];
    console.log(`land-client-gates: pnpm ${args.join(" ")}`);
    const start = Date.now();
    const r = pw(args, { cwd: ROOT, stdio: "inherit", env: pwEnv });
    const rc = r.error ? 1 : (r.status ?? 1);
    console.log(`land-client-gates: took ${took(start)}: Playwright`);
    try {
      for (const l of projectTimes(JSON.parse(readFileSync(report, "utf8")))) console.log(`land-client-gates:   ${l}`);
    } catch {
      // No report or an unreadable one: the check below fails on it.
    }
    const chk = existsSync(report) ? check(report) : null;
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
    if (!cache) throw new Error(`land-client-gates: ${cmd ?? "a command"} needs --cache <dir>`);
    if (cmd === "tools") tools({ cache });
    else if (cmd === "gates") {
      prepare({ cache });
      process.exitCode = runGates({ cache, env: gatesEnv() });
    } else throw new Error("usage: node scripts/land-client-gates.mjs tools|gates --cache <dir>");
  } catch (e) {
    console.error(e.message);
    process.exitCode = e instanceof MachineLacks ? MACHINE_FAULT_EXIT : 1;
  }
}
