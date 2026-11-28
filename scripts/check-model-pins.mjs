// Model, ONNX Runtime and corpus pin gate (8C Task 1; in `pnpm gates`, offline). Reads every
// `models.lock.json` of a package folder under `resources/plugins/bundled/` or
// `resources/plugins/staged/` (a package's files kept out of the bundled tree until its
// manifest lands: fin-node's build hashes every bundled folder and needs its manifest), with
// the package's manifest `resources/plugins/bundled/<pkg>/finisher-plugin.json` when it exists
// (for a staged lock too), `third_party/onnxruntime.json` with the root `Cargo.toml`, and
// `testdata/speech-gate/corpora.json`. A package with a lock in both places, or a bundled
// manifest naming analyzers or models with no lock anywhere, is refused.
//
// A lock row (`models[]`) is a model the package may fetch (plan Decision 10), in the `form` its
// manifest ModelRef takes: `url` is a single-file model (exactly one file; the row's `sha256` is
// the file's own); `files` is a file set of one or more files (`sha256` is the SHA-256 of the
// canonical JSON, sorted keys and no whitespace, of `[{bytes, name, sha256}]` sorted by name,
// whatever the count, so renaming a file changes it), `bytes` their sum either way. Each manifest
// ModelRef must equal its row (url or files, sha256, bytes, license); one for an unpublished
// conversion is refused, and a pending conversion names no form yet.
// - `id` unique, 1–128 of [a-z0-9-_.] (8B's ModelRef id); `source` upstream | converted;
// - `upstream {host: github | huggingface, repo, commit}` with a 40-hex commit;
// - `licenceReadAt {commit, date, licence}`: read at the **upstream** commit (a converted row
//   included), naming the row's `license`, so moving a pin without re-reading fails here;
// - `license` on pl §18.2's list; an `attribution` for CC-BY-4.0; a card `cards/<name>.md`;
// - `neededFor`: "all", a language list, or `{except: [...]}` (which languages need it);
// - every file URL commit-pinned (`https://huggingface.co/<repo>/resolve/<40-hex>/<path>` or
//   `https://raw.githubusercontent.com/<repo>/<40-hex>/<path>`) at the row's own repository and
//   commit (upstream for `upstream`, the published one for `converted`), a 64-hex SHA-256,
//   bytes > 0, and the row's `sha256`/`bytes` consistent with its files.
// - `converted` rows carry `conversion {state, upstreamCommit, upstreamFiles, script, tools,
//   outputs, published}`. `published`: everything filled, outputs equal to the files.
//   `pendingPublication` (converted, not yet published by the owner): upstream commit and file
//   SHA-256s and the script path only; no files, digest, outputs or published repository, and
//   the row must ship nothing: no analyzer of the package's manifest that lists it may offer a
//   language the row is needed for (`appliesTo.languages` absent = every language; empty =
//   none). `check-model-age.mjs` (online) fails on every pending row until it is published.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { ORT_BINARY_FEATURES } from "./check-crate-deps.mjs";
import { report, rootArg } from "./walk.mjs";

/** pl §18.2: the licences a model may carry. */
export const LICENCES = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "CC0-1.0", "CC-BY-4.0"];
/** Corpus and per-file licences (owner decision 6: no NC, ND or SA anywhere). */
export const CORPUS_LICENCES = ["CC-BY-4.0", "CC0-1.0", "PD"];
const HEX40 = /^[0-9a-f]{40}$/;
const HEX64 = /^[0-9a-f]{64}$/;
const ID = /^[a-z0-9._-]{1,128}$/;
/** Decision 10: a set member's plain name, the name the graph references. */
const FILE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
const PLATFORMS = ["darwin-arm64", "linux-arm64", "linux-x64", "win32-x64"];
const SCRIPT_DIR = "scripts/models/convert/";

