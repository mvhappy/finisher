// Eval fixture gate (plan 7H Task 2; in `pnpm gates`, offline). Evaluation data is
// permissively licensed only (AGENTS.md) and no media is committed (sp6 §13.3): fixtures are
// pinned by hash in `evals/fixtures.json` and live in the local cache (`FIN_MEDIA_FIXTURES`,
// filled by `scripts/fixture-cache.mjs`).
//
// The manifest is `{v: 1, items: [...]}`; an item (plan Decision 6) is
//   {id, source, release, file, sha256, bytes, licence, licenceUrl, licenceReadAt, attribution,
//    url?, member?: {path, within}, segment?, derived?: {from, recipe}}
// - `id` 1–64 of [a-z0-9-], unique; `file` one plain file name; `sha256` 64 hex; `bytes` > 0;
// - `licence` an SPDX id on the allow-list; **any NC, ND or SA term fails** (in the id, the
//   licence URL or spelled out); `licenceUrl` the https page the licence was read on, and
//   `licenceReadAt` the date it was read (YYYY-MM-DD, not in the future): every pin re-reads it;
// - exactly one of `url` (https, a fetched item) or `derived` (rebuilt from other items);
// - `member` (with `url` only): the item is one file inside the `.tar.gz` or `.zip` at `url`, at
//   the plain relative `path`; at most `within` bytes of the archive are read for it;
// - `derived.from` one id or a list of ids of other items, no cycle, each with the derived item's
//   licence; `derived.recipe` one of RECIPES (a segment cut also names `segment {startUs, endUs}`,
//   and so may an `amiWords` table); a word table's `asset` is the asset id in the task's
//   project, `<tag>` standing for the project's tag (`a1_<tag>`).
// Every `evals/tasks/*/task.json` may name only manifest items in `fixtures[].ref` and
// `words.fixture`, and no
// media or corpus file may sit in a tracked (or untracked, unignored) path.
// One exception (owner decision 2026-11-19): codec conformance vectors in VECTOR_DIR, exactly that
// folder, each listed in its MANIFEST.json `{v: 1, vectors: [{file, url, licence, licensor,
// sha256, bytes}]}` with a matching hash and size, a licence in VECTOR_LICENCES, at most
// VECTOR_MAX_FILE bytes each and VECTOR_MAX_TOTAL bytes together.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

export const MANIFEST = "evals/fixtures.json";
/** The SPDX ids a fixture may carry (plan 7H Global Constraints, Data). */
export const LICENCES = ["CC0-1.0", "CC-BY-2.5", "CC-BY-3.0", "CC-BY-4.0", "LicenseRef-PublicDomain"];
const ID = /^[a-z0-9][a-z0-9-]{0,63}$/;
const FILE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
const HEX64 = /^[0-9a-f]{64}$/;
const DATE = /^(\d{4})-(\d{2})-(\d{2})$/;
const KEYS = ["id", "source", "release", "url", "member", "file", "sha256", "bytes", "licence", "licenceUrl", "licenceReadAt", "attribution", "segment", "derived"];
/** A word table's asset: a plain name, or a minted asset id with the task's tag placeholder. */
const ASSET = /^([A-Za-z0-9][A-Za-z0-9._-]{0,127}|[a-z]+\d+_<tag>)$/;
/** The recipes that read `segment`. */
const SEGMENTED = ["segment", "amiWords"];
/** NC, ND or SA as a licence term: `-nc`, `_SA`, `by-nc-sa`, or spelled out. */
const RESTRICTED = /(^|[^a-z])(nc|nd|sa)([^a-z]|$)|non-?commercial|no-?deriv|share-?alike/i;

/** The recipe kinds `fixture-cache.mjs derive` runs, and each one's keys. */
export const RECIPES = {
  // A cut of [startUs, endUs) of one source (the item's `segment`), by `method`.
  segment: { keys: ["kind", "method"], methods: ["wav"] },
  // The sources joined in order (WAV of one format).
  concat: { keys: ["kind"] },
  // AMI words XML (one source per speaker) into a word table for `asset`.
  amiWords: { keys: ["kind", "asset", "speakers", "meetings", "fillers"] },
  // A corpus transcript and its utterances' audio into one row per utterance.
  utterances: { keys: ["kind", "transcript", "asset", "assets"] },
  // A word table (one source) into SubRip, one cue per row.
  srt: { keys: ["kind"] },
};

