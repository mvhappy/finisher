#!/usr/bin/env node
// MFA seeds for the labelling page (8C Task 23; owner decision 2026-11-28, PROTOCOL.md
// revision 2): the word times of a Montreal Forced Aligner run, mapped onto each clip's
// reference words, as the starting marks the owner corrects. A seed is never a label: it lives
// in `seeds/<lang>/<clip>.json`, names its `source`, and has no labeller, skip or reason.
//
//   node scripts/speech-seeds.mjs build --aligned <dir>   one seed per clip from MFA's TextGrids
//   node scripts/speech-seeds.mjs check                    validate every seed against clips.json
//
// `<dir>/<lang>/**/<clip>.TextGrid` is MFA's output (`mfa align`, one corpus per language; the
// models and the command are in `seeds/MODELS.json`). The mapping is by letters and digits
// only: a reference word gets times when every one of its letters is matched to MFA tokens
// lying wholly inside it, and stays unmarked otherwise (MFA's `<unk>`, a word MFA dropped or
// merged with its neighbour, a clip MFA could not align at all).
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { readClips, wordsOf } from "./speech-labels.mjs";

const SEED_KEYS = new Set(["clip", "source", "words"]);
const TIMED_KEYS = new Set(["text", "startMs", "endMs"]);
const SOURCE_RE = /^mfa-\d+\.\d+\.\d+\/[a-z_]+-v[0-9a-z.]+$/;
const isMs = (v) => Number.isInteger(v) && v >= 0;

export const seedsDir = (root) => join(root, "testdata/speech-gate/seeds");

/** The `words` tier of a long-format TextGrid: [{startMs, endMs, text}] in order. */
export function parseTextGrid(src) {
  const tiers = new Map();
  let cur = null;
  let item = null;
  for (const line of src.split(/\r?\n/)) {
    const s = line.trim();
    let m = s.match(/^name = "(.*)"$/);
    if (m) {
      cur = [];
      tiers.set(m[1], cur);
      continue;
    }
    if (s.startsWith("intervals [")) item = {};
    m = s.match(/^(xmin|xmax) = ([0-9.eE+-]+)$/);
    if (m && cur && item) item[m[1]] = Number(m[2]);
    m = s.match(/^text = "(.*)"$/);
    if (m && cur && item && "xmin" in item) {
      cur.push({ startMs: Math.round(item.xmin * 1000), endMs: Math.round(item.xmax * 1000), text: m[1].replaceAll('""', '"') });
      item = null;
    }
  }
  return tiers.get("words") ?? [];
}

/** A token's comparable letters: NFC, lower-case, letters and digits only. */
const keyOf = (s) => Array.from(String(s).normalize("NFC").toLowerCase()).filter((c) => /[\p{L}\p{N}]/u.test(c));
/** MFA's markers: silence, an out-of-vocabulary token, spoken noise. They match nothing. */
const isMarker = (t) => /^<.*>$/.test(t) || ["sil", "sp", "spn"].includes(t);

/** The most tokens one reference word may span (MFA splits clitics and compounds). */
const MAX_PIECES = 4;

/**
 * The reference words with MFA's times where they map cleanly: `{text, startMs, endMs}`, or
 * `{text}` (unmarked). The match is word by word, most words matched first: a reference word
 * takes 1 to 4 consecutive tokens whose letters and digits are exactly its own, so a marker, a
 * dropped word, a token spread over two words or a word MFA spelt otherwise is left unmarked.
 * Times stay inside [0, durationMs]: an end past the clip is cut to it, and a word starting at
 * or past it, or whose rounded span is empty, is unmarked.
 */
