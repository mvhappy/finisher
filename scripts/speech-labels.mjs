// The permissive reference set of sub-project 8C (Task 23, Decision 24): its rules, as
// `testdata/speech-gate/PROTOCOL.md` pre-registers them.
//
//   node scripts/speech-labels.mjs draw --lang <lang> [--cache <dir>]   (23a; refused once labels exist)
//   node scripts/speech-labels.mjs status --lang <lang>                  (what is labelled, what is next)
//   node scripts/speech-labels.mjs check [--record]                      (23b: every rule over every label)
//   node scripts/speech-labels.mjs music                                  (Task 24: §9's music copies)
//
// The label schema (`validateLabel`), the seeded draw with its speaker-disjoint `select`/`gate`
// split (`drawLanguage`), the skip rule's replacements and the minimum retained counts
// (`outcome`), the music copies of §9 (`musicCopies`), and the coverage report (`check`). Labels live in
// `testdata/speech-gate/labels/<lang>/<clip>.json`; audio is never committed (speech-fixtures.mjs
// fetches it by hash). Nothing here reads model output or alignments.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const SEED = "finisher-8c-speech-gate-1";
export const TARGET_WORDS = 300; // per half
export const MIN_RETAINED_WORDS = 270; // per half, after skips
export const MIN_HALF_SPEAKERS = 6;
export const MIN_SPEAKERS = 12; // per language
export const MAX_PER_SPEAKER = 3;
export const SKIP_LIMIT = 0.1; // a clip with more than this share skipped is excluded
export const REPLACE_SHARE = 0.2; // of a language's drawn clips, at most, may be replaced
export const MIN_LABELLED = 600; // words per language
export const CV_MIN_WORDS = 3;
/** Whole segments of 8–20 s (inclusive) from LibriSpeech and MLS; Common Voice clips are whole. */
export const LENGTHS = { librispeech: [8000, 20000], mls: [8000, 20000] };
export const SKIP_REASONS = ["overlap", "noise", "inaudible", "other"];
export const LABELLER = "owner";
export const TOOL = "scripts/speech-label";
export const HALVES = ["select", "gate"];

/** key(x) = SHA-256(seed ‖ 0x00 ‖ lang ‖ 0x00 ‖ x), lower-case hex. */
export const keyOf = (seed, lang, x) => createHash("sha256").update(`${seed}\0${lang}\0${x}`).digest("hex");

/** The reference words: whitespace tokens of the NFC text holding a letter or a digit. */
export const wordsOf = (text) =>
  String(text ?? "")
    .normalize("NFC")
    .split(/\s+/)
    .filter((t) => /[\p{L}\p{N}]/u.test(t));

const byKey = (k) => (a, b) => (k(a) < k(b) ? -1 : k(a) > k(b) ? 1 : 0);

function eligible(c, exclude) {
  if (exclude.has(c.file)) return false;
  const n = wordsOf(c.text).length;
  if (n === 0 || (c.corpus === "common-voice" && n < CV_MIN_WORDS)) return false;
  const len = LENGTHS[c.corpus];
  return !len || (c.durationMs >= len[0] && c.durationMs <= len[1]);
}

/** Interleaves lists a0, b0, a1, b1, …; a list that runs out leaves the others to go on. */
function interleave(lists) {
  const out = [];
  for (let i = 0; lists.some((l) => i < l.length); i++) for (const l of lists) if (i < l.length) out.push(l[i]);
  return out;
}

/**
 * The seeded draw of one language (Decision 24, review S5). Per stratum (en: LibriSpeech
 * test-clean then test-other; pt: MLS then Common Voice; else one), speakers are sorted by
 * key(`corpus:speaker`) and dealt alternately to `select` and `gate`, select first. Each half's
 * queue runs rounds 0–2 (≤ 3 clips a speaker) over its speakers, the strata's lists interleaved,
 * each speaker's clips in key(clip id) order. Clips are added to the half with fewer words (ties
 * to select) until each holds 300; then each half's next R queued clips are its reserves, R =
 * floor(0.2 × the drawn clips). A shortfall is recorded, never redrawn.
 */
