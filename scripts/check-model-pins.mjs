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
// - `id` unique, 1–128 of [a-z0-9-_.] (8B's ModelRef id); `source` upstream | converted | trained;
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
// - `trained` rows (8C Task 24, plan Decision 25) are models we train ourselves. They ship inside
//   the package folder, so the host never fetches one: no manifest ModelRef and no analyzer
//   `models` list may name one. No `upstream`, `licenceReadAt` or `conversion`. Shape:
//     {id, purpose, source: "trained", license, attribution, card, neededFor,
//      packaged: "data/<name>", form: "url", sha256, bytes,
//      files: [{name: <name>, sha256, bytes, url?}],
//      training: {state: "pendingPublication" | "published", data: [<corpus id>...],
//                 tools: {<tool>: <version>...}, published?: {host, repo, commit}},
//      commitDate?}
//   `packaged` is the one file (form `url`), its SHA-256 and size the row's, checked against
//   the file in the package folder; `training.data` names corpus ids of `corpora.json`.
//   `pendingPublication`: no `published`, no file URL, no `commitDate`, and no analyzer of the
//   package may offer a language the row is needed for (`MODEL_PIN_UNPUBLISHED`). `published`: the
//   owner's repository (`host` huggingface | github, `repo`, 40-hex `commit`), a `commitDate`,
//   and the file's URL commit-pinned there; `check-model-age.mjs` fails a pending row and
//   holds a published one to the same date and licence rules as a published conversion (no
//   minimum age for our own publications: owner decision 2026-11-28).
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { ORT_BINARY_FEATURES } from "./check-crate-deps.mjs";
import { report, rootArg } from "./walk.mjs";

/** pl §18.2: the licences a model may carry. */
export const LICENCES = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "CC0-1.0", "CC-BY-4.0"];
/** Corpus licences (owner decision 6: no NC, ND or SA anywhere). */
export const CORPUS_LICENCES = ["CC-BY-4.0", "CC0-1.0", "PD"];
/** A listed file's own licence (`testdata/speech-gate/PROTOCOL.md` §1: public domain, CC0 or CC BY
 * of any version; no NC, ND or SA). `CC-BY` is CC BY whose version the file's licence text does
 * not state (MUSAN's FMA blocks); such a text must be one of FMA's own forms ([`FMA_BY`]). */
export const FILE_LICENCES = ["CC-BY-1.0", "CC-BY-2.0", "CC-BY-2.5", "CC-BY-3.0", "CC-BY-4.0", "CC-BY", "CC0-1.0", "PD"];
/** Any restriction a permissive licence does not carry: share-alike, non-commercial, no
 * derivatives, personal use, a prohibition. Checked on every file's `licenceText`. */
const RESTRICTED_TEXT = /share[\s-]*alike|commercial|no[\s-]*deriv|\bby-(?:sa|nc|nd)\b|\b(?:nc|nd|sa)\b|personal\s+use|no\s+modif|modifications?\s+(?:not\s+)?(?:allowed|prohibited|forbidden)|prohibit|forbid|not\s+for\b/i;
/** FMA's wording for CC BY without a version: "<work> by <artist> is licensed under a (Creative
 * Commons) Attribution License.", optionally followed by its CC+ sentence ("Permissions beyond
 * the scope of this license may be available at <url> [or contact artist via email]."). */
const FMA_BY = /^[^\n]+ by [^\n]+ is licensed under a (?:Creative Commons )?Attribution License\.(?: Permissions beyond the scope of this license may be available at \S+(?: or contact artist via email)?\.)?$/;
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

/** A file's sha256, bytes and name, whatever its URL. */
function fileFieldsOk(id, f, out, what = "file") {
  if (!HEX64.test(f.sha256 ?? "")) out.push(`MODEL_PIN_SHA: ${id}: ${what} ${f.name}: sha256 must be 64 lower-case hex digits`);
  if (!(Number.isInteger(f.bytes) && f.bytes > 0)) out.push(`MODEL_PIN_BYTES: ${id}: ${what} ${f.name}: bytes must be a positive integer`);
  if (!FILE_NAME.test(f.name ?? "")) out.push(`MODEL_PIN_URL: ${id}: ${what} name ${f.name} is not a plain name`);
}

