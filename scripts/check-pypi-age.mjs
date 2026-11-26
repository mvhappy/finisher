// PyPI-age gate (supply-chain rule, the Python half of `check:dep-age`): every package pinned in
// a `requirements.lock` (today only the model conversion tooling, scripts/models/convert/) must
// have been uploaded to PyPI at least N days ago (default 7). Needs network access, so it is NOT
// part of `pnpm gates`.
//
//   node scripts/check-pypi-age.mjs [--days N] [--delay-ms MS] [--root DIR]
//
// A release is dated by the LATEST upload among the files the lock pins (matched by SHA-256), so a
// file added to an old release later counts at its own date. Every pinned hash must be on PyPI,
// and a yanked release or pinned file fails. A version with a local label
// (`torch==2.13.0+cpu`, from PyTorch's CPU-only wheel index) is the one exception to the hash
// match: its wheels are not on PyPI, so it is dated by the latest upload of its public release
// (`2.13.0`), which PyTorch publishes together with it (the CPU index has no upload times), and
// fails if that release is yanked. Option lines (`-e`, `--find-links`, …) are not checked and are
// reported. Releases are cached in `pypi-age-cache.json` under the cache root
// (scripts/cache-root.mjs, never the checkout) for at most
// `PYPI_CACHE_TTL_MS` (an entry records `checkedAt`), so a yank after the first run is still seen.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { ageCachePath } from "./cache-root.mjs";
import { loadAllow } from "./dep-age-allow.mjs";
import { defaultSleep, findViolations, option, readCache, writeCache, DEFAULT_MIN_DAYS } from "./check-crate-age.mjs";

export const DEFAULT_PYPI_DELAY_MS = 200;
/** How long a cached release is trusted: upload times never change, but a yank can come later. */
export const PYPI_CACHE_TTL_MS = 6 * 60 * 60 * 1000;
export const PYTHON_LOCKS = ["scripts/models/convert/requirements.lock"];
const PYPI = "https://pypi.org/pypi";
const USER_AGENT = "finisher-dep-age-check (PyPI upload-date gate)";

/** PEP 503 name normalisation. */
const normalise = (name) => name.toLowerCase().replace(/[-_.]+/g, "-");

/** `{name, version, hashes}` of every package line of a `uv pip compile --generate-hashes` lock
 * (`hashes`: the pinned files' SHA-256s). A requirement that is not `==`-pinned, or has no
 * `--hash`, is refused: the lock is the only description of what the conversion installs. */
export function parseRequirementsLock(text) {
  const out = [];
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim() || /^\s/.test(line) || line.startsWith("#") || line.startsWith("-")) continue;
    const spec = line.replace(/\\\s*$/, "").replace(/\s*;.*$/, "").replace(/\s*--hash=\S+/g, "").trim();
    const m = spec.match(/^([A-Za-z0-9][A-Za-z0-9._-]*)(?:\[[^\]]*\])?==([^\s]+)$/);
    if (!m) throw new Error(`requirements.lock line ${i + 1} is not pinned with ==: ${line.trim()}`);
    const hashes = [...line.matchAll(/--hash=sha256:([0-9A-Za-z-]+)/g)].map((h) => h[1]);
    for (let j = i + 1; j < lines.length && /^\s/.test(lines[j]); j++) {
      hashes.push(...[...lines[j].matchAll(/--hash=sha256:([0-9A-Za-z-]+)/g)].map((h) => h[1]));
    }
    if (!hashes.length) throw new Error(`requirements.lock line ${i + 1} (${m[1]}) has no --hash`);
    out.push({ name: normalise(m[1]), version: m[2], hashes });
  }
  return out;
}

/** The lock's option lines (`-e`, `--find-links`, `--index-url`, …) as `{line, text}`: not
 * packages, so the age check does not cover them; `main` reports each one. */
export function skippedLockLines(text) {
  return text
    .split("\n")
    .map((raw, i) => ({ raw, line: i + 1, text: raw.replace(/\s*\\\s*$/, "").trim() }))
    .filter(({ raw }) => raw.startsWith("-"))
    .map(({ line, text: t }) => ({ line, text: t }));
}

/** The public part of a PEP 440 version (`2.13.0+cpu` -> `2.13.0`). */
export const publicVersion = (version) => version.replace(/\+.*$/, "");

/** `{yanked, files: [{sha256, uploaded, yanked}]}` of `name==version` on PyPI, or undefined
 * when PyPI has no such release. Retries a rate-limited (429) answer; any other failure throws. */
export async function fetchRelease(name, version, { fetchFn = fetch, sleep = defaultSleep, retries = 5 } = {}) {
  const url = `${PYPI}/${name}/${version}/json`;
  for (let attempt = 0; ; attempt++) {
    const res = await fetchFn(url, { headers: { "User-Agent": USER_AGENT, Accept: "application/json" } });
    if (res.status === 429 && attempt < retries) {
      await sleep(2 ** attempt * 1000);
      continue;
    }
    if (res.status === 404) return undefined;
    if (!res.ok) throw new Error(`PyPI ${name} ${version}: HTTP ${res.status}`);
    const body = await res.json();
    const files = (body?.urls ?? []).map((u) => ({ sha256: u?.digests?.sha256, uploaded: u?.upload_time_iso_8601, yanked: u?.yanked === true }));
    return { yanked: body?.info?.yanked === true, files };
  }
}