export function drawLanguage({ candidates, seed = SEED, lang, exclude = new Set(), strata }) {
  const key = (x) => keyOf(seed, lang, x);
  const pool = candidates.filter((c) => eligible(c, exclude));
  const order = strata ?? [...new Set(pool.map((c) => c.stratum ?? ""))].sort();
  const speakersOf = new Map(); // `corpus:speaker` → clips in key order
  for (const c of pool) {
    const s = `${c.corpus}:${c.speaker}`;
    if (!speakersOf.has(s)) speakersOf.set(s, []);
    speakersOf.get(s).push(c);
  }
  for (const cs of speakersOf.values()) cs.sort(byKey((c) => key(c.id)));
  const dealt = { select: [], gate: [] };
  for (const stratum of order) {
    const sp = [...speakersOf.keys()].filter((s) => (speakersOf.get(s)[0].stratum ?? "") === stratum).sort(byKey(key));
    for (const h of HALVES) dealt[h].push(sp.filter((_, i) => HALVES[i % 2] === h));
  }
  const queue = {};
  for (const h of HALVES) {
    const speakers = interleave(dealt[h]);
    queue[h] = [];
    for (let r = 0; r < MAX_PER_SPEAKER; r++) for (const s of speakers) if (speakersOf.get(s)[r]) queue[h].push(speakersOf.get(s)[r]);
  }
  const words = { select: 0, gate: 0 };
  const at = { select: 0, gate: 0 };
  const clips = [];
  const shortfall = [];
  const entry = (c, half, role) => ({ ...c, words: wordsOf(c.text).length, half, role, order: clips.length });
  for (;;) {
    const open = HALVES.filter((h) => words[h] < TARGET_WORDS && at[h] < queue[h].length);
    if (!open.length) break;
    const h = open.length === 2 ? (words.gate < words.select ? "gate" : "select") : open[0];
    const c = entry(queue[h][at[h]++], h, "draw");
    clips.push(c);
    words[h] += c.words;
  }
  for (const h of HALVES) if (words[h] < TARGET_WORDS) shortfall.push(`the ${h} half ran out of clips at ${words[h]} words (target ${TARGET_WORDS})`);
  const r = Math.floor(REPLACE_SHARE * clips.length);
  for (const h of HALVES) for (const c of queue[h].slice(at[h], at[h] + r)) clips.push(entry(c, h, "reserve"));
  const drawn = clips.filter((c) => c.role === "draw");
  const n = new Set(drawn.map((c) => `${c.corpus}:${c.speaker}`)).size;
  if (n < MIN_SPEAKERS) shortfall.push(`only ${n} speakers drawn (at least ${MIN_SPEAKERS})`);
  for (const h of HALVES) {
    const k = new Set(drawn.filter((c) => c.half === h).map((c) => `${c.corpus}:${c.speaker}`)).size;
    if (k < MIN_HALF_SPEAKERS) shortfall.push(`the ${h} half has ${k} speakers (at least ${MIN_HALF_SPEAKERS})`);
  }
  for (const h of HALVES) if (clips.filter((c) => c.half === h && c.role === "reserve").length < r) shortfall.push(`the ${h} half has fewer than ${r} reserves`);
  return { clips, shortfall };
}

const LABEL_KEYS = new Set(["clip", "words", "labeller", "tool", "toolVersion", "date", "seed"]);
/** A label's `seed`: the source of the MFA seed it started from (PROTOCOL.md revision 2, §4). */
const SEED_SOURCE = /^mfa-\d+\.\d+\.\d+\/[a-z_]+-v[0-9a-z.]+$/;
const TIMED_KEYS = new Set(["text", "startMs", "endMs"]);
const SKIP_KEYS = new Set(["text", "skip", "reason"]);
const isMs = (v) => Number.isInteger(v) && v >= 0;

/** The label schema: `{clip, words: [{text, startMs, endMs} | {text, skip: true, reason}],
 * labeller: "owner", tool, toolVersion, date, seed?}`, one entry per reference word in order, the
 * timed ones in order without overlap and inside the clip; `seed` is the source of the MFA seed
 * the owner's marks started from, or null (absent in labels saved before seeds existed).
 * Returns the errors (none = valid). */