/** Media and corpus files that never sit in a tracked path (TypeScript `.ts` and `.d.mts` are not media). */
const MEDIA = /(?<!\.d)\.mts$|\.(mp4|m4v|mov|mkv|webm|avi|mxf|m2ts|ogv|mpg|mpeg|3gp|y4m|ivf|obu|h264|264|h265|265|hevc|wav|flac|mp3|m4a|aac|ogg|oga|opus|aif|aiff|caf|wma|sph|zip|tar|gz|tgz|xz|bz2|7z|textgrid|stm)$|\.words\.xml$|\.trans\.txt$|(^|\/)(transcripts|segments)\.txt$/i;
/** No tracked file outside `archive/` is bigger (no allow-list: the largest tracked file is far below). */
export const MAX_TRACKED_BYTES = 5 * 1024 * 1024;

/** The one folder where listed conformance vectors may be committed, and what it may hold. */
export const VECTOR_DIR = "crates/fin-codecs/tests/data/vp9";
export const VECTOR_MANIFEST = `${VECTOR_DIR}/MANIFEST.json`;
export const VECTOR_LICENCES = ["BSD-3-Clause"];
export const VECTOR_MAX_FILE = 256 * 1024;
export const VECTOR_MAX_TOTAL = 2 * 1024 * 1024;
const VECTOR_KEYS = ["file", "url", "licence", "licensor", "sha256", "bytes"];

const str = (v) => typeof v === "string" && v.trim() !== "";
const fromList = (from) => (typeof from === "string" ? [from] : from);

function validDate(s) {
  const m = DATE.exec(s ?? "");
  if (!m) return false;
  const d = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3]));
  return d.getUTCFullYear() === +m[1] && d.getUTCMonth() === +m[2] - 1 && d.getUTCDate() === +m[3];
}

function httpsUrl(s) {
  try {
    return str(s) && new URL(s).protocol === "https:";
  } catch {
    return false;
  }
}

function checkLicence(it, at, today, errs) {
  const terms = [it.licence, it.licenceUrl].filter((x) => typeof x === "string");
  if (terms.some((t) => RESTRICTED.test(t))) errs.push(`${at}: licence ${it.licence} (${it.licenceUrl}) has an NC, ND or SA term; evaluation data is permissive only`);
  else if (!LICENCES.includes(it.licence)) errs.push(`${at}: licence ${JSON.stringify(it.licence)} is not on the allow-list (${LICENCES.join(", ")})`);
  if (!httpsUrl(it.licenceUrl)) errs.push(`${at}: licenceUrl must be the https page the licence was read on`);
  if (!validDate(it.licenceReadAt)) errs.push(`${at}: licenceReadAt must be the date the licence was read (YYYY-MM-DD)`);
  else if (it.licenceReadAt > today) errs.push(`${at}: licenceReadAt ${it.licenceReadAt} is in the future`);
  if (!str(it.attribution)) errs.push(`${at}: attribution is missing`);
}

function checkRecipe(it, at, byId, errs) {
  const { from, recipe } = it.derived;
  const ids = fromList(from);
  if (!Array.isArray(ids) || !ids.length || !ids.every(str)) {
    errs.push(`${at}: derived.from must be an item id or a list of them`);
    return;
  }
  for (const f of ids) {
    const src = byId.get(f);
    if (!src) errs.push(`${at}: derived from unknown item ${f}`);
    else if (src.licence !== it.licence) errs.push(`${at}: licence ${it.licence} differs from its source ${f} (${src.licence})`);
  }
  const kind = RECIPES[recipe?.kind];
  if (!kind) {
    errs.push(`${at}: unknown recipe kind ${recipe?.kind} (${Object.keys(RECIPES).join(", ")})`);
    return;
  }
  for (const k of Object.keys(recipe)) if (!kind.keys.includes(k)) errs.push(`${at}: recipe has an unknown key ${k}`);
  if (recipe.kind === "segment") {
    if (ids.length !== 1) errs.push(`${at}: a segment is cut from one source`);
    if (!kind.methods.includes(recipe.method)) errs.push(`${at}: segment method ${recipe.method} is not one of ${kind.methods.join(", ")}`);
  }
  if (recipe.kind === "srt" && ids.length !== 1) errs.push(`${at}: srt is made from one word table`);
  if (recipe.kind === "utterances") {
    if (!ids.includes(recipe.transcript)) errs.push(`${at}: utterances.transcript must be one of its sources`);
    if ((recipe.asset === undefined) === (recipe.assets === undefined)) errs.push(`${at}: utterances needs exactly one of asset or assets`);
    else if (recipe.asset !== undefined && !ASSET.test(recipe.asset)) errs.push(`${at}: utterances.asset ${JSON.stringify(recipe.asset)} is not an asset id`);
    else if (recipe.assets !== undefined) {
      if (!Array.isArray(recipe.assets) || recipe.assets.length !== ids.length - 1) errs.push(`${at}: utterances.assets must name one asset per utterance source`);
      else if (!recipe.assets.every((a) => ASSET.test(a ?? ""))) errs.push(`${at}: utterances.assets holds a name that is not an asset id`);
    }
  }
  if (recipe.kind === "amiWords") {
    if (!ASSET.test(recipe.asset ?? "")) errs.push(`${at}: amiWords needs the asset id the words belong to`);
    if ((recipe.speakers === undefined) === (recipe.meetings === undefined)) errs.push(`${at}: amiWords needs exactly one of speakers or meetings`);
    else if (recipe.meetings !== undefined) {
      if (!ids.includes(recipe.meetings)) errs.push(`${at}: amiWords.meetings must be one of its sources (AMI's corpusResources/meetings.xml)`);
    } else {
      const sp = recipe.speakers;
      if (typeof sp !== "object" || Object.keys(sp).sort().join() !== [...ids].sort().join() || !Object.values(sp).every(str)) {
        errs.push(`${at}: amiWords.speakers must name a speaker for each source`);
      }
    }
    if (recipe.fillers !== undefined && !(Array.isArray(recipe.fillers) && recipe.fillers.every(str))) errs.push(`${at}: amiWords.fillers must be a list of words`);
  }
}