function filesOk(id, files, host, repo, commit, out, what = "file") {
  for (const f of files) {
    if (!pinnedUrl(f.url, host, repo, commit)) out.push(`MODEL_PIN_URL: ${id}: ${what} ${f.name}: ${f.url} is not pinned at ${repo}@${commit} on ${host}`);
    fileFieldsOk(id, f, out, what);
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

/** A model we train ourselves (Decision 25): one file shipped in the package's `data/`, then
 * published by the owner at that hash. */
function trainedOk(r, { packagedFile, corpusIds }, out) {
  const bad = (why) => out.push(`MODEL_PIN_TRAINED: ${r.id}: ${why}`);
  for (const k of ["upstream", "licenceReadAt", "conversion"]) if (k in r) bad(`a trained row has no ${k} (it is ours, trained, not fetched or converted)`);
  const files = r.files ?? [];
  const name = /^data\/([^/]+)$/.exec(r.packaged ?? "")?.[1];
  if (!name || !FILE_NAME.test(name)) bad("packaged must be data/<name>, the file inside the package folder");
  else {
    if (r.form !== "url" || files.length !== 1 || files[0].name !== name) bad(`a trained row is the url form with one file, ${name}`);
    const buf = packagedFile(r.packaged);
    if (!buf) bad(`${r.packaged} does not exist in the package folder`);
    else {
      const sha = createHash("sha256").update(buf).digest("hex");
      if (sha !== r.sha256) out.push(`MODEL_PIN_SHA: ${r.id}: ${r.packaged} has SHA-256 ${sha}, the row says ${r.sha256}`);
      if (buf.length !== r.bytes) out.push(`MODEL_PIN_BYTES: ${r.id}: ${r.packaged} is ${buf.length} bytes, the row says ${r.bytes}`);
    }
  }
  digestOk(r, out);
  const t = r.training;
  if (!t || typeof t !== "object") return bad("a trained row needs its training record");
  if (!Array.isArray(t.data) || t.data.length === 0 || !t.data.every((d) => typeof d === "string" && d)) bad("training.data must list the corpus ids it was trained on");
  else if (corpusIds) for (const d of t.data) if (!corpusIds.includes(d)) bad(`training.data: ${d} is not a corpus of testdata/speech-gate/corpora.json`);
  if (!t.tools || typeof t.tools !== "object" || Array.isArray(t.tools) || Object.keys(t.tools).length === 0) bad("training.tools must name the tool versions");
  if (t.state === "pendingPublication") {
    if (t.published != null) bad("a pending trained model has no published repository yet");
    if (files.some((f) => f.url != null)) bad("a pending trained model's file has no url yet (it is recorded with the published commit)");
    if (r.commitDate != null) bad("a pending trained model has no commitDate yet");
    for (const f of files) fileFieldsOk(r.id, f, out);
    return;
  }
  if (t.state !== "published") return bad(`training.state must be pendingPublication or published, not ${t.state}`);
  const p = t.published;
  if (!p || !["huggingface", "github"].includes(p.host) || typeof p.repo !== "string") return bad("training.published must name the owner's repository");
  if (!HEX40.test(p.commit ?? "")) return out.push(`MODEL_PIN_COMMIT: ${r.id}: training.published.commit must be 40 hex digits`);
  if (typeof r.commitDate !== "string") bad("a published trained model records its commitDate");
  filesOk(r.id, files, p.host, p.repo, p.commit, out);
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

/** Violations of one lock. `hasCard(path)` answers whether a card file exists and
 * `packagedFile(path)` gives a packaged file's bytes or null (both relative to the lock's
 * folder); `manifest` is the package's parsed manifest, or null; `corpusIds` the corpus ids of
 * `corpora.json` a trained row's `training.data` must name (absent: not checked). */
export function checkLock(lock, { hasCard, packagedFile = () => null, manifest, corpusIds }) {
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
    if (r.source !== "trained") {
      if (!["github", "huggingface"].includes(u.host) || typeof u.repo !== "string" || !/^[\w.-]+\/[\w.-]+$/.test(u.repo)) out.push(`MODEL_PIN_URL: ${id}: upstream must name a github or huggingface repository`);
      if (!HEX40.test(u.commit ?? "")) out.push(`MODEL_PIN_COMMIT: ${id}: upstream.commit must be 40 hex digits`);
      const l = r.licenceReadAt ?? {};
      if (l.commit !== u.commit) out.push(`MODEL_PIN_LICENCE_READ: ${id}: the licence was read at ${l.commit ?? "no commit"}, not the upstream commit ${u.commit}; re-read it at the pinned commit`);
      if (l.licence !== r.license) out.push(`MODEL_PIN_LICENCE_READ: ${id}: licenceReadAt.licence ${l.licence} is not the row's licence ${r.license}`);
      if (!/^\d{4}-\d{2}-\d{2}/.test(l.date ?? "")) out.push(`MODEL_PIN_LICENCE_READ: ${id}: licenceReadAt.date is missing`);
    }
    if (!LICENCES.includes(r.license)) out.push(`MODEL_PIN_LICENCE: ${id}: ${r.license || "no licence"} is not on pl §18.2's list (${LICENCES.join(", ")})`);
    if (r.license === "CC-BY-4.0" && !(typeof r.attribution === "string" && r.attribution.trim())) out.push(`MODEL_PIN_ATTRIBUTION: ${id}: CC-BY-4.0 needs an attribution`);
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
    else if (r.source === "trained") trainedOk(r, { packagedFile, corpusIds }, out);
    else out.push(`MODEL_PIN_SOURCE: ${id}: source must be upstream, converted or trained`);
  }
  for (const a of manifest?.contributes?.analyzers ?? []) {
    const langs = a.appliesTo?.languages;
    for (const m of a.models ?? []) {
      const r = rows.find((x) => x.id === m);
      if (!r) out.push(`MODEL_PIN_UNKNOWN: ${m}: analyzer ${a.id} lists a model the lock does not pin`);
      else if (r.source === "trained") out.push(`MODEL_PIN_MANIFEST: ${m}: analyzer ${a.id} lists a trained model; it ships in the package's ${r.packaged ?? "data/"}, the host never fetches it`);
      else if (r.conversion?.state === "pendingPublication" && validNeededFor(r.neededFor) && needed(r.neededFor, langs))
        out.push(`MODEL_PIN_UNPUBLISHED: ${m}: analyzer ${a.id} offers ${langs === undefined ? "every language" : langs.join(", ")} but the converted model is not published yet (the owner publishes it, then the lock pins its commit)`);
    }
  }
  // A trained file ships in the package itself, read by its analyzers, so none of them may offer
  // a language the row is needed for until the file is published (as for a pending conversion).
  for (const r of rows) {
    if (r?.source !== "trained" || r.training?.state === "published" || !validNeededFor(r.neededFor)) continue;
    for (const a of manifest?.contributes?.analyzers ?? []) {
      const langs = a.appliesTo?.languages;
      if (needed(r.neededFor, langs))
        out.push(`MODEL_PIN_UNPUBLISHED: ${r.id}: analyzer ${a.id} offers ${langs === undefined ? "every language" : langs.join(", ")} but the package's trained ${r.packaged ?? "file"} is not published yet (the owner publishes it, then the lock pins its commit)`);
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
  if (r.source === "trained") return [`MODEL_PIN_MANIFEST: ${r.id}: a trained model ships in the package's ${r.packaged ?? "data/"}, never as a manifest ModelRef the host fetches`];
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
  if (pin?.nuget !== undefined) out.push(...checkOrtNuget(pin));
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

/** NuGet's .NET runtime ids of the pinned platforms (#228). */
const NUGET_RID = { "darwin-arm64": "osx-arm64", "linux-arm64": "linux-arm64", "linux-x64": "linux-x64", "win32-x64": "win-x64" };

/** Violations of the pin's NuGet fallback (#228): NuGet's own package of the pinned version, a
 * download cap, both notices pinned (SHA-256 and bytes), each library the platform's main one under
 * `runtimes/<rid>/native/` with a `libBytes` to cap it, and darwin-arm64 never served by it
 * (NuGet's osx-arm64 dylib is another build than the pin's, #791). */
function checkOrtNuget(pin) {
  const out = [];
  const bad = (why) => out.push(`ORT_PIN: nuget: ${why}`);
  const n = pin.nuget;
  const v = pin.version;
  const file = `microsoft.ml.onnxruntime.${v}.nupkg`;
  if (n?.url !== `https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/${v}/${file}`) bad(`url must be nuget.org's flat-container package of Microsoft.ML.OnnxRuntime ${v}`);
  if (n?.file !== file) bad(`file must be ${file}`);
  if (!(Number.isInteger(n?.maxBytes) && n.maxBytes > 0)) bad("maxBytes must cap the download");
  for (const k of ["LICENSE", "ThirdPartyNotices.txt"]) {
    const v = n?.notices?.[k];
    if (!HEX64.test(v?.sha256 ?? "") || !(Number.isInteger(v?.bytes) && v.bytes > 0)) bad(`notices must pin ${k} by sha256 and bytes (its inflate cap)`);
  }
  for (const [p, member] of Object.entries(n?.libs ?? {})) {
    if (p === "darwin-arm64") {
      bad("darwin-arm64 must not be served by NuGet (its osx-arm64 dylib is not the pinned build, #791)");
      continue;
    }
    const rid = NUGET_RID[p];
    const name = p.startsWith("win32-") ? "onnxruntime.dll" : "libonnxruntime.so";
    if (!rid) bad(`${p} is not a pinned platform`);
    else if (member !== `runtimes/${rid}/native/${name}`) bad(`${p}: the library must be runtimes/${rid}/native/${name}`);
    if (rid && !(pin.platforms?.[p]?.libBytes > 0)) bad(`${p}: needs the platform's libBytes (the inflate cap)`);
  }
  if (typeof n?.refused?.["darwin-arm64"] !== "string") bad("refused must say why darwin-arm64 is not served (#791)");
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
    for (const f of c.files ?? []) {
      if (!FILE_LICENCES.includes(f.licence) || NC_ND_SA.test(f.licence ?? "")) bad(`${f.path}: licence ${f.licence} is refused (no NC, ND or SA file enters any list)`);
      else if (f.licenceText !== undefined && (typeof f.licenceText !== "string" || RESTRICTED_TEXT.test(f.licenceText)))
        bad(`${f.path}: its licenceText names a restriction (NC, ND, SA, personal use or a prohibition): ${f.licenceText}`);
      else if (f.licence === "CC-BY" && !(typeof f.licenceText === "string" && FMA_BY.test(f.licenceText)))
        bad(`${f.path}: an unversioned CC-BY needs its licenceText in FMA's Attribution form ("<work> by <artist> is licensed under a Attribution License.")`);
    }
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
  const CORPORA = "testdata/speech-gate/corpora.json";
  const corpora = existsSync(join(root, CORPORA)) ? read(CORPORA).corpora : undefined;
  const corpusIds = Array.isArray(corpora) ? corpora.map((c) => c?.id) : undefined;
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
    const packagedFile = (p) => (existsSync(join(root, dir, p)) ? readFileSync(join(root, dir, p)) : null);
    const v = checkLock(read(`${dir}/models.lock.json`), { hasCard: (p) => existsSync(join(root, dir, p)), packagedFile, manifest, corpusIds });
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
