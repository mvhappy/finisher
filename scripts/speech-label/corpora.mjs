// The test splits the reference set is drawn from (8C Task 23a), read from the pinned corpus
// archives in the speech-fixtures cache: LibriSpeech test-clean and test-other (en), MLS test
// (de, es, fr, pt; the opus archives, the only ones with a pinned size), Common Voice 27.0 test
// (uk, pt; imported by the owner, who holds the account and accepted the terms). Only the lists
// and the audio headers are read to list the candidates; then the drawn and reserve clips are
// extracted into `<cache>/files/<corpus>/<member>` and their SHA-256 recorded in clips.json.
import { createHash } from "node:crypto";
import { createReadStream, existsSync, readFileSync } from "node:fs";
import { extractTarGz, fetchPinned, scanTarGz } from "../archive.mjs";
import { archivePath, fileFor } from "../speech-fixtures.mjs";
import { SEED, drawLanguage, readClips, readLabels, writeClips } from "../speech-labels.mjs";

export const MLS_NAMES = { de: "german", es: "spanish", fr: "french", pt: "portuguese" };
export const CV_ARCHIVE = (loc) => `cv-corpus-27.0-2026-09-11-${loc}.tar.gz`;

/** Per language: the sources, in stratum order (Decision 24 as the judge ruled: en test-clean
 * then test-other; pt MLS then Common Voice). */
export function sourcesOf(lang) {
  if (lang === "en")
    return [
      { corpus: "librispeech", archive: "test-clean.tar.gz", stratum: "test-clean" },
      { corpus: "librispeech", archive: "test-other.tar.gz", stratum: "test-other" },
    ];
  if (lang === "uk") return [{ corpus: "common-voice", archive: CV_ARCHIVE("uk"), stratum: "common-voice" }];
  if (lang === "pt")
    return [
      { corpus: "mls", archive: `mls_${MLS_NAMES.pt}_opus.tar.gz`, stratum: "mls" },
      { corpus: "common-voice", archive: CV_ARCHIVE("pt"), stratum: "common-voice" },
    ];
  if (MLS_NAMES[lang]) return [{ corpus: "mls", archive: `mls_${MLS_NAMES[lang]}_opus.tar.gz`, stratum: "mls" }];
  throw new Error(`no reference-set source for language ${JSON.stringify(lang)}`);
}

/** FLAC STREAMINFO (right after `fLaC` and the block header): samples and rate → ms. */
export function flacMs(head) {
  if (head.length < 26 || head.toString("latin1", 0, 4) !== "fLaC") throw new Error("not a FLAC stream");
  const rate = (head[18] << 12) | (head[19] << 4) | (head[20] >> 4);
  const total = (head[21] & 0x0f) * 2 ** 32 + head.readUInt32BE(22);
  return Math.round((total * 1000) / rate);
}

/** An Ogg Opus file's length: the last page's granule position less OpusHead's pre-skip, at 48 kHz. */
export function opusMs(file) {
  const head = file.indexOf("OpusHead");
  const last = file.lastIndexOf("OggS");
  if (head < 0 || last < 0) throw new Error("not an Ogg Opus stream");
  const preSkip = file.readUInt16LE(head + 10);
  const granule = Number(file.readBigInt64LE(last + 6));
  return Math.round(((granule - preSkip) * 1000) / 48000);
}

const tsv = (text) => {
  const [head, ...rows] = text.split("\n").filter((l) => l.length);
  const cols = head.split("\t");
  return rows.map((r) => Object.fromEntries(r.split("\t").map((v, i) => [cols[i], v])));
};

/** Common Voice speakers by a short, unsalted hash of `client_id` (the judge's Q7): enough for
 * the split and its disjointness, without republishing the dataset's id. */
export const cvSpeaker = (clientId) => `cv:${createHash("sha256").update(clientId, "utf8").digest("hex").slice(0, 16)}`;

/** The candidates of one source, from its archive stream. */
export async function listSource(src, stream) {
  const texts = new Map();
  const ms = new Map();
  const files = new Map(); // id → member
  const speakers = new Map();
  let rows;
  let durations;
  if (src.corpus === "librispeech") {
    const dir = `LibriSpeech/${src.stratum}/`;
    await scanTarGz(stream, (name) => (!name.startsWith(dir) ? 0 : name.endsWith(".trans.txt") ? Infinity : name.endsWith(".flac") ? 42 : 0), (name, body) => {
      if (name.endsWith(".trans.txt")) {
        for (const line of body.toString("utf8").split("\n").filter(Boolean)) {
          const sp = line.indexOf(" ");
          texts.set(line.slice(0, sp), line.slice(sp + 1).trim());
        }
      } else {
        const id = name.split("/").pop().slice(0, -5);
        ms.set(id, flacMs(body));
        files.set(id, name);
        speakers.set(id, id.split("-")[0]);
      }
    });
  } else if (src.corpus === "mls") {
    const dir = `${src.archive.replace(/\.tar\.gz$/, "")}/test/`;
    let seen = false;
    await scanTarGz(stream, (name) => {
      if (!name.startsWith(dir)) return seen ? -1 : 0;
      seen = true;
      return name.endsWith("/transcripts.txt") || name.endsWith(".opus") ? Infinity : 0;
    }, (name, body) => {
      if (name.endsWith("/transcripts.txt")) {
        for (const line of body.toString("utf8").split("\n").filter(Boolean)) {
          const [id, text] = line.split("\t");
          texts.set(id, text.trim());
        }
      } else {
        const id = name.split("/").pop().slice(0, -5);
        ms.set(id, opusMs(body));
        files.set(id, name);
        speakers.set(id, id.split("_")[0]);
      }
    });
  } else if (src.corpus === "common-voice") {
    const loc = src.archive.match(/-([a-z]{2,3}(?:-[A-Z]{2})?)\.tar\.gz$/)[1];
    await scanTarGz(stream, (name) => (name.endsWith(`/${loc}/test.tsv`) || name.endsWith(`/${loc}/clip_durations.tsv`) ? Infinity : 0), (name, body) => {
      if (name.endsWith("/test.tsv")) rows = { base: name.slice(0, -"test.tsv".length), list: tsv(body.toString("utf8")) };
      else durations = new Map(tsv(body.toString("utf8")).map((r) => [r.clip, Number(r["duration[ms]"])]));
    });
    if (!rows) throw new Error(`${src.archive}: no ${loc}/test.tsv`);
    if (!durations) throw new Error(`${src.archive}: no ${loc}/clip_durations.tsv`);
    for (const r of rows.list) {
      const id = r.path.replace(/\.mp3$/, "");
      texts.set(id, r.sentence.trim());
      ms.set(id, durations?.get(r.path));
      files.set(id, `${rows.base}clips/${r.path}`);
      speakers.set(id, cvSpeaker(r.client_id));
    }
  }
  const prefix = { librispeech: "ls", mls: `mls-${src.archive.split("_")[1]}`, "common-voice": "cv" }[src.corpus];
  return [...files.keys()]
    .filter((id) => texts.has(id) && Number.isFinite(ms.get(id)))
    .map((id) => ({ id: `${prefix}-${id}`, corpus: src.corpus, archive: src.archive, file: files.get(id), speaker: speakers.get(id), durationMs: ms.get(id), text: texts.get(id), stratum: src.stratum }));
}