function checkMember(it, at, errs) {
  const { member } = it;
  if (it.url === undefined) return errs.push(`${at}: member is only with a url (the archive it is read from)`);
  if (!member || typeof member !== "object" || Array.isArray(member)) return errs.push(`${at}: member must be {path, within}`);
  for (const k of Object.keys(member)) if (!["path", "within"].includes(k)) errs.push(`${at}: member has an unknown key ${k}`);
  const p = member.path;
  const plain = typeof p === "string" && p !== "" && !p.startsWith("/") && !p.includes("\\") && p.split("/").every((seg) => seg !== "" && seg !== "." && seg !== "..");
  if (!plain) errs.push(`${at}: member path ${JSON.stringify(p)} must be a plain relative path inside the archive`);
  if (!(Number.isSafeInteger(member.within) && member.within >= (it.bytes ?? 0) && member.within > 0)) errs.push(`${at}: member.within must be how many archive bytes at most are read for it (at least its bytes)`);
  let path = "";
  try {
    path = new URL(it.url).pathname;
  } catch {}
  if (!/\.(tar\.gz|tgz|zip)$/i.test(path)) errs.push(`${at}: a member is read from a .tar.gz, .tgz or .zip url`);
}

function checkCycles(items, byId, errs) {
  const state = new Map(); // id → 1 visiting, 2 done
  const visit = (id, path) => {
    if (state.get(id) === 2) return;
    if (state.get(id) === 1) {
      errs.push(`${MANIFEST}: derived items form a cycle: ${[...path, id].join(" → ")}`);
      return;
    }
    state.set(id, 1);
    const it = byId.get(id);
    for (const f of it?.derived ? (fromList(it.derived.from) ?? []) : []) if (byId.has(f)) visit(f, [...path, id]);
    state.set(id, 2);
  };
  for (const it of items) visit(it.id, []);
}

/** Every error of a parsed manifest. `today` (YYYY-MM-DD) bounds `licenceReadAt`;
 * `allowLoopback` admits an `http://127.0.0.1:<port>/` url (the cache's tests; never the gate). */