/** Canonical JSON: sorted keys, no whitespace (plan Decision 1). */
export function canonical(v) {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object")
    return `{${Object.keys(v)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`)
      .join(",")}}`;
  return JSON.stringify(v);
}

/** Decision 10: a file set's digest, over `[{name, sha256, bytes}]` sorted by name. */
export function setDigest(files) {
  const rows = files.map(({ name, sha256, bytes }) => ({ name, sha256, bytes })).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  return createHash("sha256").update(canonical(rows)).digest("hex");
}

/** A path segment of a pinned URL or repository: plain characters, never `.` or `..`. */
const SEGMENT = /^[A-Za-z0-9._-]+$/;
const plainPath = (p) => p.split("/").every((x) => SEGMENT.test(x) && x !== "." && x !== "..");

/** Whether `url` is commit-pinned at `repo`@`commit` on `host`: the host's fixed prefix, then a
 * path of plain segments (no traversal, percent-escape, query or fragment). */
export function pinnedUrl(url, host, repo, commit) {
  if (typeof repo !== "string" || repo.split("/").length !== 2 || !plainPath(repo) || !HEX40.test(commit ?? "")) return false;
  const prefix = host === "huggingface" ? `https://huggingface.co/${repo}/resolve/${commit}/` : host === "github" ? `https://raw.githubusercontent.com/${repo}/${commit}/` : null;
  return Boolean(prefix && typeof url === "string" && url.startsWith(prefix) && plainPath(url.slice(prefix.length)));
}

/** Whether a row needed for `neededFor` is needed by an analyzer offering `languages`
 * (`undefined` = every language, `[]` = none). */
export function needed(neededFor, languages) {
  if (languages === undefined) return true;
  if (languages.length === 0) return false;
  if (neededFor === "all") return true;
  if (Array.isArray(neededFor)) return languages.some((l) => neededFor.includes(l));
  return languages.some((l) => !neededFor.except.includes(l));
}

function validNeededFor(n) {
  if (n === "all") return true;
  if (Array.isArray(n)) return n.length > 0 && n.every((x) => typeof x === "string" && x);
  return Boolean(n && typeof n === "object" && Array.isArray(n.except) && Object.keys(n).length === 1);
}

function filesOk(id, files, host, repo, commit, out, what = "file") {
  for (const f of files) {
    if (!pinnedUrl(f.url, host, repo, commit)) out.push(`MODEL_PIN_URL: ${id}: ${what} ${f.name}: ${f.url} is not pinned at ${repo}@${commit} on ${host}`);
    if (!HEX64.test(f.sha256 ?? "")) out.push(`MODEL_PIN_SHA: ${id}: ${what} ${f.name}: sha256 must be 64 lower-case hex digits`);
    if (!(Number.isInteger(f.bytes) && f.bytes > 0)) out.push(`MODEL_PIN_BYTES: ${id}: ${what} ${f.name}: bytes must be a positive integer`);
    if (!FILE_NAME.test(f.name ?? "")) out.push(`MODEL_PIN_URL: ${id}: ${what} name ${f.name} is not a plain name`);
  }
}

/** Decision 10: a row's form decides its digest, never its file count. */
function digestOk(r, out) {
  const files = r.files ?? [];
  if (files.length === 0) return out.push(`MODEL_PIN_SHA: ${r.id}: no files`);
  if (r.form !== "url" && r.form !== "files") return out.push(`MODEL_PIN_FORM: ${r.id}: form is url or files (the manifest ModelRef's form), not ${r.form}`);
  if (r.form === "url" && files.length !== 1) return out.push(`MODEL_PIN_FORM: ${r.id}: the url form is one file; ${files.length} files are the files form`);
  const want = r.form === "url" ? files[0].sha256 : setDigest(files);
  const bytes = files.reduce((n, f) => n + (f.bytes ?? 0), 0);
  if (r.sha256 !== want) out.push(`MODEL_PIN_SHA: ${r.id}: the row's sha256 is not ${r.form === "url" ? "its file's" : "the set digest of its files"} (${want})`);
  if (r.bytes !== bytes) out.push(`MODEL_PIN_BYTES: ${r.id}: the row's bytes are not the sum of its files' (${bytes})`);
}