export function validateLabel(label, clip) {
  const errs = [];
  if (!label || typeof label !== "object" || Array.isArray(label)) return ["a label is a JSON object"];
  for (const k of Object.keys(label)) if (!LABEL_KEYS.has(k)) errs.push(`unknown field ${k}`);
  if (label.clip !== clip.id) errs.push(`the label is for clip ${JSON.stringify(label.clip)}, not ${clip.id}`);
  if (label.labeller !== LABELLER) errs.push(`labeller must be "${LABELLER}"`);
  if (typeof label.tool !== "string" || !label.tool) errs.push("tool is missing");
  if (typeof label.toolVersion !== "string" || !label.toolVersion) errs.push("toolVersion is missing");
  if (typeof label.date !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(label.date)) errs.push("date must be YYYY-MM-DD");
  if (label.seed !== undefined && label.seed !== null && !(typeof label.seed === "string" && SEED_SOURCE.test(label.seed))) errs.push(`seed must be null or an MFA source like "mfa-3.4.4/english_mfa-v3.1.0"`);
  const ref = wordsOf(clip.text);
  if (!Array.isArray(label.words)) return [...errs, "words must be a list"];
  if (label.words.length !== ref.length) errs.push(`the label has ${label.words.length} words; the clip has ${ref.length} reference words`);
  let prev; // [index, endMs] of the last timed word
  label.words.forEach((w, i) => {
    const n = i + 1;
    if (!w || typeof w !== "object") return errs.push(`word ${n} is not an object`);
    if (i < ref.length && w.text !== ref[i]) errs.push(`word ${n} is ${JSON.stringify(w.text)}; reference word ${n} is ${JSON.stringify(ref[i])}`);
    if (w.skip !== undefined) {
      for (const k of Object.keys(w)) if (!SKIP_KEYS.has(k) && k !== "startMs" && k !== "endMs") errs.push(`word ${n} has an unknown field ${k}`);
      if (w.skip !== true) errs.push(`word ${n}: skip must be true`);
      if ("startMs" in w || "endMs" in w) errs.push(`skipped word ${n} has times (a skipped word has none)`);
      if (!SKIP_REASONS.includes(w.reason)) errs.push(`skipped word ${n} needs a reason: one of ${SKIP_REASONS.join(", ")}`);
      return;
    }
    for (const k of Object.keys(w)) if (!TIMED_KEYS.has(k)) errs.push(`word ${n} has an unknown field ${k}`);
    if (!isMs(w.startMs) || !isMs(w.endMs)) return errs.push(`word ${n}: startMs and endMs must be whole milliseconds ≥ 0`);
    if (w.endMs <= w.startMs) errs.push(`word ${n} must end after its start`);
    if (Number.isInteger(clip.durationMs) && w.endMs > clip.durationMs) errs.push(`word ${n} ends past the clip (${clip.durationMs} ms)`);
    if (prev && w.startMs < prev[1]) errs.push(`word ${n} overlaps word ${prev[0]} (out of order or overlapping)`);
    prev = [n, w.endMs];
  });
  return errs;
}

const skippedOf = (label) => label.words.filter((w) => w.skip === true).length;

/**
 * What the labels make of one language's clips (the skip rule, Decision 24): a clip with more
 * than 10 % of its words skipped is excluded and replaced by the next reserve of its half in
 * draw order; a half that, once all its clips are labelled, keeps fewer than 270 words or 6
 * speakers takes its next reserve too; all of it within floor(0.2 × drawn clips), past which
 * the language is not measurable. `labels`: Map clip id → a valid label.
 */
