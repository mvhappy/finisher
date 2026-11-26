// Crate-age gate (supply-chain rule): every crate in Cargo.lock, and in each committed
// `crates/*/fuzz/Cargo.lock` (the nightly fuzz targets are outside the workspace and resolve
// on their own), must have been published at least N days ago (default 7). Needs network access (crates.io API), so it is NOT part of
// `pnpm gates`; run it with `pnpm check:crate-age` before merging dependency changes.
//
//   node scripts/check-crate-age.mjs [--days N] [--delay-ms MS] [--root DIR]
//
// Publication dates never change, so every answer is cached in `crate-age-cache.json` under the
// cache root (scripts/cache-root.mjs: `CARGO_TARGET_DIR`, else the user cache dir, never the
// checkout); only new name@version pairs hit the network, about one request per second.
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { ageCachePath } from "./cache-root.mjs";
import { ALLOW_FILE, loadAllow } from "./dep-age-allow.mjs";

export const DEFAULT_MIN_DAYS = 7;
export const DEFAULT_DELAY_MS = 1000;
const DAY_MS = 86_400_000;
const CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index";
const USER_AGENT = "finisher-crate-age-check";

/** Registry packages of a Cargo.lock as `{name, version}` (path, git and other-registry
 * packages are not crates.io publications and are skipped), sorted and de-duplicated. */
export function parseLock(text) {
  const out = new Map();
  for (const block of text.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const name = block.match(/^name = "([^"]+)"/m)?.[1];
    const version = block.match(/^version = "([^"]+)"/m)?.[1];
    const source = block.match(/^source = "([^"]+)"/m)?.[1];
    if (name && version && source === CRATES_IO) out.set(`${name}@${version}`, { name, version });
  }
  return [...out.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
}

/** Exact pins (`= "=x.y.z"` or `version = "=x.y.z"`) of the `[workspace.dependencies]` table of
 * a root `Cargo.toml`: a crate pinned there before any member takes it is not in Cargo.lock yet
 * (8C Task 1 pins `ort` ahead of the crate that links it), but its age is checked all the same. */