function conversionOk(r, out) {
  const c = r.conversion;
  const bad = (why) => out.push(`MODEL_PIN_CONVERSION: ${r.id}: ${why}`);
  if (!c || typeof c !== "object") return bad("a converted row needs its conversion record");
  if (c.upstreamCommit !== r.upstream?.commit) bad("conversion.upstreamCommit is not the upstream commit");
  if (!Array.isArray(c.upstreamFiles) || c.upstreamFiles.length === 0) bad("conversion.upstreamFiles names no upstream file and SHA-256");
  else filesOk(r.id, c.upstreamFiles, r.upstream?.host, r.upstream?.repo, r.upstream?.commit, out, "upstream file");
  if (typeof c.script?.path !== "string" || !c.script.path.startsWith(SCRIPT_DIR)) bad(`conversion.script.path must name the committed script under ${SCRIPT_DIR}`);
  if (c.state === "pendingPublication") {
    if (c.script?.commit != null) bad("a pending conversion has no script commit yet (it is recorded with the published files)");
    if (c.tools != null || c.outputs != null || c.published != null) bad("a pending conversion has no tools, outputs or published repository yet");
    if ((r.files ?? []).length || r.sha256 != null || r.bytes != null || r.commitDate != null) bad("a pending conversion has no files, sha256, bytes or commitDate yet");
    if (r.form != null) bad("a pending conversion has no form yet (it is recorded with the published files)");
    return;
  }
  if (c.state !== "published") return bad(`conversion.state must be pendingPublication or published, not ${c.state}`);
  if (!HEX40.test(c.script?.commit ?? "")) bad("conversion.script.commit must be the 40-hex commit of the script that made the files");
  if (!c.tools || typeof c.tools !== "object" || Object.keys(c.tools).length === 0) bad("conversion.tools must name the tool versions");
  const p = c.published;
  if (!p || !["huggingface", "github"].includes(p.host) || typeof p.repo !== "string") return bad("conversion.published must name the owner's repository");
  if (!HEX40.test(p.commit ?? "")) {
    out.push(`MODEL_PIN_COMMIT: ${r.id}: conversion.published.commit must be 40 hex digits`);
    return bad("the published commit is not pinned");
  }
  if (typeof r.commitDate !== "string") bad("a published conversion records its commitDate");
  filesOk(r.id, r.files ?? [], p.host, p.repo, p.commit, out);
  digestOk(r, out);
  const outs = canonical([...(c.outputs ?? [])].map(({ name, sha256, bytes }) => ({ name, sha256, bytes })).sort((a, b) => (a.name < b.name ? -1 : 1)));
  const files = canonical([...(r.files ?? [])].map(({ name, sha256, bytes }) => ({ name, sha256, bytes })).sort((a, b) => (a.name < b.name ? -1 : 1)));
  if (outs !== files) bad("the published files are not the conversion's outputs (conversion.json)");
}

/** The package folders that hold a `models.lock.json`, bundled first, then staged. */
export function lockDirs(root) {
  const out = [];
  for (const base of ["resources/plugins/bundled", "resources/plugins/staged"]) {
    const abs = join(root, base);
    for (const pkg of existsSync(abs) ? readdirSync(abs).sort() : []) if (existsSync(join(abs, pkg, "models.lock.json"))) out.push(`${base}/${pkg}`);
  }
  return out;
}

/** Violations of one lock. `hasCard(path)` answers whether a card file exists (relative to the
 * lock's folder); `manifest` is the package's parsed manifest, or null. */