export function outcome(entry, labels) {
  const clips = [...entry.clips].sort((a, b) => a.order - b.order);
  const limit = Math.floor(REPLACE_SHARE * clips.filter((c) => c.role === "draw").length);
  const active = { select: [], gate: [] };
  const reserves = { select: [], gate: [] };
  for (const c of clips) (c.role === "draw" ? active : reserves)[c.half].push(c);
  const excluded = [];
  const replacements = [];
  const judged = new Set();
  let measurable = true;
  let reason;
  const callUp = (h, forId, why) => {
    if (!measurable) return false; // past the limit: exclusions are still judged and recorded
    if (replacements.length >= limit || !reserves[h].length) {
      measurable = false;
      reason = replacements.length >= limit ? `more than 20 % of the clips (${limit}) would be replaced` : `the ${h} half has no reserve left`;
      return false;
    }
    const by = reserves[h].shift();
    active[h].push(by);
    replacements.push({ for: forId, by: by.id, why });
    return true;
  };
  const stats = (h) => {
    const kept = active[h].filter((c) => !excluded.some((x) => x.clip === c.id));
    const done = kept.filter((c) => labels.has(c.id));
    return {
      words: kept.reduce((a, c) => a + c.words, 0),
      retained: done.reduce((a, c) => a + c.words - skippedOf(labels.get(c.id)), 0),
      speakers: new Set(kept.map((c) => `${c.corpus}:${c.speaker}`)).size,
      complete: done.length === kept.length,
    };
  };
  // Exclusions first, in both halves, then the minimum rule, until nothing changes: so the
  // minimum rule of one half never spends the limit before the other half's exclusions.
  for (let changed = true; changed; ) {
    changed = false;
    for (const h of HALVES) {
      for (const c of [...active[h]]) {
        if (judged.has(c.id) || !labels.has(c.id)) continue;
        judged.add(c.id);
        const skipped = skippedOf(labels.get(c.id));
        if (skipped / c.words > SKIP_LIMIT) {
          excluded.push({ clip: c.id, reason: `skipped ${skipped} of ${c.words} words (> 10 %)`, skipped, words: c.words });
          changed = true;
          callUp(h, c.id, "skipped");
        }
      }
    }
    if (changed) continue;
    for (const h of HALVES) {
      const s = stats(h);
      if (measurable && s.complete && (s.retained < MIN_RETAINED_WORDS || s.speakers < MIN_HALF_SPEAKERS)) {
        changed = true;
        callUp(h, null, "minimum");
      }
    }
  }
  const out = excluded.map((x) => x.clip);
  const live = HALVES.flatMap((h) => active[h]).filter((c) => !out.includes(c.id));
  const unlabelled = live.filter((c) => !labels.has(c.id)).map((c) => c.id);
  return {
    limit,
    replaced: replacements.length,
    measurable,
    ...(reason ? { reason } : {}),
    excluded,
    replacements,
    active: live.map((c) => c.id),
    called: HALVES.flatMap((h) => active[h]).map((c) => c.id),
    unlabelled,
    next: unlabelled.filter((id) => clips.find((c) => c.id === id).role === "reserve"),
    halves: Object.fromEntries(HALVES.map((h) => [h, stats(h)])),
  };
}

/** `doc` with `o`'s exclusions and replacements added to `lang` (idempotent; no clip, no
 * earlier entry is ever removed). Returns a copy. */
export function recordOutcome(doc, lang, o) {
  const d = structuredClone(doc);
  const l = d.languages[lang];
  l.exclusions ??= [];
  l.replacements ??= [];
  for (const x of o.excluded) if (!l.exclusions.some((y) => y.clip === x.clip)) l.exclusions.push(x);
  for (const x of o.replacements) if (!l.replacements.some((y) => y.by === x.by)) l.replacements.push(x);
  if (!o.measurable) Object.assign(l, { notMeasurable: true, notMeasurableReason: o.reason });
  return d;
}

/** The draw's own invariants: `words` is the text's count, no speaker in both halves, at most
 * 3 clips a speaker, unique ids. */
export function drawErrors(lang, entry) {
  const errs = [];
  const half = new Map();
  const per = new Map();
  const ids = new Set();
  for (const c of entry.clips ?? []) {
    if (ids.has(c.id)) errs.push(`${lang}/${c.id}: listed twice`);
    ids.add(c.id);
    if (c.words !== wordsOf(c.text).length) errs.push(`${lang}/${c.id}: words is ${c.words}, the text has ${wordsOf(c.text).length}`);
    const s = `${c.corpus}:${c.speaker}`;
    if (half.has(s) && half.get(s) !== c.half) errs.push(`${lang}: speaker ${s} is in both halves`);
    half.set(s, c.half);
    per.set(s, (per.get(s) ?? 0) + 1);
  }
  for (const [s, n] of per) if (n > MAX_PER_SPEAKER) errs.push(`${lang}: speaker ${s} has ${n} clips (at most ${MAX_PER_SPEAKER})`);
  return errs;
}

/** Where the recorded copies first differ from the rule's, or null. */
function firstDifference(got, want) {
  for (let i = 0; i < Math.max(got.length, want.length); i++) {
    if (!got[i] || !want[i]) return `entry ${i}: ${got[i] ? "not in the rule's list" : "missing from the recorded list"}`;
    for (const f of new Set([...Object.keys(want[i]), ...Object.keys(got[i])]))
      if (JSON.stringify(got[i][f]) !== JSON.stringify(want[i][f])) return `entry ${i} (${want[i].clip}): ${f} is ${JSON.stringify(got[i][f])}, the rule gives ${JSON.stringify(want[i][f])}`;
  }
  return null;
}