export function workspacePins(toml) {
  const out = [];
  let inTable = false;
  for (const raw of toml.split("\n")) {
    const line = raw.replace(/#.*$/, "").trim();
    if (line.startsWith("[")) {
      inTable = line === "[workspace.dependencies]";
      continue;
    }
    if (!inTable) continue;
    const m = line.match(/^([A-Za-z0-9_-]+)\s*=\s*(?:"=([^"]+)"|\{.*?\bversion\s*=\s*"=([^"]+)")/);
    if (m) out.push({ name: m[1], version: m[2] ?? m[3] });
  }
  return out;
}

/** Age in whole days of a crates.io `created_at` timestamp at `now` (a Date). */
export function ageDays(createdAt, now) {
  const t = Date.parse(createdAt);
  if (Number.isNaN(t)) throw new Error(`unparseable created_at: ${createdAt}`);
  return Math.floor((now.getTime() - t) / DAY_MS);
}

/** True when `createdAt` is less than `minDays` full days before `now`. Exactly `minDays`
 * days (to the millisecond) old passes; a timestamp in the future is always too young. */
export function isTooYoung(createdAt, now, minDays = DEFAULT_MIN_DAYS) {
  const t = Date.parse(createdAt);
  if (Number.isNaN(t)) throw new Error(`unparseable created_at: ${createdAt}`);
  return now.getTime() - t < minDays * DAY_MS;
}

/** Violation lines for the crates younger than `minDays`. `dates` maps "name@version" to
 * `created_at`; a crate without a date is itself a violation (it cannot be proven old). `allow`
 * ("name@version" -> advisory, scripts/dep-age-allow.mjs) waives the age, never the date. */
export function findViolations(crates, dates, now, minDays = DEFAULT_MIN_DAYS, allow = new Map()) {
  const out = [];
  for (const { name, version } of crates) {
    const at = dates[`${name}@${version}`];
    if (!at) out.push(`${name} ${version}: no publication date`);
    else if (isTooYoung(at, now, minDays) && !allow.has(`${name}@${version}`)) out.push(`${name} ${version}: published ${at} (${ageDays(at, now)} days ago, need >= ${minDays})`);
  }
  return out;
}

/** Dates for `crates`: from `cache` where known, else `fetchCreated(name, version)` (spaced
 * `delayMs` apart). Returns the merged map; `onFetch` is called after each lookup. */
export async function resolveDates(crates, cache, fetchCreated, { delayMs = DEFAULT_DELAY_MS, sleep = defaultSleep, onFetch = () => {} } = {}) {
  const dates = { ...cache };
  let first = true;
  for (const { name, version } of crates) {
    const key = `${name}@${version}`;
    if (dates[key]) continue;
    if (!first && delayMs > 0) await sleep(delayMs);
    first = false;
    dates[key] = await fetchCreated(name, version);
    onFetch(key, dates[key]);
  }
  return dates;
}

/** Notes on each `allow` entry: in use (locked and still too young), or stale and to be removed. */
export function allowNotes(label, packages, dates, now, minDays, allow) {
  const locked = new Set(packages.map((p) => `${p.name}@${p.version}`));
  return [...allow].map(([key, advisory]) =>
    locked.has(key) && dates[key] && isTooYoung(dates[key], now, minDays)
      ? `${label}: ${key} allowed early as a security fix (${advisory})`
      : `${label}: ${key} in ${ALLOW_FILE} is no longer needed (not locked, or old enough); remove it`,
  );
}

export const defaultSleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** `created_at` of one crates.io version, retrying a rate-limited (429) answer. */
export async function fetchCreatedAt(name, version, { fetchFn = fetch, sleep = defaultSleep, retries = 5 } = {}) {
  const url = `https://crates.io/api/v1/crates/${encodeURIComponent(name)}/${encodeURIComponent(version)}`;
  for (let attempt = 0; ; attempt++) {
    const res = await fetchFn(url, { headers: { "User-Agent": USER_AGENT, Accept: "application/json" } });
    if (res.status === 429 && attempt < retries) {
      const wait = Number(res.headers?.get?.("retry-after"));
      await sleep((Number.isFinite(wait) && wait > 0 ? wait : 2 ** attempt) * 1000);
      continue;
    }
    if (!res.ok) throw new Error(`crates.io ${name} ${version}: HTTP ${res.status}`);
    const at = (await res.json())?.version?.created_at;
    if (typeof at !== "string") throw new Error(`crates.io ${name} ${version}: no version.created_at in the response`);
    return at;
  }
}

/** The lockfiles under `root` the gate covers: the workspace `Cargo.lock`, then every
 * `crates/<name>/fuzz/Cargo.lock` in name order (relative paths, `/`-separated). */
export function lockfiles(root) {
  const out = ["Cargo.lock"];
  const crates = join(root, "crates");
  if (existsSync(crates)) {
    for (const entry of readdirSync(crates, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (entry.isDirectory() && existsSync(join(crates, entry.name, "fuzz", "Cargo.lock"))) out.push(`crates/${entry.name}/fuzz/Cargo.lock`);
    }
  }
  return out;
}

/** Registry packages of all `locks` merged, sorted and de-duplicated by name and version. */
export function parseLocks(texts) {
  const out = new Map();
  for (const text of texts) for (const c of parseLock(text)) out.set(`${c.name}@${c.version}`, c);
  return [...out.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
}

export function readCache(path) {
  try {
    const cache = JSON.parse(readFileSync(path, "utf8"));
    return cache && typeof cache === "object" && !Array.isArray(cache) ? cache : {};
  } catch {
    return {};
  }
}

/** Writes through a temp file and a rename, so a concurrent run (the cache root can be shared
 * between checkouts) never reads a half-written file. On Windows the rename fails with
 * `EPERM`/`EBUSY` while another process has the file open: tried once more after 50 ms, and on
 * failure the temp file is removed (the cache is only a cache). `rename` is injectable for
 * tests. */
export function writeCache(path, cache, rename = renameSync) {
  mkdirSync(dirname(path), { recursive: true });
  const tmp = `${path}.${process.pid}.tmp`;
  writeFileSync(tmp, JSON.stringify(cache, null, 1) + "\n");
  try {
    try {
      rename(tmp, path);
    } catch (e) {
      if (!["EPERM", "EBUSY", "EACCES"].includes(e.code)) throw e;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
      rename(tmp, path);
    }
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
}

export function option(argv, flag, fallback) {
  const i = argv.indexOf(flag);
  if (i === -1) return fallback;
  const n = Number(argv[i + 1]);
  if (!Number.isFinite(n) || n < 0) throw new Error(`${flag} needs a non-negative number`);
  return n;
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const i = argv.indexOf("--root");
  const root = i === -1 ? process.cwd() : argv[i + 1];
  const days = option(argv, "--days", env.FIN_CRATE_MIN_AGE_DAYS ? Number(env.FIN_CRATE_MIN_AGE_DAYS) : DEFAULT_MIN_DAYS);
  const delayMs = option(argv, "--delay-ms", DEFAULT_DELAY_MS);
  const lock = join(root, "Cargo.lock");
  if (!existsSync(lock)) throw new Error(`no Cargo.lock under ${root}`);
  const locked = parseLocks(lockfiles(root).map((f) => readFileSync(join(root, f), "utf8")));
  const manifest = join(root, "Cargo.toml");
  const pins = existsSync(manifest) ? workspacePins(readFileSync(manifest, "utf8")) : [];
  const crates = [...new Map([...locked, ...pins].map((c) => [`${c.name}@${c.version}`, c])).values()];
  const cachePath = ageCachePath("crate-age-cache.json", { root, env });
  const cache = readCache(cachePath);
  const missing = crates.filter((c) => !cache[`${c.name}@${c.version}`]).length;
  if (missing) console.error(`crate-age: ${missing} of ${crates.length} crates to look up on crates.io (cached: ${crates.length - missing})`);
  let dates = cache;
  try {
    dates = await resolveDates(crates, cache, (n, v) => fetchCreatedAt(n, v), {
      delayMs,
      onFetch: (key, at) => {
        cache[key] = at;
      },
    });
  } finally {
    writeCache(cachePath, cache); // keep what was learned even if a lookup failed midway
  }
  const allow = loadAllow(root, "cargo");
  const now = new Date();
  const violations = findViolations(crates, dates, now, days, allow);
  for (const n of allowNotes("crate-age", crates, dates, now, days, allow)) console.error(n);
  for (const v of violations) console.log(v);
  if (violations.length) console.log(`crate-age: ${violations.length} crate(s) younger than ${days} days; downgrade with \`cargo update -p <name> --precise <version>\``);
  else console.error(`crate-age: all ${crates.length} crates are at least ${days} days old${allow.size ? " or allowed security fixes" : ""}`);
  process.exitCode = violations.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`crate-age: ${err.message}`);
    process.exitCode = 2;
  });
}
