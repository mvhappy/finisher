// Helpers of the "speech" e2e scenario (8C Task 22): when it can run, the model store seeded
// into the server's, the A1 comparison of two transcripts, the fork of the bundled package under
// another id (fc §2.4 gate 1) and the journal grep's needles.
import { chmodSync, copyFileSync, existsSync, linkSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

/** The plan's A1 tolerance for word times across runs and machines (identical text). */
export const A1_MS = 10;

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const show = (v) => JSON.stringify(v);

/**
 * Where `b` differs from `a` beyond A1 (plan 8C §A1): the language, the models, every word's
 * `text`, `spoken`, `filler` and `timing` exactly, its `startMs`/`endMs` within ±{@link A1_MS};
 * each segment's word range exactly and its times within A1; each silence's times within A1.
 * `conf` is not compared (four intra-op threads may move floats). Empty when they agree.
 */
export function compareTranscripts(a, b) {
  const out = [];
  const exact = (at, x, y) => {
    if (!same(x, y)) out.push(`${at}: ${show(x)} vs ${show(y)}`);
  };
  const near = (at, x, y) => {
    if (!(Number.isInteger(x) && Number.isInteger(y) && Math.abs(x - y) <= A1_MS)) out.push(`${at}: ${x} vs ${y} (A1 is ±${A1_MS} ms)`);
  };
  exact("language", a.language, b.language);
  exact("models", a.models, b.models);
  const lists = [
    ["words", ["text", "spoken", "filler", "timing", "speaker"]],
    ["segments", ["words"]],
    ["silences", []],
  ];
  for (const [list, fields] of lists) {
    const xs = a[list] ?? [];
    const ys = b[list] ?? [];
    if (xs.length !== ys.length) {
      out.push(`${list}: ${xs.length} vs ${ys.length}`);
      continue;
    }
    xs.forEach((x, i) => {
      for (const f of fields) exact(`${list}/${i}/${f}`, x[f], ys[i][f]);
      near(`${list}/${i}/startMs`, x.startMs, ys[i].startMs);
      near(`${list}/${i}/endMs`, x.endMs, ys[i].endMs);
    });
  }
  return out;
}

const PLUGIN_ID = /^@[a-z0-9][a-z0-9-]*\/[a-z0-9][a-z0-9-]*$/;
const MANIFEST = "finisher-plugin.json";

function filesOf(dir, at = "") {
  return readdirSync(join(dir, at), { withFileTypes: true })
    .flatMap((e) => (e.isDirectory() ? filesOf(dir, at === "" ? e.name : `${at}/${e.name}`) : [at === "" ? e.name : `${at}/${e.name}`]))
    .sort();
}

/**
 * Copies the package tree `src` to `dest` (new or empty) as plugin `to`: every text file has
 * `from` (and its unscoped spelling, `finisher/speech` for `@finisher/speech`) replaced by `to`'s,
 * the manifest's `id` included; any other file is copied byte for byte and must not name `from`.
 * With `languages`, every analyzer's `appliesTo.languages` becomes that list: the test hook
 * (`FIN_TEST_SPEECH_LANGUAGES`) widens only the bundled analyzer, so a fork states the same
 * languages itself (the one change besides the id). Returns `{changed}`: the files rewritten.
 */
export function forkTree(src, dest, { from, to, languages }) {
  for (const id of [from, to]) if (!PLUGIN_ID.test(id ?? "")) throw new Error(`${JSON.stringify(id)} is not a plugin id (@scope/name)`);
  if (existsSync(dest) && readdirSync(dest).length > 0) throw new Error(`${dest} is not empty: fork into a new folder`);
  const spellings = [
    [from, to],
    [from.slice(1), to.slice(1)],
  ];
  const changed = [];
  for (const rel of filesOf(src)) {
    const bytes = readFileSync(join(src, rel));
    const at = join(dest, ...rel.split("/"));
    mkdirSync(join(at, ".."), { recursive: true });
    const text = bytes.includes(0) ? undefined : bytes.toString("utf8");
    const isText = text !== undefined && Buffer.from(text, "utf8").equals(bytes) && !rel.startsWith("bin/");
    let out = bytes;
    if (isText) {
      let t = text;
      for (const [x, y] of spellings) t = t.split(x).join(y);
      if (rel === MANIFEST) {
        const m = JSON.parse(t);
        if (m.id !== to) throw new Error(`${MANIFEST}: the id is not ${from}`);
        if (languages !== undefined) {
          for (const a of m.contributes?.analyzers ?? []) a.appliesTo = { ...a.appliesTo, languages: [...languages] };
          // A model serving none of them goes (8C Task 29: a model's languages lie within its
          // analyzer's); one serving some keeps those (RFC 4647 ranges, either way round).
          const range = (r, t) => t.toLowerCase() === r.toLowerCase() || t.toLowerCase().startsWith(`${r.toLowerCase()}-`);
          const within = (l) => languages.some((x) => range(x, l) || range(l, x));
          const gone = new Set();
          for (const x of m.models ?? []) {
            if (!Array.isArray(x.languages)) continue;
            x.languages = x.languages.filter(within);
            if (x.languages.length === 0) gone.add(x.id);
          }
          m.models = (m.models ?? []).filter((x) => !gone.has(x.id));
          for (const a of m.contributes?.analyzers ?? []) a.models = (a.models ?? []).filter((id) => !gone.has(id));
          t = `${JSON.stringify(m, null, 2)}\n`;
        }
      }
      out = Buffer.from(t, "utf8");
    } else if (spellings.some(([x]) => bytes.includes(Buffer.from(x, "utf8")))) {
      throw new Error(`${rel} names ${from} and is not text: a fork cannot rewrite it`);
    }
    writeFileSync(at, out);
    chmodSync(at, statSync(join(src, rel)).mode & 0o777);
    if (!out.equals(bytes)) changed.push(rel);
  }
  return { changed };
}

/**
 * Seeds the server's model store `to` (`<server-data>/plugins/models`) with every model of `lock`
 * from the verified store `store` (`<store>/<sha256>/<file>`): hard links (the server's first
 * fetch of each model then only verifies it, outcome `cached`), copies where `store` is on
 * another filesystem unless `allowCopy` is false. A link keeps the store's own inode as it is
 * (its mode is the store's 0444; any chmod would move the ctime fin-node's file identity holds);
 * a copy is made 0444. The folders stay writable, so an interrupted run's temp dir can still be
 * removed (fin-node reads only the files). Returns `"linked"` or `"copied"` (any copy).
 */
export function seedModels(store, to, lock, { allowCopy = true, link = linkSync } = {}) {
  let how = "linked";
  for (const m of lock.models ?? []) {
    const dir = join(to, m.sha256);
    mkdirSync(dir, { recursive: true });
    for (const f of m.files ?? []) {
      const from = join(store, m.sha256, f.name);
      if (!existsSync(from)) throw new Error(`model ${m.id} lacks ${f.name} in ${store}`);
      const at = join(dir, f.name);
      try {
        link(from, at);
      } catch (e) {
        if (e.code !== "EXDEV" || !allowCopy) throw new Error(`cannot link ${m.id}/${f.name} into the server's store (put TMPDIR on the filesystem of ${store}): ${e.message}`);
        copyFileSync(from, at);
        chmodSync(at, 0o444);
        how = "copied";
      }
    }
  }
  return how;
}

/** The store's lock: one speech run at a time links into, verifies and unlinks a store's inodes
 * (each link, unlink or chmod moves their ctime, which fin-node's file identity holds, so a second
 * run would fail the first's checks). */
export const STORE_LOCK = ".speech-e2e.lock";

/**
 * Takes `store`'s lock (a folder holding the owner's pid); a lock whose pid no longer runs is
 * taken over. Throws while another live run holds it. Returns the release function.
 */
export function lockStore(store, { pid = process.pid, alive = pidAlive } = {}) {
  const dir = join(store, STORE_LOCK);
  for (let i = 0; i < 2; i++) {
    try {
      mkdirSync(dir);
      writeFileSync(join(dir, "pid"), String(pid));
      return () => rmSync(dir, { recursive: true, force: true });
    } catch (e) {
      if (e.code !== "EEXIST") throw e;
      let owner;
      try {
        owner = Number(readFileSync(join(dir, "pid"), "utf8"));
      } catch {}
      if (Number.isInteger(owner) && alive(owner)) throw new Error(`another speech run (pid ${owner}) is using ${store}: wait for it, or give this run its own FIN_MODELS_DIR`);
      rmSync(dir, { recursive: true, force: true });
    }
  }
  throw new Error(`cannot take ${dir}`);
}

/** Whether `pid` runs (signal 0: a check, nothing is sent). */
function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === "EPERM";
  }
}