/** Every rule over every label. `music` is §9's list (`musicList`): the recorded copies must be
 * the rule's; `null` means `corpora.json` is missing, an error, since §9 needs it; `undefined`
 * leaves the copies out (the rows that test the draw and the labels alone). */
export function check(doc, labels, music) {
  const errors = [];
  if (music === null) errors.push("musicCopies: no corpora.json, so §9's copies cannot be checked");
  else if (music !== undefined) {
    let want = null;
    try {
      want = musicCopies(doc, labels, music);
    } catch (e) {
      errors.push(`musicCopies: ${e.message}`);
    }
    const diff = want && firstDifference(doc.musicCopies ?? [], want);
    if (diff) errors.push(`musicCopies: ${diff} (run \`node scripts/speech-labels.mjs music\`)`);
  }
  const languages = {};
  for (const [lang, entry] of Object.entries(doc.languages ?? {})) {
    const mine = labels.get(lang) ?? new Map();
    const byId = new Map(entry.clips.map((c) => [c.id, c]));
    const valid = new Map();
    for (const [id, label] of mine) {
      const clip = byId.get(id);
      if (!clip) {
        errors.push(`${lang}/${id}: a label for a clip not in clips.json`);
        continue;
      }
      const errs = validateLabel(label, clip);
      for (const e of errs) errors.push(`${lang}/${id}: ${e}`);
      if (!errs.length) valid.set(id, label);
    }
    errors.push(...drawErrors(lang, entry));
    const o = outcome(entry, valid);
    for (const x of entry.exclusions ?? []) if (!o.excluded.some((y) => y.clip === x.clip)) errors.push(`${lang}/${x.clip}: recorded as excluded, but the labels do not exclude it`);
    for (const x of entry.replacements ?? []) if (!o.replacements.some((y) => y.by === x.by)) errors.push(`${lang}/${x.by}: recorded as a replacement, but the labels do not call it up`);
    for (const id of valid.keys()) if (!o.called.includes(id)) errors.push(`${lang}/${id}: a reserve clip no exclusion called up was labelled`);
    for (const id of o.unlabelled) errors.push(`${lang}/${id}: not labelled`);
    const done = o.active.filter((id) => valid.has(id));
    const skipped = done.reduce((a, id) => a + skippedOf(valid.get(id)), 0);
    const labelledWords = done.reduce((a, id) => a + byId.get(id).words, 0) - skipped;
    const shortfall = [...(entry.shortfall ?? [])];
    if (labelledWords < MIN_LABELLED) shortfall.push(`${labelledWords} labelled words, fewer than ${MIN_LABELLED}`);
    if (!o.measurable) shortfall.push(`not measurable: ${o.reason}`);
    languages[lang] = { status: entry.status ?? "drawn", labelledWords, skipped, unlabelled: o.unlabelled, shortfall, outcome: o };
  }
  return { errors, languages };
}

/** PROTOCOL.md §9's SNR of every music copy, dB. */
export const MUSIC_SNR_DB = 10;

/** The music list of §9: every MUSAN file of `corpora.json` (each one passes §1's licence filter;
 * `scripts/check-model-pins.mjs` refuses any other), sorted by path, with its length in samples. */
export function musicList(corpora) {
  const musan = (corpora?.corpora ?? []).find((c) => c.id === "musan");
  const files = (musan?.files ?? []).map((f) => ({ path: f.path, samples: f.samples }));
  for (const f of files) if (!Number.isInteger(f.samples) || f.samples <= 0) throw new Error(`${f.path}: no length in samples`);
  return files.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

/** §9's copies: one per clip of each language's final set (`outcome(…).active`: the drawn clips
 * and the replacements called up, minus the excluded), in clips.json's language and draw order.
 * The file is list[key(`music:` ‖ id) mod N], the key read as a big-endian integer; a file
 * shorter than the clip (M < C, C = durationMs × 16 samples) gives way to the next, cyclically. */
export function musicCopies(doc, labels, music, seed = SEED) {
  if (!music.length) throw new Error("corpora.json lists no MUSAN music file");
  const out = [];
  for (const [lang, entry] of Object.entries(doc.languages ?? {})) {
    const o = outcome(entry, labels.get(lang) ?? new Map());
    const byId = new Map(entry.clips.map((c) => [c.id, c]));
    for (const id of o.active) {
      const c = Math.ceil(byId.get(id).durationMs * 16);
      const first = Number(BigInt(`0x${keyOf(seed, lang, `music:${id}`)}`) % BigInt(music.length));
      let k = 0;
      while (k < music.length && music[(first + k) % music.length].samples < c) k++;
      if (k === music.length) throw new Error(`${lang}/${id}: no music file is as long as the clip`);
      out.push({ clip: id, musanFile: music[(first + k) % music.length].path, snrDb: MUSIC_SNR_DB, seed });
    }
  }
  return out;
}

/** The labels on disk: Map lang/** The labels on disk: Map lang → Map clip id → parsed label (a file that does not parse is
 * kept as `null`, which `check` reports). */
export function readLabels(root) {
  const dir = join(root, "testdata/speech-gate/labels");
  const out = new Map();
  if (!existsSync(dir)) return out;
  for (const lang of readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name)) {
    const m = new Map();
    for (const f of readdirSync(join(dir, lang), { withFileTypes: true }).filter((x) => x.isFile() && x.name.endsWith(".json")).map((x) => x.name)) {
      let v = null;
      try {
        v = JSON.parse(readFileSync(join(dir, lang, f), "utf8"));
      } catch {}
      m.set(f.slice(0, -5), v);
    }
    out.set(lang, m);
  }
  return out;
}

