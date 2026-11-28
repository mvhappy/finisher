// Model, ONNX Runtime and corpus age gate (8C Task 1; network, NOT part of `pnpm gates`, like
// `check-dep-age.mjs`). Every pinned upstream model commit, the ONNX Runtime release and every
// corpus release must be at least N days old (default 7) at the exact pinned commit or release
// (our own publications are dated but not aged: owner decision 2026-11-28), and
// each model's licence is re-read **at the pinned commit** and must still be the one recorded:
//
//   node scripts/check-model-age.mjs [--days N] [--root DIR]
//
// - upstream rows: the upstream commit's date (GitHub's commit API, Hugging Face's commit
//   list) and licence (GitHub's licence API at that ref; the model card's YAML `license:` tag,
//   `other` keeping its `license_name`) at that commit;
// - converted rows: the same for the upstream commit, then the **published** commit's date
//   (recorded and answered, but not aged: owner decision 2026-11-28, "we trust models that we
//   ship ourselves", so the age rule stays on the upstream source pin only) and the licence its
//   card carries;
//   a row still `pendingPublication` always fails: nothing unpublished can pass this gate;
// - trained rows (ours, shipped in the package's `data/`): no upstream and no age rule (owner
//   decision 2026-11-28); the **published** commit's date (recorded and answered, not aged) and
//   the licence its card carries there, as for a converted row, and each file at
//   that commit must be the row's (SHA-256 and size; Hugging Face's LFS entry, else downloaded and
//   hashed; missing, different or unreadable fails); a row still
//   `pendingPublication` always fails;
// - the ONNX Runtime release: its publication date, and each pinned archive's SHA-256 against
//   the digest GitHub publishes for the asset; with no GitHub release page (#791), the date
//   NuGet (else PyPI) published that version;
// - corpora: the release dates recorded in `testdata/speech-gate/corpora.json`.
// A date or licence the host cannot answer fails closed. `GITHUB_TOKEN`, if set, is sent to
// api.github.com only (its value is never printed).
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { lockDirs } from "./check-model-pins.mjs";

export const DEFAULT_MIN_DAYS = 7;
const DAY_MS = 86_400_000;

function age(at, now) {
  const t = Date.parse(at);
  return Number.isNaN(t) ? null : now.getTime() - t;
}