export function checkLock(lock, { hasCard, manifest }) {
  const out = [];
  const rows = lock?.models;
  if (!Array.isArray(rows)) return ["MODEL_PIN_ID: the lock has no models list"];
  const ids = new Set();
  for (const r of rows) {
    const id = r?.id;
    if (!ID.test(id ?? "")) out.push(`MODEL_PIN_ID: ${id}: an id is 1 to 128 of [a-z0-9-_.]`);
    if (ids.has(id)) out.push(`MODEL_PIN_ID: ${id}: listed twice`);
    ids.add(id);
    const u = r.upstream ?? {};
    if (!["github", "huggingface"].includes(u.host) || typeof u.repo !== "string" || !/^[\w.-]+\/[\w.-]+$/.test(u.repo)) out.push(`MODEL_PIN_URL: ${id}: upstream must name a github or huggingface repository`);
    if (!HEX40.test(u.commit ?? "")) out.push(`MODEL_PIN_COMMIT: ${id}: upstream.commit must be 40 hex digits`);
    if (!LICENCES.includes(r.license)) out.push(`MODEL_PIN_LICENCE: ${id}: ${r.license || "no licence"} is not on pl §18.2's list (${LICENCES.join(", ")})`);
    if (r.license === "CC-BY-4.0" && !(typeof r.attribution === "string" && r.attribution.trim())) out.push(`MODEL_PIN_ATTRIBUTION: ${id}: CC-BY-4.0 needs an attribution`);
    const l = r.licenceReadAt ?? {};
    if (l.commit !== u.commit) out.push(`MODEL_PIN_LICENCE_READ: ${id}: the licence was read at ${l.commit ?? "no commit"}, not the upstream commit ${u.commit}; re-read it at the pinned commit`);
    if (l.licence !== r.license) out.push(`MODEL_PIN_LICENCE_READ: ${id}: licenceReadAt.licence ${l.licence} is not the row's licence ${r.license}`);
    if (!/^\d{4}-\d{2}-\d{2}/.test(l.date ?? "")) out.push(`MODEL_PIN_LICENCE_READ: ${id}: licenceReadAt.date is missing`);
    // The card is named with `/` on every OS: node:path's own normalize would turn it into `\` on Windows.
    const card = posix.normalize(r.card ?? "");
    if (!/^cards\/[a-z0-9._-]+\.md$/.test(card) || card !== r.card) out.push(`MODEL_PIN_CARD: ${id}: card must be cards/<name>.md`);
    else if (!hasCard(card)) out.push(`MODEL_PIN_CARD: ${id}: ${card} does not exist`);
    if (!validNeededFor(r.neededFor)) out.push(`MODEL_PIN_NEEDED_FOR: ${id}: neededFor is "all", a language list or {except: [...]}`);
    if (r.source === "upstream") {
      if (r.conversion !== undefined) out.push(`MODEL_PIN_CONVERSION: ${id}: an upstream row has no conversion record`);
      filesOk(id, r.files ?? [], u.host, u.repo, u.commit, out);
      digestOk(r, out);
      if (typeof r.commitDate !== "string") out.push(`MODEL_PIN_COMMIT: ${id}: commitDate is missing`);
    } else if (r.source === "converted") conversionOk(r, out);
    else out.push(`MODEL_PIN_SOURCE: ${id}: source must be upstream or converted`);
  }
  for (const a of manifest?.contributes?.analyzers ?? []) {
    const langs = a.appliesTo?.languages;
    for (const m of a.models ?? []) {
      const r = rows.find((x) => x.id === m);
      if (!r) out.push(`MODEL_PIN_UNKNOWN: ${m}: analyzer ${a.id} lists a model the lock does not pin`);
      else if (r.conversion?.state === "pendingPublication" && validNeededFor(r.neededFor) && needed(r.neededFor, langs))
        out.push(`MODEL_PIN_UNPUBLISHED: ${m}: analyzer ${a.id} offers ${langs === undefined ? "every language" : langs.join(", ")} but the converted model is not published yet (the owner publishes it, then the lock pins its commit)`);
    }
  }
  for (const ref of manifest?.models ?? []) out.push(...modelRefOk(ref, rows));
  out.push(...languagesOk(manifest, rows));
  return out;
}

/**
 * Each manifest model's `languages` (8C Task 29) against its lock row's `neededFor`: `"all"` lists
 * none (it serves every language), a list is the same list, and `{except}` lists no excepted
 * language and, once the package names other languages, exactly those: the languages its other
 * rows and models list and its analyzers offer, never the row's own (re-check O1). While nothing
 * else names a language beyond the excepted ones (an analyzer offering none yet), an `except` row
 * is checked only for not naming them.
 */