export function seedWords(refWords, intervals, durationMs) {
  const keys = refWords.map((w) => keyOf(w).join(""));
  const toks = intervals.filter((t) => t.text.trim() !== "");
  // A marker, or a token with no letter or digit, matches nothing and is never a word's piece.
  const tkeys = toks.map((t) => (isMarker(t.text) || keyOf(t.text).length === 0 ? null : keyOf(t.text).join("")));
  const n = keys.length;
  const m = toks.length;
  const span = (i, j) => {
    // The token count L with tokens j..j+L-1 spelling word i exactly, or 0.
    let acc = "";
    for (let L = 1; L <= MAX_PIECES && j + L <= m; L++) {
      const k = tkeys[j + L - 1];
      if (k === null) return 0;
      acc += k;
      if (acc === keys[i] && acc !== "") return L;
      if (!keys[i].startsWith(acc)) return 0;
    }
    return 0;
  };
  const f = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m; j >= 0; j--) {
      const L = j < m ? span(i, j) : 0;
      f[i][j] = Math.max(f[i + 1][j], j < m ? f[i][j + 1] : 0, L ? 1 + f[i + 1][j + L] : 0);
    }
  const out = refWords.map((text) => ({ text }));
  let i = 0;
  let j = 0;
  while (i < n && j <= m) {
    const L = j < m ? span(i, j) : 0;
    if (L && f[i][j] === 1 + f[i + 1][j + L]) {
      const startMs = toks[j].startMs;
      const endMs = Math.min(durationMs, toks[j + L - 1].endMs);
      if (startMs < endMs) out[i] = { text: refWords[i], startMs, endMs };
      i++;
      j += L;
    } else if (f[i][j] === f[i + 1][j]) i++;
    else j++;
  }
  return out;
}

/** Errors of one seed against its clip (empty when valid). */
export function validateSeed(seed, clip) {
  const errs = [];
  if (!seed || typeof seed !== "object" || Array.isArray(seed)) return ["a seed is a JSON object"];
  for (const k of Object.keys(seed)) if (!SEED_KEYS.has(k)) errs.push(`unknown field ${k}`);
  if (seed.clip !== clip.id) errs.push(`the seed is for clip ${JSON.stringify(seed.clip)}, not ${clip.id}`);
  if (typeof seed.source !== "string" || !SOURCE_RE.test(seed.source)) errs.push(`source must be mfa-<version>/<model>-v<version>, not ${JSON.stringify(seed.source)}`);
  const ref = wordsOf(clip.text);
  if (!Array.isArray(seed.words)) return [...errs, "words must be a list"];
  if (seed.words.length !== ref.length) errs.push(`the seed has ${seed.words.length} words; the clip has ${ref.length} reference words`);
  let prev;
  seed.words.forEach((w, i) => {
    const n = i + 1;
    if (!w || typeof w !== "object") return errs.push(`word ${n} is not an object`);
    for (const k of Object.keys(w)) if (!TIMED_KEYS.has(k)) errs.push(`word ${n} has an unknown field ${k}`);
    if (i < ref.length && w.text !== ref[i]) errs.push(`word ${n} is ${JSON.stringify(w.text)}; reference word ${n} is ${JSON.stringify(ref[i])}`);
    if (!("startMs" in w) && !("endMs" in w)) return;
    if (!isMs(w.startMs) || !isMs(w.endMs)) return errs.push(`word ${n}: startMs and endMs must be whole milliseconds ≥ 0`);
    if (w.endMs <= w.startMs) errs.push(`word ${n} must end after its start`);
    if (Number.isInteger(clip.durationMs) && w.endMs > clip.durationMs) errs.push(`word ${n} ends past the clip (${clip.durationMs} ms)`);
    if (prev && w.startMs < prev[1]) errs.push(`word ${n} overlaps word ${prev[0]}`);
    prev = [n, w.endMs];
  });
  return errs;
}

/** A seed as JSON, one word per line. */
export const formatSeed = (seed) =>
  `{\n  "clip": ${JSON.stringify(seed.clip)},\n  "source": ${JSON.stringify(seed.source)},\n  "words": [\n${seed.words.map((w) => `    ${JSON.stringify(w)}`).join(",\n")}\n  ]\n}\n`;