/** Violations for `{locks: [{path, lock}], ort, corpora}` against `source` at `now`. */
export async function checkAges({ locks, ort, corpora }, source, { now = new Date(), minDays = DEFAULT_MIN_DAYS } = {}) {
  const out = [];
  const min = minDays * DAY_MS;
  // `aged` false: our own publication (owner decision 2026-11-28): its date must exist and be
  // the recorded one, but no minimum age applies.
  const dated = async (id, ref, recorded, aged = true) => {
    let at;
    try {
      at = await source.commitDate(ref);
    } catch (e) {
      out.push(`MODEL_AGE_NO_DATE: ${id}: ${ref.repo}@${ref.commit}: ${e.message}`);
      return;
    }
    const ms = at ? age(at, now) : null;
    if (ms === null) return out.push(`MODEL_AGE_NO_DATE: ${id}: ${ref.repo}@${ref.commit}: the host gives no commit date`);
    if (aged && ms < min) out.push(`MODEL_AGE_YOUNG: ${id}: ${ref.repo}@${ref.commit} is from ${at} (${Math.floor(ms / DAY_MS)} days ago, need >= ${minDays})`);
    if (recorded !== undefined && Date.parse(recorded) !== Date.parse(at)) out.push(`MODEL_AGE_DATE: ${id}: the lock records commitDate ${recorded}, the host says ${at}`);
  };
  const licensed = async (id, ref, want) => {
    let got;
    try {
      got = await source.licenceAt(ref);
    } catch (e) {
      got = `unreadable (${e.message})`;
    }
    if (got !== want) out.push(`MODEL_AGE_LICENCE: ${id}: ${ref.repo}@${ref.commit} is licensed ${got ?? "unknown"} at that commit, the lock says ${want}; re-read the licence`);
  };
  // A trained file ships from the repository, so the published copy is its only provenance:
  // the file at the published commit must be the row's (SHA-256 and size), or the gate fails.
  const published = async (id, ref, f) => {
    const path = filePath(f.url, ref);
    let got;
    try {
      got = path ? await source.fileAt({ ...ref, path }) : null;
    } catch (e) {
      return out.push(`MODEL_AGE_FILE: ${id}: ${ref.repo}@${ref.commit}: ${f.name}: ${e.message}`);
    }
    if (!path) return out.push(`MODEL_AGE_FILE: ${id}: ${f.name}: its url is not a file at ${ref.repo}@${ref.commit}`);
    if (!got) return out.push(`MODEL_AGE_FILE: ${id}: ${ref.repo}@${ref.commit} has no ${path}`);
    if (got.sha256 !== f.sha256 || got.size !== f.bytes)
      out.push(`MODEL_AGE_FILE: ${id}: ${ref.repo}@${ref.commit}/${path} is ${got.size} bytes, SHA-256 ${got.sha256}; the lock pins ${f.bytes} bytes, ${f.sha256}`);
  };
  for (const { lock } of locks) {
    for (const r of lock.models ?? []) {
      const up = r.upstream;
      if (r.source === "trained") {
        const pub = r.training?.published;
        if (r.training?.state !== "published" || !pub) {
          out.push(`MODEL_AGE_UNPUBLISHED: ${r.id}: the trained model is not published yet (training ${r.training?.state ?? "missing"}); it fails this gate until the owner publishes it and the lock pins the published commit`);
          continue;
        }
        await dated(r.id, pub, r.commitDate, false);
        await licensed(r.id, pub, r.license);
        for (const f of r.files ?? []) await published(r.id, pub, f);
        if (!(r.files ?? []).length) out.push(`MODEL_AGE_FILE: ${r.id}: the row names no file to check at ${pub.repo}@${pub.commit}`);
        continue;
      }
      if (r.source === "upstream") {
        await dated(r.id, up, r.commitDate);
        await licensed(r.id, up, r.licenceReadAt?.licence);
        continue;
      }
      await dated(r.id, up);
      await licensed(r.id, up, r.licenceReadAt?.licence);
      const pub = r.conversion?.published;
      if (r.conversion?.state !== "published" || !pub) {
        out.push(`MODEL_AGE_UNPUBLISHED: ${r.id}: the converted model is not published yet (conversion ${r.conversion?.state ?? "missing"}); it fails this gate until the owner publishes it and the lock pins the published commit`);
        continue;
      }
      await dated(r.id, pub, r.commitDate, false);
      await licensed(r.id, pub, r.license);
    }
  }
  if (ort) {
    let rel = null;
    let failed = false;
    try {
      rel = await source.release({ repo: "microsoft/onnxruntime", tag: ort.tag ?? `v${ort.version}` });
    } catch (e) {
      failed = true;
      out.push(`ORT_AGE: ${ort.version}: ${e.message}`);
    }
    if (!rel && !failed) {
      // No release page on GitHub (#791): the age comes from the package registries' publish
      // date; every fetch still checks the archives against the pinned digests.
      try {
        const pkg = await source.packageDate(ort.version);
        const ms = pkg ? age(pkg.publishedAt, now) : null;
        if (!pkg) out.push(`ORT_AGE: ${ort.version}: no release on GitHub, and neither NuGet nor PyPI gives a publish date`);
        else if (ms === null || ms < min) out.push(`ORT_AGE: ${ort.version}: published ${pkg.publishedAt} on ${pkg.from}, need >= ${minDays} days`);
      } catch (e) {
        out.push(`ORT_AGE: ${ort.version}: no release on GitHub; ${e.message}`);
      }
    } else if (rel) {
      const ms = age(rel.publishedAt, now);
      if (ms === null || ms < min) out.push(`ORT_AGE: ${ort.version}: released ${rel.publishedAt}, need >= ${minDays} days`);
      if (ort.releaseDate && Date.parse(ort.releaseDate) !== Date.parse(rel.publishedAt)) out.push(`ORT_AGE: ${ort.version}: the pin records ${ort.releaseDate}, GitHub says ${rel.publishedAt}`);
      for (const [p, e] of Object.entries(ort.platforms ?? {}))
        if (rel.assets?.[e.archive] !== e.sha256) out.push(`ORT_ASSET: ${p}: ${e.archive}: GitHub's digest is ${rel.assets?.[e.archive] ?? "missing"}, the pin says ${e.sha256}`);
    }
  }
  for (const c of corpora?.corpora ?? []) {
    const ms = c.releaseDate ? age(c.releaseDate, now) : null;
    if (ms === null || ms < min) out.push(`CORPUS_AGE: ${c.id}: release date ${c.releaseDate ?? "missing"}, need >= ${minDays} days`);
  }
  return out;
}