export const clipsPath = (root) => join(root, "testdata/speech-gate/clips.json");
export const readClips = (root) => JSON.parse(readFileSync(clipsPath(root), "utf8"));
export const writeClips = (root, doc) => writeFileSync(clipsPath(root), `${JSON.stringify(doc, null, 2)}\n`);

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const root = arg(argv, "--root") ?? process.cwd();
  const cmd = argv[0];
  if (cmd === "draw") {
    const { drawFromCorpora } = await import("./speech-label/corpora.mjs");
    const cacheDir = arg(argv, "--cache") ?? env.FIN_SPEECH_FIXTURES ?? join(root, ".cache/speech-fixtures");
    await drawFromCorpora({ root, lang: arg(argv, "--lang"), cacheDir, log: console.log });
    return;
  }
  const doc = readClips(root);
  const corporaPath = join(root, "testdata/speech-gate/corpora.json");
  let music = null;
  if (existsSync(corporaPath)) {
    try {
      music = musicList(JSON.parse(readFileSync(corporaPath, "utf8")));
    } catch (e) {
      if (cmd === "music") throw e;
      music = [];
      console.error(`  corpora.json: ${e.message}`);
      process.exitCode = 1;
    }
  }
  if (cmd === "music") {
    // §9's copies, mechanically: written whole, from clips.json, the labels and the music list.
    if (!music) throw new Error("no corpora.json: §9's music list is its MUSAN files");
    const copies = musicCopies(doc, readLabels(root), music);
    const { musicCopiesOwed: _, ...rest } = doc;
    writeClips(root, { ...rest, musicCopies: copies });
    console.log(`musicCopies: ${copies.length} copies over ${music.length} music files`);
    return;
  }
  const r = check(doc, readLabels(root), music);
  if (cmd === "status") {
    const lang = arg(argv, "--lang");
    const l = r.languages[lang];
    if (!l) throw new Error(`no language ${lang} in clips.json`);
    console.log(`${lang}: ${l.labelledWords} words labelled, ${l.unlabelled.length} clips to go, ${l.skipped} skipped`);
    if (l.outcome.next.length) console.log(`label next: ${l.outcome.next.join(", ")}`);
    return;
  }
  if (cmd !== "check") throw new Error("usage: speech-labels.mjs draw --lang <lang> | status --lang <lang> | check [--record] | music");
  for (const [lang, l] of Object.entries(r.languages)) {
    console.log(`${lang}: ${l.status}, ${l.labelledWords} labelled words, ${l.skipped} skipped, ${l.outcome.excluded.length} excluded, ${l.outcome.replaced} replaced`);
    for (const s of l.shortfall) console.log(`  shortfall: ${s}`);
  }
  if (argv.includes("--record")) {
    // The record is append-only: it is written only from a complete, valid set of labels.
    if (r.errors.length) {
      for (const e of r.errors) console.error(`  ${e}`);
      throw new Error("not recorded: fix the errors above first");
    }
    let d = doc;
    for (const [lang, l] of Object.entries(r.languages)) d = recordOutcome(d, lang, l.outcome);
    writeClips(root, d);
  }
  for (const e of r.errors) console.error(`  ${e}`);
  if (r.errors.length) process.exitCode = 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`speech-labels: ${err.message}`);
    process.exitCode = 1;
  });
}