export function checkManifest(m, { today = new Date().toISOString().slice(0, 10), allowLoopback = false } = {}) {
  const errs = [];
  if (m?.v !== 1) errs.push(`${MANIFEST}: v must be 1`);
  if (!Array.isArray(m?.items)) return [...errs, `${MANIFEST}: items must be a list`];
  const byId = new Map();
  for (const it of m.items) {
    if (byId.has(it?.id)) errs.push(`${MANIFEST}: item ${it.id} is listed twice`);
    else byId.set(it?.id, it);
  }
  m.items.forEach((it, i) => {
    const at = `${MANIFEST}: ${ID.test(it?.id ?? "") ? it.id : `items[${i}]`}`;
    if (!it || typeof it !== "object") return errs.push(`${at}: not an object`);
    for (const k of Object.keys(it)) if (!KEYS.includes(k)) errs.push(`${at}: unknown key ${k}`);
    if (!ID.test(it.id ?? "")) errs.push(`${at}: id must be 1–64 of [a-z0-9-]`);
    if (!str(it.source)) errs.push(`${at}: source is missing`);
    if (!str(it.release)) errs.push(`${at}: release is missing`);
    if (!FILE.test(it.file ?? "")) errs.push(`${at}: file must be one plain file name`);
    if (!HEX64.test(it.sha256 ?? "")) errs.push(`${at}: sha256 must be 64 lower-case hex`);
    if (!(Number.isSafeInteger(it.bytes) && it.bytes > 0)) errs.push(`${at}: bytes must be a positive integer`);
    checkLicence(it, at, today, errs);
    if (it.url !== undefined && it.derived !== undefined) errs.push(`${at}: has both url and derived`);
    else if (it.derived !== undefined) checkRecipe(it, at, byId, errs);
    else if (it.url === undefined) errs.push(`${at}: needs a url or derived`);
    else if (!httpsUrl(it.url) && !(allowLoopback && /^http:\/\/127\.0\.0\.1:\d+\//.test(it.url))) errs.push(`${at}: url must be https`);
    if (it.member !== undefined) checkMember(it, at, errs);
    const seg = it.segment;
    const isSegment = it.derived?.recipe?.kind === "segment";
    if (seg !== undefined || isSegment) {
      const ok = seg && Number.isSafeInteger(seg.startUs) && Number.isSafeInteger(seg.endUs) && seg.startUs >= 0 && seg.startUs < seg.endUs && Object.keys(seg).length === 2;
      if (!ok) errs.push(`${at}: segment must be {startUs, endUs} with 0 ≤ startUs < endUs`);
      if (!SEGMENTED.includes(it.derived?.recipe?.kind)) errs.push(`${at}: segment is only for a ${SEGMENTED.join(" or ")} recipe`);
    }
  });
  checkCycles(m.items, byId, errs);
  return errs;
}

/** The conformance vectors (media files directly in VECTOR_DIR, `names` the plain file names
 * found there) against VECTOR_MANIFEST: an entry, hash, size, licence and the caps each. */
function checkVectors(root, names) {
  const errs = [];
  const at = (f) => `${VECTOR_DIR}/${f}`;
  let entries = [];
  // A link is refused, the manifest's or a vector's: a clean checkout may lack its target.
  const kind = lstatOf(join(root, VECTOR_MANIFEST));
  if (kind !== undefined && !kind.isFile()) return [`${VECTOR_MANIFEST}: not a regular file`];
  const raw = kind === undefined ? undefined : readFileSync(join(root, VECTOR_MANIFEST), "utf8");
  if (raw === undefined) {
    if (names.length) errs.push(`${VECTOR_MANIFEST}: missing`);
  } else {
    let m;
    try {
      m = JSON.parse(raw);
    } catch (e) {
      errs.push(`${VECTOR_MANIFEST}: not JSON (${e.message})`);
    }
    if (m !== undefined && m?.v !== 1) errs.push(`${VECTOR_MANIFEST}: v must be 1`);
    else if (m !== undefined && !Array.isArray(m.vectors)) errs.push(`${VECTOR_MANIFEST}: vectors must be a list`);
    else if (m !== undefined) entries = m.vectors;
  }
  const byFile = new Map();
  entries.forEach((it, i) => {
    const name = it && typeof it === "object" && FILE.test(it.file ?? "") ? it.file : `vectors[${i}]`;
    const here = `${VECTOR_MANIFEST}: ${name}`;
    if (!it || typeof it !== "object" || Array.isArray(it)) return errs.push(`${here}: not an object`);
    for (const k of Object.keys(it)) if (!VECTOR_KEYS.includes(k)) errs.push(`${here}: unknown key ${k}`);
    if (!FILE.test(it.file ?? "")) errs.push(`${here}: file must be one plain file name`);
    else if (byFile.has(it.file)) errs.push(`${here}: listed twice`);
    else byFile.set(it.file, it);
    if (!httpsUrl(it.url)) errs.push(`${here}: url must be the https page the vector was downloaded from`);
    if (!VECTOR_LICENCES.includes(it.licence)) errs.push(`${here}: licence ${JSON.stringify(it.licence)} is not on the allow-list (${VECTOR_LICENCES.join(", ")})`);
    if (!str(it.licensor)) errs.push(`${here}: licensor is missing`);
    if (!HEX64.test(it.sha256 ?? "")) errs.push(`${here}: sha256 must be 64 lower-case hex`);
    if (!(Number.isSafeInteger(it.bytes) && it.bytes > 0)) errs.push(`${here}: bytes must be a positive integer`);
  });
  for (const file of byFile.keys()) {
    if (!MEDIA.test(file)) errs.push(`${VECTOR_MANIFEST}: ${file} is not a media file`);
    else if (!names.includes(file)) errs.push(`${VECTOR_MANIFEST}: ${file} is listed but ${at(file)} does not exist`);
  }
  let total = 0;
  for (const name of names) {
    if (!lstatOf(join(root, at(name)))?.isFile()) {
      errs.push(`${at(name)}: conformance vector is not a regular file`);
      continue;
    }
    const buf = readFileSync(join(root, at(name)));
    total += buf.length;
    const it = byFile.get(name);
    if (!it) errs.push(`${at(name)}: conformance vector has no entry in ${VECTOR_MANIFEST}`);
    else {
      if (HEX64.test(it.sha256 ?? "") && createHash("sha256").update(buf).digest("hex") !== it.sha256) errs.push(`${at(name)}: sha256 does not match its entry in ${VECTOR_MANIFEST}`);
      if (Number.isSafeInteger(it.bytes) && it.bytes !== buf.length) errs.push(`${at(name)}: bytes ${buf.length} does not match its entry (${it.bytes})`);
    }
    if (buf.length > VECTOR_MAX_FILE) errs.push(`${at(name)}: ${buf.length} bytes is over the 256 KiB cap for a conformance vector`);
  }
  if (total > VECTOR_MAX_TOTAL) errs.push(`${VECTOR_DIR}: ${names.length} conformance vectors total ${total} bytes, over the 2 MiB cap`);
  return errs;
}

function lstatOf(path) {
  try {
    return lstatSync(path);
  } catch {
    return undefined;
  }
}

/** The files git tracks under archive/ in the checkout at `root` (none outside a checkout):
 * archive/ is git-ignored scratch, exempt only while it stays untracked. */
function trackedArchive(root) {
  const git = spawnSync("git", ["ls-files", "-z", "--cached", "--", "archive/"], { cwd: root, encoding: "utf8" });
  return new Set(git.status === 0 ? git.stdout.split("\0").filter(Boolean) : []);
}

/** The manifest, the tasks' fixture refs and the tree, under `root`. */
export function checkEvalFixtures(root, opts = {}) {
  const errs = [];
  const path = join(root, MANIFEST);
  if (!existsSync(path)) return [`${MANIFEST}: missing`];
  let m;
  try {
    m = JSON.parse(readFileSync(path, "utf8"));
  } catch (e) {
    return [`${MANIFEST}: not JSON (${e.message})`];
  }
  errs.push(...checkManifest(m, opts));
  const ids = new Set((Array.isArray(m?.items) ? m.items : []).map((it) => it?.id));
  const tasks = join(root, "evals", "tasks");
  for (const d of existsSync(tasks) ? readdirSync(tasks, { withFileTypes: true }) : []) {
    const rel = `evals/tasks/${d.name}/task.json`;
    if (!d.isDirectory() || !existsSync(join(root, rel))) continue;
    let t;
    try {
      t = JSON.parse(readFileSync(join(root, rel), "utf8"));
    } catch (e) {
      errs.push(`${rel}: not JSON (${e.message})`);
      continue;
    }
    for (const f of Array.isArray(t?.fixtures) ? t.fixtures : []) {
      if (!ids.has(f?.ref)) errs.push(`${rel}: fixture ${f?.ref} is not in ${MANIFEST}`);
    }
    if (t?.words?.source === "fixture" && !ids.has(t.words.fixture)) errs.push(`${rel}: word table ${t.words.fixture} is not in ${MANIFEST}`);
  }
  const vectors = [];
  const archived = trackedArchive(root);
  for (const f of walk(root)) {
    if (f.startsWith("archive/") && !archived.has(f)) continue;
    if (MEDIA.test(f) && posix.dirname(f) === VECTOR_DIR) vectors.push(posix.basename(f));
    else if (MEDIA.test(f)) errs.push(`${f}: media or corpus file in a tracked path (fixtures live in the cache, FIN_MEDIA_FIXTURES)`);
    let size = 0;
    try {
      size = statSync(join(root, f)).size;
    } catch {} // listed but gone, or not a file
    if (size > MAX_TRACKED_BYTES) errs.push(`${f}: ${size} bytes is over 5 MB; large files live in the cache, not in a tracked path`);
  }
  errs.push(...checkVectors(root, vectors));
  return errs;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(checkEvalFixtures(rootArg()));