const SPDX = { mit: "MIT", "apache-2.0": "Apache-2.0", "bsd-2-clause": "BSD-2-Clause", "bsd-3-clause": "BSD-3-Clause", "cc0-1.0": "CC0-1.0", "cc-by-4.0": "CC-BY-4.0" };

/** The licence a Hugging Face card's YAML front matter declares, as SPDX; `other:<name>` for
 * `license: other`; null without front matter or a tag. */
export function hfLicence(readme) {
  const m = readme.match(/^---\r?\n([\s\S]*?)\r?\n---/);
  if (!m) return null;
  const tag = m[1].match(/^license:\s*['"]?([^'"\s]+)/m)?.[1]?.toLowerCase();
  if (!tag) return null;
  if (tag === "other") return `other:${m[1].match(/^license_name:\s*['"]?([^'"\s]+)/m)?.[1] ?? "unnamed"}`;
  return SPDX[tag] ?? `unknown:${tag}`;
}

/** The real hosts: GitHub's REST API and Hugging Face's model API. */
/** The path of a file `url` names at `ref` (`…/resolve/<commit>/<path>` on Hugging Face,
 * `…/<repo>/<commit>/<path>` on raw.githubusercontent.com), or null. */
export function filePath(url, { host, repo, commit }) {
  const prefix = host === "huggingface" ? `https://huggingface.co/${repo}/resolve/${commit}/` : `https://raw.githubusercontent.com/${repo}/${commit}/`;
  return typeof url === "string" && url.startsWith(prefix) && url.length > prefix.length ? url.slice(prefix.length) : null;
}

export function httpSource(fetchFn = fetch, env = process.env) {
  const gh = async (path) => {
    const headers = { Accept: "application/vnd.github+json", "User-Agent": "finisher-model-age-check" };
    if (env.GITHUB_TOKEN) headers.Authorization = `Bearer ${env.GITHUB_TOKEN}`;
    const res = await fetchFn(`https://api.github.com${path}`, { headers });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`api.github.com${path}: HTTP ${res.status}`);
    return res.json();
  };
  const hf = async (path, json = true) => {
    const res = await fetchFn(`https://huggingface.co${path}`, { headers: { "User-Agent": "finisher-model-age-check" } });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`huggingface.co${path}: HTTP ${res.status}`);
    return json ? res.json() : res.text();
  };
  const json = async (url) => {
    const res = await fetchFn(url, { headers: { "User-Agent": "finisher-model-age-check" } });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`${new URL(url).host}: HTTP ${res.status}`);
    return res.json();
  };
  return {
    async commitDate({ host, repo, commit }) {
      if (host === "github") return (await gh(`/repos/${repo}/commits/${commit}`))?.commit?.committer?.date ?? null;
      const list = await hf(`/api/models/${repo}/commits/${commit}`);
      const first = Array.isArray(list) ? list[0] : null;
      return first?.id === commit ? first.date : null;
    },
    async licenceAt({ host, repo, commit }) {
      if (host === "github") {
        const id = (await gh(`/repos/${repo}/license?ref=${commit}`))?.license?.spdx_id;
        return id && id !== "NOASSERTION" ? id : null;
      }
      const readme = await hf(`/${repo}/raw/${commit}/README.md`, false);
      return readme === null ? null : hfLicence(readme);
    },
    /** `{sha256, size}` of `path` at `commit`, or null when it is not there: Hugging Face's
     * tree entry (an LFS file carries its SHA-256 and size), else the file downloaded and hashed. */
    async fileAt({ host, repo, commit, path }) {
      if (host === "huggingface") {
        const dir = path.includes("/") ? `/${path.slice(0, path.lastIndexOf("/"))}` : "";
        const tree = await hf(`/api/models/${repo}/tree/${commit}${dir}`);
        const entry = Array.isArray(tree) ? tree.find((e) => e.type === "file" && e.path === path) : null;
        if (!entry) return null;
        if (entry.lfs?.oid && Number.isInteger(entry.lfs.size)) return { sha256: entry.lfs.oid, size: entry.lfs.size };
      }
      const url = host === "huggingface" ? `https://huggingface.co/${repo}/resolve/${commit}/${path}` : `https://raw.githubusercontent.com/${repo}/${commit}/${path}`;
      const res = await fetchFn(url, { headers: { "User-Agent": "finisher-model-age-check" } });
      if (res.status === 404) return null;
      if (!res.ok) throw new Error(`${new URL(url).host}: HTTP ${res.status}`);
      const bytes = Buffer.from(await res.arrayBuffer());
      return { sha256: createHash("sha256").update(bytes).digest("hex"), size: bytes.length };
    },
    /** ONNX Runtime `version`'s publish date when GitHub has no release page (#791): NuGet's
     * listed Microsoft.ML.OnnxRuntime, else PyPI's earliest upload of an unyanked onnxruntime;
     * null when neither has it. */
    async packageDate(version) {
      const nuget = await json(`https://api.nuget.org/v3/registration5-semver1/microsoft.ml.onnxruntime/${version}.json`);
      if (nuget?.listed !== false && nuget?.published) return { publishedAt: nuget.published, from: "NuGet" };
      const pypi = await json(`https://pypi.org/pypi/onnxruntime/${version}/json`);
      if (!pypi || pypi.info?.yanked) return null;
      const first = (pypi.urls ?? []).map((u) => u.upload_time_iso_8601).filter(Boolean).sort()[0];
      return first ? { publishedAt: first, from: "PyPI" } : null;
    },
    async release({ repo, tag }) {
      const r = await gh(`/repos/${repo}/releases/tags/${tag}`);
      if (!r) return null;
      const assets = {};
      for (const a of r.assets ?? []) if (a.digest?.startsWith("sha256:")) assets[a.name] = a.digest.slice(7);
      return { publishedAt: r.published_at, assets };
    },
  };
}

export function readInputs(root) {
  const read = (p) => JSON.parse(readFileSync(join(root, p), "utf8"));
  const locks = lockDirs(root).map((d) => ({ path: `${d}/models.lock.json`, lock: read(`${d}/models.lock.json`) }));
  return { locks, ort: read("third_party/onnxruntime.json"), corpora: read("testdata/speech-gate/corpora.json") };
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const i = argv.indexOf("--root");
  const root = i === -1 ? process.cwd() : argv[i + 1];
  const d = argv.indexOf("--days");
  const minDays = d === -1 ? Number(env.FIN_MODEL_MIN_AGE_DAYS ?? DEFAULT_MIN_DAYS) : Number(argv[d + 1]);
  if (!Number.isFinite(minDays) || minDays < 0) throw new Error("--days needs a non-negative number");
  const v = await checkAges(readInputs(root), httpSource(fetch, env), { now: new Date(), minDays });
  for (const x of v) console.log(x);
  if (!v.length) console.error(`model-age: every upstream model commit, the ONNX Runtime release and every corpus are at least ${minDays} days old (our own publications are exempt), licences unchanged`);
  process.exitCode = v.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`model-age: ${err.message}`);
    process.exitCode = 2;
  });
}