const isRelease = (r) => r && typeof r === "object" && Array.isArray(r.files);
/** A cached release checked within the TTL (an entry with no `checkedAt`, or one dated in the
 * future by clock skew, is stale). */
const isFresh = (r, now) => {
  const age = now.getTime() - Date.parse(r?.checkedAt);
  return isRelease(r) && age >= 0 && age <= PYPI_CACHE_TTL_MS;
};
const latest = (times) => times.filter((t) => typeof t === "string").sort().at(-1);

/** `{at, problems}` for one locked package against its PyPI release (see the header). */
export function judgeRelease({ name, version, hashes }, rel) {
  if (!rel) return { at: undefined, problems: [] };
  const problems = rel.yanked ? [`${name} ${version}: yanked on PyPI`] : [];
  if (version !== publicVersion(version)) return { at: latest(rel.files.map((f) => f.uploaded)), problems };
  const pinned = [];
  for (const h of hashes) {
    const file = rel.files.find((f) => f.sha256 === h);
    if (!file) problems.push(`${name} ${version}: pinned file sha256:${h} is not on PyPI`);
    else if (file.yanked) problems.push(`${name} ${version}: pinned file sha256:${h} is yanked on PyPI`);
    else pinned.push(file.uploaded);
  }
  return { at: problems.length ? undefined : latest(pinned), problems };
}

/** Violations (strings) of the lock `text` under the age rule. `source(name, publicVersion)`
 * answers a release as `fetchRelease` does; `cache` (`name@version` -> release + `checkedAt`) is
 * read and filled (an entry older than the TTL, or of an old format, is looked up again). */
export async function checkPythonLock(text, source, { now = new Date(), days = DEFAULT_MIN_DAYS, cache = {}, delayMs = 0, sleep = defaultSleep, allow = new Map() } = {}) {
  const packages = parseRequirementsLock(text);
  const dates = {};
  const problems = [];
  const dated = [];
  let first = true;
  for (const pkg of packages) {
    const key = `${pkg.name}@${publicVersion(pkg.version)}`;
    if (!isFresh(cache[key], now)) {
      if (!first && delayMs > 0) await sleep(delayMs);
      first = false;
      const rel = await source(pkg.name, publicVersion(pkg.version));
      if (isRelease(rel)) cache[key] = { ...rel, checkedAt: now.toISOString() };
      else delete cache[key];
    }
    const { at, problems: p } = judgeRelease(pkg, cache[key]);
    problems.push(...p);
    if (p.length) continue; // reported already; no age verdict on a release that fails the match
    dated.push(pkg);
    if (at) dates[`${pkg.name}@${pkg.version}`] = at;
  }
  return [...problems, ...findViolations(dated, dates, now, days, allow)];
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const i = argv.indexOf("--root");
  const root = i === -1 ? process.cwd() : argv[i + 1];
  const days = option(argv, "--days", env.FIN_PYPI_MIN_AGE_DAYS ? Number(env.FIN_PYPI_MIN_AGE_DAYS) : DEFAULT_MIN_DAYS);
  const delayMs = option(argv, "--delay-ms", DEFAULT_PYPI_DELAY_MS);
  const missing = PYTHON_LOCKS.filter((p) => !existsSync(join(root, p)));
  if (missing.length) {
    for (const p of missing) console.error(`pypi-age: ${p} is missing`);
    process.exitCode = 1;
    return;
  }
  const locks = PYTHON_LOCKS.map((p) => join(root, p));
  const cachePath = ageCachePath("pypi-age-cache.json", { root, env });
  const cache = readCache(cachePath);
  const allow = loadAllow(root, "pypi");
  for (const [key, advisory] of allow) console.error(`pypi-age: ${key} may be younger than ${days} days as a security fix (${advisory})`);
  const violations = [];
  let count = 0;
  try {
    for (const lock of locks) {
      const text = readFileSync(lock, "utf8");
      for (const { line, text: t } of skippedLockLines(text)) console.error(`pypi-age: skipped ${lock}:${line}: ${t} (not a package; not checked)`);
      count += parseRequirementsLock(text).length;
      violations.push(...(await checkPythonLock(text, (n, v) => fetchRelease(n, v), { days, cache, delayMs, allow })));
    }
  } finally {
    writeCache(cachePath, cache);
  }
  for (const v of violations) console.log(v);
  if (violations.length) console.log(`pypi-age: ${violations.length} violation(s) (younger than ${days} days, unmatched or yanked); recompile the lock with an older --exclude-newer`);
  else console.error(`pypi-age: all ${count} packages are at least ${days} days old${allow.size ? " or allowed security fixes" : ""}`);
  process.exitCode = violations.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`pypi-age: ${err.message}`);
    process.exitCode = 2;
  });
}