/** Every `<clip>.TextGrid` under `dir`, by clip id. */
function textGrids(dir) {
  const out = new Map();
  if (!existsSync(dir)) return out;
  for (const e of readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (e.isFile() && e.name.endsWith(".TextGrid")) out.set(e.name.slice(0, -".TextGrid".length), join(e.parentPath ?? e.path, e.name));
  }
  return out;
}

const readModels = (root) => JSON.parse(readFileSync(join(seedsDir(root), "MODELS.json"), "utf8"));

/** Writes one seed per clip of every language; returns per-language counts. */
export function build({ root, aligned }) {
  const doc = readClips(root);
  const models = readModels(root);
  for (const lang of Object.keys(doc.languages)) if (!models.languages?.[lang]?.source) throw new Error(`${lang}: no model row in seeds/MODELS.json`);
  const stats = {};
  for (const [lang, entry] of Object.entries(doc.languages)) {
    const grids = textGrids(join(aligned, lang));
    const source = models.languages[lang].source;
    const out = join(seedsDir(root), lang);
    mkdirSync(out, { recursive: true });
    const s = { clips: 0, unaligned: 0, words: 0, timed: 0 };
    for (const clip of entry.clips) {
      const path = grids.get(clip.id);
      const ref = wordsOf(clip.text);
      const words = path ? seedWords(ref, parseTextGrid(readFileSync(path, "utf8")), clip.durationMs) : ref.map((text) => ({ text }));
      const seed = { clip: clip.id, source, words };
      const errs = validateSeed(seed, clip);
      if (errs.length) throw new Error(`${lang}/${clip.id}: ${errs.join("; ")}`);
      writeFileSync(join(out, `${clip.id}.json`), formatSeed(seed));
      s.clips++;
      if (!path) s.unaligned++;
      s.words += words.length;
      s.timed += words.filter((w) => "startMs" in w).length;
    }
    stats[lang] = s;
  }
  return stats;
}

/** Errors of every seed on disk: each clip has one, each one valid, no stray file. */
export function check(root) {
  const doc = readClips(root);
  const models = readModels(root);
  const errs = [];
  for (const [lang, entry] of Object.entries(doc.languages)) {
    const dir = join(seedsDir(root), lang);
    const ids = new Set(entry.clips.map((c) => c.id));
    for (const clip of entry.clips) {
      const p = join(dir, `${clip.id}.json`);
      if (!existsSync(p)) {
        errs.push(`${lang}/${clip.id}: no seed`);
        continue;
      }
      const seed = JSON.parse(readFileSync(p, "utf8"));
      for (const e of validateSeed(seed, clip)) errs.push(`${lang}/${clip.id}: ${e}`);
      if (seed.source !== models.languages?.[lang]?.source) errs.push(`${lang}/${clip.id}: source is not seeds/MODELS.json's ${lang} row`);
    }
    if (existsSync(dir)) for (const f of readdirSync(dir)) if (!ids.has(f.replace(/\.json$/, ""))) errs.push(`${lang}/${f}: no such clip`);
  }
  return errs;
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

export function main(argv = process.argv.slice(2)) {
  const root = arg(argv, "--root") ?? process.cwd();
  if (argv[0] === "build" && arg(argv, "--aligned")) {
    for (const [lang, s] of Object.entries(build({ root, aligned: arg(argv, "--aligned") })))
      console.log(`${lang}: ${s.clips} clips (${s.unaligned} not aligned), ${s.timed} of ${s.words} words timed`);
    return;
  }
  if (argv[0] !== "check") throw new Error("usage: speech-seeds.mjs build --aligned <dir> | check");
  const errs = check(root);
  for (const e of errs) console.error(`  ${e}`);
  if (errs.length) process.exitCode = 1;
  else console.log("seeds: ok");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (err) {
    console.error(`speech-seeds: ${err.message}`);
    process.exitCode = 1;
  }
}