/** Whether the scenario can run here: `{ready}` or `{ready: false, missing}` naming the piece. */
export function speechReadiness({ env, ortLib }) {
  const store = env.FIN_MODELS_DIR;
  if (store === undefined || store === "") return { ready: false, missing: "FIN_MODELS_DIR is not set" };
  if (!isAbsolute(store)) return { ready: false, missing: "FIN_MODELS_DIR is not an absolute path" };
  if (ortLib === undefined) return { ready: false, missing: "no ONNX Runtime library (node scripts/fetch-onnxruntime.mjs)" };
  return { ready: true };
}

/** The transcripts' distinctive words (five letters or more, letters only, lower-cased, sorted). */
export function needlesOf(transcripts) {
  const out = new Set();
  for (const t of transcripts)
    for (const w of t.words ?? []) {
      const s = w.text.toLowerCase().replace(/[^\p{L}]/gu, "");
      if (s.length >= 5) out.add(s);
    }
  return [...out].sort();
}

// A hyphenated compound is its words, as LibriSpeech writes them ("love-making": LOVE MAKING).
const wordsOf = (text) => text.toLowerCase().replace(/[-‐‑]/g, " ").split(/\s+/).map((w) => w.replace(/[^\p{L}\p{N}']/gu, "")).filter((w) => w !== "");

/** The share of `reference`'s words (a LibriSpeech line) found in `transcript`'s, in order
 * (the longest common subsequence over the reference's length). */
export function wordRecall(reference, transcript) {
  const ref = wordsOf(reference);
  const got = wordsOf(transcript.words.map((w) => w.text).join(" "));
  let prev = new Array(got.length + 1).fill(0);
  for (const r of ref) {
    const cur = [0];
    for (let j = 1; j <= got.length; j++) cur[j] = r === got[j - 1] ? prev[j - 1] + 1 : Math.max(prev[j], cur[j - 1]);
    prev = cur;
  }
  return ref.length === 0 ? 1 : prev[got.length] / ref.length;
}

/** The test hook's languages from `FIN_TEST_SPEECH_LANGUAGES`: `["en"]` when unset (until Task 25
 * records a language's pass, the bundled analyzer offers none), `undefined` (no hook) when set
 * empty, else its comma-separated tags. */
export function testLanguages(value) {
  if (value === undefined) return ["en"];
  const tags = value.split(",").map((t) => t.trim()).filter((t) => t !== "");
  return tags.length === 0 ? undefined : tags;
}
