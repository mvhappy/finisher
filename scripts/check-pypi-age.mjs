// PyPI-age gate (supply-chain rule, the Python half of `check:dep-age`): every package pinned in
// a `requirements.lock` (today only the model conversion tooling, scripts/models/convert/) must
// have been uploaded to PyPI at least N days ago (default 7). Needs network access, so it is NOT
// part of `pnpm gates`.
//
//   node scripts/check-pypi-age.mjs [--days N] [--delay-ms MS] [--root DIR]
//
// A version with a local label (`torch==2.13.0+cpu`, from PyTorch's CPU-only wheel index) is
// dated by its public release on PyPI (`2.13.0`): PyTorch publishes both together, and the CPU
// index has no upload times of its own. The date is the earliest upload of any file of that
// release. Answers are cached in `target/pypi-age-cache.json` (git-ignored).
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defaultSleep, findViolations, option, readCache, writeCache, DEFAULT_MIN_DAYS } from "./check-crate-age.mjs";

export const DEFAULT_PYPI_DELAY_MS = 200;
export const PYTHON_LOCKS = ["scripts/models/convert/requirements.lock"];
const PYPI = "https://pypi.org/pypi";
const USER_AGENT = "finisher-dep-age-check (PyPI upload-date gate)";

/** PEP 503 name normalisation. */
const normalise = (name) => name.toLowerCase().replace(/[-_.]+/g, "-");

/** `{name, version}` of every package line of a `uv pip compile --generate-hashes` lock. A
 * requirement that is not `==`-pinned, or has no `--hash`, is refused: the lock is the only
 * description of what the conversion installs. */
export function parseRequirementsLock(text) {
  const out = [];
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim() || /^\s/.test(line) || line.startsWith("#") || line.startsWith("-")) continue;
    const spec = line.replace(/\\\s*$/, "").replace(/\s*;.*$/, "").trim();
    const m = spec.match(/^([A-Za-z0-9][A-Za-z0-9._-]*)(?:\[[^\]]*\])?==([^\s]+)$/);
    if (!m) throw new Error(`requirements.lock line ${i + 1} is not pinned with ==: ${line.trim()}`);
    if (!/--hash=sha256:/.test(lines[i + 1] ?? "") && !/--hash=sha256:/.test(line)) {
      throw new Error(`requirements.lock line ${i + 1} (${m[1]}) has no --hash`);
    }
    out.push({ name: normalise(m[1]), version: m[2] });
  }
  return out;
}

/** The public part of a PEP 440 version (`2.13.0+cpu` -> `2.13.0`). */
export const publicVersion = (version) => version.replace(/\+.*$/, "");

/** Earliest upload time of `name==version` on PyPI, or undefined when PyPI has no such release.
 * Retries a rate-limited (429) answer; any other failure throws. */
export async function fetchUploadTime(name, version, { fetchFn = fetch, sleep = defaultSleep, retries = 5 } = {}) {
  const url = `${PYPI}/${name}/${version}/json`;
  for (let attempt = 0; ; attempt++) {
    const res = await fetchFn(url, { headers: { "User-Agent": USER_AGENT, Accept: "application/json" } });
    if (res.status === 429 && attempt < retries) {
      await sleep(2 ** attempt * 1000);
      continue;
    }
    if (res.status === 404) return undefined;
    if (!res.ok) throw new Error(`PyPI ${name} ${version}: HTTP ${res.status}`);
    const times = ((await res.json())?.urls ?? []).map((u) => u.upload_time_iso_8601).filter((t) => typeof t === "string");
    return times.length ? times.sort()[0] : undefined;
  }
}

/** Violations (strings) of the lock `text` under the age rule. `source(name, publicVersion)`
 * answers an upload time; `cache` (`name@version` -> time) is read and filled. */
export async function checkPythonLock(text, source, { now = new Date(), days = DEFAULT_MIN_DAYS, cache = {}, delayMs = 0, sleep = defaultSleep } = {}) {
  const packages = parseRequirementsLock(text);
  const dates = {};
  let first = true;
  for (const { name, version } of packages) {
    const key = `${name}@${publicVersion(version)}`;
    if (!cache[key]) {
      if (!first && delayMs > 0) await sleep(delayMs);
      first = false;
      const at = await source(name, publicVersion(version));
      if (at) cache[key] = at;
    }
    if (cache[key]) dates[`${name}@${version}`] = cache[key];
  }
  return findViolations(packages, dates, now, days);
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const i = argv.indexOf("--root");
  const root = i === -1 ? process.cwd() : argv[i + 1];
  const days = option(argv, "--days", env.FIN_PYPI_MIN_AGE_DAYS ? Number(env.FIN_PYPI_MIN_AGE_DAYS) : DEFAULT_MIN_DAYS);
  const delayMs = option(argv, "--delay-ms", DEFAULT_PYPI_DELAY_MS);
  const locks = PYTHON_LOCKS.map((p) => join(root, p)).filter((p) => existsSync(p));
  if (!locks.length) {
    console.error("pypi-age: no requirements.lock in the repository");
    process.exitCode = 0;
    return;
  }
  const cachePath = join(root, "target", "pypi-age-cache.json");
  const cache = readCache(cachePath);
  const violations = [];
  let count = 0;
  try {
    for (const lock of locks) {
      const text = readFileSync(lock, "utf8");
      count += parseRequirementsLock(text).length;
      violations.push(...(await checkPythonLock(text, (n, v) => fetchUploadTime(n, v), { days, cache, delayMs })));
    }
  } finally {
    writeCache(cachePath, cache);
  }
  for (const v of violations) console.log(v);
  if (violations.length) console.log(`pypi-age: ${violations.length} package(s) younger than ${days} days; recompile the lock with an older --exclude-newer`);
  else console.error(`pypi-age: all ${count} packages are at least ${days} days old`);
  process.exitCode = violations.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`pypi-age: ${err.message}`);
    process.exitCode = 2;
  });
}