function languagesOk(manifest, rows) {
  const out = [];
  const refs = manifest?.models ?? [];
  const offered = (manifest?.contributes?.analyzers ?? []).flatMap((a) => a.appliesTo?.languages ?? []);
  const same = (a, b) => a.length === b.length && [...a].sort().every((x, i) => x === [...b].sort()[i]);
  for (const ref of refs) {
    const r = rows.find((x) => x.id === ref?.id);
    if (r === undefined || !validNeededFor(r.neededFor)) continue;
    const has = Array.isArray(ref.languages) ? ref.languages : undefined;
    let want;
    let ok;
    if (r.neededFor === "all") ok = has === undefined;
    else if (Array.isArray(r.neededFor)) {
      want = r.neededFor;
      ok = has !== undefined && same(has, want);
    } else {
      const except = r.neededFor.except;
      const named = new Set([
        ...rows.filter((x) => x !== r).flatMap((x) => (Array.isArray(x.neededFor) ? x.neededFor : [])),
        ...refs.filter((m) => m !== ref).flatMap((m) => (Array.isArray(m?.languages) ? m.languages : [])),
        ...offered,
      ]);
      want = [...named].filter((l) => !except.includes(l)).sort();
      ok = has !== undefined && has.length > 0 && !has.some((l) => except.includes(l)) && (want.length === 0 || same(has, want));
    }
    if (!ok) {
      const wants = r.neededFor === "all" ? "every language (no languages key)" : want === undefined || want.length === 0 ? `any languages but ${r.neededFor.except.join(", ")}` : want.join(", ");
      out.push(`MODEL_PIN_LANGUAGES: ${r.id}: the manifest lists ${has === undefined ? "every language" : has.join(", ")}, the lock's neededFor wants ${wants}`);
    }
  }
  return out;
}

const fileKey = (files) => canonical([...files].map(({ name, url, sha256, bytes }) => ({ name, url, sha256, bytes })).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0)));

/** A manifest `ModelRef` (what the host fetches) against its lock row: a `url`-form row is the
 * `url` form (its sha256 the file's), a `files`-form row the `files` form (its sha256 the set
 * digest, also for one file); url or files, sha256, bytes and licence must all be the row's. */
function modelRefOk(ref, rows) {
  const out = [];
  const r = rows.find((x) => x.id === ref?.id);
  if (!r) return [`MODEL_PIN_UNKNOWN: ${ref?.id}: the manifest's models list a model the lock does not pin`];
  const bad = (field, why) => out.push(`MODEL_PIN_MANIFEST: ${r.id}: ${field}: ${why}`);
  if (r.source === "converted" && r.conversion?.state !== "published")
    return [`MODEL_PIN_UNPUBLISHED: ${r.id}: the manifest fetches a converted model that is not published yet (the owner publishes it, then the lock pins its commit)`];
  const files = r.files ?? [];
  if (r.form === "url") {
    if (ref.files !== undefined || ref.url === undefined) out.push(`MODEL_PIN_MANIFEST: ${r.id}: a single-file model uses the url form (its sha256 is the file's)`);
    else if (ref.url !== files[0].url) bad("url", `${ref.url} is not the lock's ${files[0].url}`);
  } else if (ref.url !== undefined || !Array.isArray(ref.files)) out.push(`MODEL_PIN_MANIFEST: ${r.id}: a file set uses the files form ([{name, url, sha256, bytes}], its sha256 the set digest)`);
  else if (fileKey(ref.files) !== fileKey(files)) bad("files", "the files are not the lock's (name, url, sha256, bytes)");
  if (ref.sha256 !== r.sha256) bad("sha256", `${ref.sha256} is not the lock's ${r.sha256}`);
  if (ref.bytes !== r.bytes) bad("bytes", `${ref.bytes} is not the lock's ${r.bytes}`);
  if (ref.license !== r.license) bad("license", `${ref.license} is not the lock's ${r.license}${LICENCES.includes(ref.license) ? "" : " (and not on pl §18.2's list)"}`);
  return out;
}