function pinnedArchive(corpora, src) {
  const a = corpora.corpora.find((c) => c.id === src.corpus)?.archives.find((x) => x.name === src.archive);
  if (!/^[0-9a-f]{64}$/.test(a?.sha256 ?? "")) throw new Error(`${src.corpus}/${src.archive} is not pinned by SHA-256 yet (speech-fixtures.mjs pin or import first)`);
  return a;
}

/** Draws `lang` from its archives and writes it into clips.json, with the drawn and reserve
 * clips extracted and hashed. A language already drawn is drawn again and must come out
 * identical (23b's check); a language with labels is never redrawn. */
export async function drawFromCorpora({ root, lang, cacheDir, fetchFn = fetch, log = () => {} }) {
  if (readLabels(root).get(lang)?.size) throw new Error(`${lang} has labels; its draw is final (a new draw needs a new protocol revision)`);
  const corpora = JSON.parse(readFileSync(`${root}/testdata/speech-gate/corpora.json`, "utf8"));
  const fixtures = JSON.parse(readFileSync(`${root}/testdata/speech-fixtures.json`, "utf8"));
  const exclude = new Set(fixtures.fixtures.map((f) => f.member));
  const srcs = sourcesOf(lang);
  const candidates = [];
  for (const src of srcs) {
    const a = pinnedArchive(corpora, src);
    const at = archivePath(cacheDir, a);
    if (!existsSync(at) && !a.url) throw new Error(`${src.archive} has no URL (an account download): run speech-fixtures.mjs import ${src.corpus} <file> first`);
    await fetchPinned(a.url, at, a.sha256, { fetchFn, label: `${src.corpus}/${src.archive}`, bytes: a.bytes });
    const list = await listSource(src, createReadStream(at));
    log(`${lang}: ${list.length} candidates in ${src.corpus}/${src.archive}`);
    candidates.push(...list);
  }
  const { clips, shortfall } = drawLanguage({ candidates, seed: SEED, lang, exclude, strata: srcs.map((s) => s.stratum) });
  for (const src of srcs) {
    const mine = clips.filter((c) => c.archive === src.archive);
    if (!mine.length) continue;
    const at = archivePath(cacheDir, pinnedArchive(corpora, src));
    const want = new Map(mine.map((c) => [c.file, { dest: fileFor(cacheDir, c.corpus, c.file) }]));
    const got = await extractTarGz(createReadStream(at), want);
    for (const g of got) for (const c of mine.filter((x) => x.file === g.member)) Object.assign(c, { sha256: g.sha256, bytes: g.bytes });
  }
  const ordered = clips.map(({ id, corpus, archive, file, sha256, bytes, speaker, durationMs, words, text, half, role, order, stratum }) => ({
    id, corpus, archive, file, sha256, bytes, speaker, durationMs, words, text, half, role, order, ...(srcs.length > 1 ? { stratum } : {}),
  }));
  const doc = readClips(root);
  const prior = doc.languages[lang];
  const entry = { status: "drawn", sources: srcs.map((s) => ({ corpus: s.corpus, archive: s.archive, stratum: s.stratum })), shortfall, clips: ordered, exclusions: prior?.exclusions ?? [], replacements: prior?.replacements ?? [] };
  if (prior?.status === "drawn") {
    if (JSON.stringify(prior.clips) !== JSON.stringify(entry.clips)) throw new Error(`${lang}: the draw does not reproduce the committed clips.json entries`);
    log(`${lang}: the draw reproduces clips.json (${ordered.length} clips)`);
    return entry;
  }
  doc.languages[lang] = entry;
  writeClips(root, doc);
  const w = (h) => ordered.filter((c) => c.role === "draw" && c.half === h).reduce((a, c) => a + c.words, 0);
  log(`${lang}: drew ${ordered.filter((c) => c.role === "draw").length} clips (select ${w("select")} words, gate ${w("gate")}), ${ordered.filter((c) => c.role === "reserve").length} reserves${shortfall.length ? `; shortfall: ${shortfall.join("; ")}` : ""}`);
  return entry;
}