/** Violations of the ONNX Runtime pin against the root Cargo.toml's `ort` line. */
export function checkOrtPin(pin, cargoToml) {
  const out = [];
  const bad = (why) => out.push(`ORT_PIN: ${why}`);
  if (pin?.license !== "MIT") bad(`licence must be MIT, not ${pin?.license}`);
  if (!/^\d+\.\d+\.\d+$/.test(pin?.version ?? "")) bad("version must be x.y.z");
  if (!Number.isInteger(pin?.apiVersion) || String(pin.apiVersion) !== pin.version?.split(".")[1]) bad("apiVersion must be the release's minor version (the C API version)");
  // A backup names no host: its base is `${FIN_ORT_BACKUP}` from the environment (#791).
  const backups = pin?.backups === undefined ? [] : pin.backups;
  const template = (b) => typeof b === "string" && b.startsWith("${FIN_ORT_BACKUP}/") && b.includes("${archive}") && !b.replace(/\$\{(FIN_ORT_BACKUP|version|archive)\}/g, "").includes("$");
  if (!Array.isArray(backups) || !backups.every(template))
    bad("backups must be a list of templates that start with ${FIN_ORT_BACKUP}/, name ${archive} and use no other placeholder than ${version}");
  // The age check reads GitHub's release by this tag; a missing page then falls back to NuGet's
  // date (#791), so a tag that is not the version's would pass unnoticed.
  if (pin?.tag !== undefined && pin.tag !== `v${pin.version}`) bad(`tag must be v${pin?.version}`);
  for (const p of PLATFORMS) {
    const e = pin?.platforms?.[p];
    if (!e) {
      bad(`${p}: no entry (the pin names macOS arm64, Linux arm64, Linux x64 and Windows x64)`);
      continue;
    }
    if (e.url !== `https://github.com/microsoft/onnxruntime/releases/download/v${pin.version}/${e.archive}`) bad(`${p}: url must be Microsoft's v${pin.version} release asset ${e.archive}`);
    const dir = e.archive?.replace(/\.(tgz|zip)$/, "");
    if (!HEX64.test(e.sha256 ?? "") || !(e.bytes > 0)) bad(`${p}: the archive needs a 64-hex sha256 and its bytes`);
    if (!e.lib?.startsWith(`${dir}/lib/`) || !HEX64.test(e.libSha256 ?? "")) bad(`${p}: lib must be under ${dir}/lib/ with a 64-hex libSha256`);
    for (const n of ["LICENSE", "ThirdPartyNotices.txt"]) if (!HEX64.test(e.notices?.[`${dir}/${n}`] ?? "")) bad(`${p}: notices must pin ${dir}/${n}`);
  }
  // The line without its comment (no `#` appears inside the line's strings).
  const line = cargoToml
    .split("\n")
    .map((l) => l.replace(/#.*$/, ""))
    .find((l) => /^\s*ort\s*=/.test(l));
  if (!line) bad("Cargo.toml [workspace.dependencies] has no ort line");
  else {
    if (!line.includes(`version = "${pin?.ortCrate}"`)) bad(`Cargo.toml: ort must be pinned at ${pin?.ortCrate} (the crate whose C API version is ${pin?.apiVersion})`);
    if (!/default-features\s*=\s*false/.test(line)) bad("Cargo.toml: ort must set default-features = false (the defaults download binaries)");
    for (const f of ORT_BINARY_FEATURES) if (line.includes(`"${f}"`)) bad(`Cargo.toml: ort enables ${f}`);
    if (!line.includes('"load-dynamic"')) bad("Cargo.toml: ort must enable load-dynamic");
  }
  return out;
}

const NC_ND_SA = /(^|[-\s])(NC|ND|SA)([-\s]|$)/i;

/** Violations of the corpus list. */
export function checkCorpora(doc) {
  const out = [];
  if (!Array.isArray(doc?.corpora) || doc.corpora.length === 0) return ["CORPUS_PIN: corpora.json lists no corpora"];
  for (const c of doc.corpora) {
    const bad = (why) => out.push(`CORPUS_PIN: ${c.id}: ${why}`);
    if (!CORPUS_LICENCES.includes(c.licence) || NC_ND_SA.test(c.licence ?? "")) bad(`licence ${c.licence} is not CC-BY-4.0, CC0-1.0 or public domain`);
    if (!/^\d{4}-\d{2}-\d{2}/.test(c.releaseDate ?? "")) bad("releaseDate is missing");
    if (!Array.isArray(c.archives) || c.archives.length === 0) bad("no archives (every corpus names the archives it is used from)");
    for (const a of c.archives ?? []) {
      if (!/^https:\/\//.test(a.url ?? "") && a.url !== null) bad(`${a.name}: url must be https (or null when only an account can download it)`);
      if (a.sha256 == null ? !(typeof a.sha256Owed === "string" && a.sha256Owed) : !HEX64.test(a.sha256)) bad(`${a.name}: sha256 must be 64 hex digits, or null with sha256Owed saying who records it`);
    }
    for (const f of c.files ?? []) if (!CORPUS_LICENCES.includes(f.licence) || NC_ND_SA.test(f.licence ?? "")) bad(`${f.path}: licence ${f.licence} is refused (no NC, ND or SA file enters any list)`);
    if (c.terms?.required && !(c.terms.accepted === true || typeof c.terms.owedBy === "string")) bad("its download terms are neither accepted nor owed by someone");
  }
  return out;
}

/** Violations of every package's lock against the package's bundled manifest
 * (`resources/plugins/bundled/<pkg>/finisher-plugin.json`, whether the lock is bundled or still
 * staged), a package with a lock in both places, and a bundled manifest that names analyzers or
 * models with no lock anywhere. */
export function checkLocks(root) {
  const out = [];
  const read = (p) => JSON.parse(readFileSync(join(root, p), "utf8"));
  const dirs = lockDirs(root);
  const pkgs = new Map();
  for (const dir of dirs) {
    const pkg = dir.split("/").pop();
    if (pkgs.has(pkg)) out.push(`MODEL_PIN_DUPLICATE_LOCK: ${pkg}: a lock in both ${pkgs.get(pkg)} and ${dir}; keep one`);
    else pkgs.set(pkg, dir);
  }
  for (const dir of dirs) {
    const pkg = dir.split("/").pop();
    const mpath = `resources/plugins/bundled/${pkg}/finisher-plugin.json`;
    const manifest = existsSync(join(root, mpath)) ? read(mpath) : null;
    const v = checkLock(read(`${dir}/models.lock.json`), { hasCard: (p) => existsSync(join(root, dir, p)), manifest });
    out.push(...v.map((x) => `${x} (${dir}/models.lock.json)`));
  }
  const bundled = join(root, "resources/plugins/bundled");
  for (const pkg of existsSync(bundled) ? readdirSync(bundled).sort() : []) {
    const mpath = `resources/plugins/bundled/${pkg}/finisher-plugin.json`;
    if (!existsSync(join(root, mpath)) || pkgs.has(pkg)) continue;
    const m = read(mpath);
    if ((m.contributes?.analyzers ?? []).length || (m.models ?? []).length)
      out.push(`MODEL_PIN_NO_LOCK: resources/plugins/bundled/${pkg}: its manifest names analyzers or models but no models.lock.json pins them (bundled or staged)`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const found = [];
  const read = (p) => JSON.parse(readFileSync(join(root, p), "utf8"));
  try {
    found.push(...checkLocks(root));
    found.push(...checkOrtPin(read("third_party/onnxruntime.json"), readFileSync(join(root, "Cargo.toml"), "utf8")));
    found.push(...checkCorpora(read("testdata/speech-gate/corpora.json")));
  } catch (e) {
    found.push(`MODEL_PIN_GATE: ${e.message}`);
  }
  report(found);
}
