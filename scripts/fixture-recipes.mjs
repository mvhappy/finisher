// The recipes `scripts/fixture-cache.mjs derive` runs (plan 7H Decision 6): each is a pure
// function of its sources' bytes, `(item, [{id, file, bytes}]) → Buffer`, so a derived fixture
// is rebuilt the same everywhere and checked by its pinned hash.
//
// - `segment`: the item's `segment` [startUs, endUs) of one WAV, cut on whole frames.
// - `concat`: WAV or FLAC utterances of one format joined in order into one WAV (FLAC is
//   decoded by `flac.mjs`, which checks its CRCs and MD5).
// - `amiWords`: AMI words XML (one source per speaker) into a word table for `asset`; each
//   speaker named by `speakers`, or read from AMI's `meetings.xml` (the `meetings` source: the
//   role of that meeting's agent); with a `segment`, only the words inside it, shifted to its
//   start (a word across an edge is refused).
// - `utterances`: a corpus transcript (LibriSpeech `<id> <TEXT>` or MLS `<id>\t<text>` lines)
//   and its utterances' audio (WAV, FLAC or Ogg Opus, each named `<id>.<ext>`) into a word table
//   of one row per utterance: on one `asset` laid end to end as `concat` lays them, or each on
//   its own asset of `assets` from 0. The row is the utterance: its text, its exact span.
// - `srt`: a word table (one source, as `utterances` or `amiWords` write it) into SubRip, one cue
//   per row in time order at the row's exact span (on the millisecond grid) with its text, for
//   `fin caption import --srt` (which spreads a cue's words over its time by their characters).
import { decodeFlac } from "./flac.mjs";

/** RIFF WAVE, PCM or float, as the recipes read and write it. `encode` writes the canonical
 * 44-byte header (only `fmt ` and `data`), so an output depends on the samples alone. */
export const wav = {
  decode(buf) {
    if (buf.length < 12 || buf.toString("latin1", 0, 4) !== "RIFF" || buf.toString("latin1", 8, 12) !== "WAVE") throw new Error("not a WAV file");
    let fmt;
    let data;
    for (let at = 12; at + 8 <= buf.length; ) {
      const id = buf.toString("latin1", at, at + 4);
      const size = buf.readUInt32LE(at + 4);
      const body = buf.subarray(at + 8, Math.min(buf.length, at + 8 + size));
      if (id === "fmt ") {
        const tag = body.readUInt16LE(0);
        fmt = { format: tag === 0xfffe ? body.readUInt16LE(24) : tag, channels: body.readUInt16LE(2), rate: body.readUInt32LE(4), bits: body.readUInt16LE(14) };
      } else if (id === "data") data = body;
      at += 8 + size + (size & 1);
    }
    if (!fmt || !data) throw new Error("a WAV file without fmt or data");
    if (fmt.format !== 1 && fmt.format !== 3) throw new Error(`WAV format ${fmt.format} is neither PCM nor float`);
    if (!fmt.channels || !fmt.bits || fmt.bits % 8) throw new Error("a WAV file with no whole-byte frames");
    return { fmt, data };
  },
  encode({ format, channels, rate, bits }, data) {
    const h = Buffer.alloc(44);
    const block = (channels * bits) / 8;
    h.write("RIFF", 0, "latin1");
    h.writeUInt32LE(36 + data.length, 4);
    h.write("WAVEfmt ", 8, "latin1");
    h.writeUInt32LE(16, 16);
    h.writeUInt16LE(format, 20);
    h.writeUInt16LE(channels, 22);
    h.writeUInt32LE(rate, 24);
    h.writeUInt32LE(rate * block, 28);
    h.writeUInt16LE(block, 32);
    h.writeUInt16LE(bits, 34);
    h.write("data", 36, "latin1");
    h.writeUInt32LE(data.length, 40);
    return Buffer.concat([h, data, data.length & 1 ? Buffer.alloc(1) : Buffer.alloc(0)]);
  },
};

const sameFmt = (a, b) => a.format === b.format && a.channels === b.channels && a.rate === b.rate && a.bits === b.bits;
/** The first frame at or after `us` (exact: integer microseconds times an integer rate). */
const frameAt = (us, rate) => Number((BigInt(us) * BigInt(rate) + 999_999n) / 1_000_000n);

const XML_ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
const unescapeXml = (s) =>
  s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (all, e) => {
    if (e[0] !== "#") return XML_ENTITIES[e] ?? all;
    return String.fromCodePoint(e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10));
  });
const attrs = (s) => Object.fromEntries([...s.matchAll(/([\w:.-]+)\s*=\s*"([^"]*)"/g)].map((a) => [a[1], unescapeXml(a[2])]));
const secondsToUs = (s, at) => {
  if (!/^\d+(\.\d+)?$/.test(s ?? "")) throw new Error(`${at}: a word without a start or end time`);
  return Math.round(Number(s) * 1e6);
};

/** Each recipe kind: `(item, [{id, bytes}]) → Buffer`. Pure functions of the sources' bytes. */
export const RUN = {
  segment(it, [src]) {
    const { fmt, data } = wav.decode(src.bytes);
    const block = (fmt.channels * fmt.bits) / 8;
    const frames = Math.floor(data.length / block);
    const [a, b] = [frameAt(it.segment.startUs, fmt.rate), frameAt(it.segment.endUs, fmt.rate)];
    if (b > frames) throw new Error(`${it.id}: the segment ends after ${src.id} (${frames} frames)`);
    return wav.encode(fmt, data.subarray(a * block, b * block));
  },
  concat(it, inputs) {
    const parts = inputs.map((x) => ({ id: x.id, ...pcm(x) }));
    const fmt = parts[0].fmt;
    for (const p of parts) if (!sameFmt(p.fmt, fmt)) throw new Error(`${it.id}: the format differs between ${parts[0].id} and ${p.id}`);
    return wav.encode(fmt, Buffer.concat(parts.map((p) => p.data)));
  },
  amiWords(it, inputs) {
    const { asset, speakers: given, meetings, fillers = [] } = it.derived.recipe;
    const [from, to] = it.segment ? [it.segment.startUs, it.segment.endUs] : [0, Infinity];
    const filler = new Set(fillers.map((f) => f.toLowerCase()));
    const speakers = meetings === undefined ? given : rolesOf(it, inputs.find((x) => x.id === meetings), inputs.filter((x) => x.id !== meetings));
    const rows = [];
    for (const x of inputs) {
      if (x.id === meetings) continue;
      const text = xmlText(x.bytes);
      for (const w of text.matchAll(/<w\b([^>]*?)>([^<]*)<\/w>/g)) {
        const a = attrs(w[1]);
        if (a.punc === "true") continue;
        const id = a["nite:id"];
        if (!id) throw new Error(`${x.id}: a word without nite:id`);
        const word = unescapeXml(w[2]).trim();
        const [s, e] = [secondsToUs(a.starttime, id), secondsToUs(a.endtime, id)];
        if (e <= from || s >= to) continue;
        if (s < from || e > to) throw new Error(`${it.id}: word ${id} crosses the segment's edge (${s}..${e} µs)`);
        const row = { asset, id, startUs: s - from, endUs: e - from, text: word };
        if (filler.has(word.toLowerCase())) row.filler = true;
        row.speaker = speakers[x.id];
        rows.push(row);
      }
    }
    rows.sort((p, q) => p.startUs - q.startUs || p.endUs - q.endUs || (p.id < q.id ? -1 : p.id > q.id ? 1 : 0));
    return Buffer.from(`${JSON.stringify(rows)}\n`);
  },
  utterances(it, inputs) {
    const { transcript, asset, assets } = it.derived.recipe;
    const t = inputs.find((x) => x.id === transcript);
    const lines = new Map();
    for (const line of t.bytes.toString("utf8").split(/\r?\n/)) {
      const m = /^(\S+)\s+(.*\S)\s*$/.exec(line);
      if (m) lines.set(m[1], m[2]);
    }
    const audio = inputs.filter((x) => x !== t);
    const rows = [];
    let atUs = 0;
    let frames = 0;
    let rate;
    audio.forEach((x, i) => {
      const uid = x.file.replace(/\.[^.]+$/, "");
      const text = lines.get(uid);
      if (text === undefined) throw new Error(`${it.id}: utterance ${uid} is not in ${transcript}`);
      const len = audioLength(x);
      if (assets) rows.push({ asset: assets[i], id: uid, startUs: 0, endUs: len.us, text });
      else {
        if (rate !== undefined && len.rate !== rate) throw new Error(`${it.id}: ${x.id} has another rate than the utterances before it`);
        rate = len.rate;
        const startUs = atUs;
        frames += len.frames;
        atUs = Math.round((frames * 1e6) / rate);
        rows.push({ asset, id: uid, startUs, endUs: atUs, text });
      }
    });
    return Buffer.from(`${JSON.stringify(rows)}\n`);
  },
  srt(it, [src]) {
    const rows = JSON.parse(src.bytes.toString("utf8"));
    if (!Array.isArray(rows)) throw new Error(`${it.id}: ${src.id} is not a word table`);
    const stamp = (us, id) => {
      if (!Number.isSafeInteger(us) || us < 0 || us % 1000 !== 0) throw new Error(`${it.id}: row ${id}: ${us} µs is not on the millisecond grid`);
      const ms = us / 1000;
      const p = (n, w) => String(n).padStart(w, "0");
      return `${p(Math.floor(ms / 3_600_000), 2)}:${p(Math.floor(ms / 60_000) % 60, 2)}:${p(Math.floor(ms / 1000) % 60, 2)},${p(ms % 1000, 3)}`;
    };
    const cues = [...rows]
      .sort((p, q) => p.startUs - q.startUs || p.endUs - q.endUs)
      .map((r, i) => {
        const text = typeof r.text === "string" ? r.text.trim().replace(/\s+/g, " ") : "";
        if (text === "") throw new Error(`${it.id}: row ${r.id} has no text`);
        if (!(r.endUs > r.startUs)) throw new Error(`${it.id}: row ${r.id} ends before it starts`);
        return `${i + 1}\n${stamp(r.startUs, r.id)} --> ${stamp(r.endUs, r.id)}\n${text}\n`;
      });
    return Buffer.from(cues.join("\n"));
  },
};

/** An XML file's text, in the encoding its declaration names (AMI's are ISO-8859-1). */
function xmlText(bytes) {
  const head = bytes.toString("latin1", 0, 200);
  return bytes.toString(/encoding="(ISO-8859-1|latin-?1)"/i.test(head) ? "latin1" : "utf8");
}

/**
 * Each words source's speaker, read from AMI's `corpusResources/meetings.xml` (`m`): a source
 * is `<meeting>.<agent>.words.xml`, and its speaker is the `role` of the `<speaker nxt_agent>`
 * of that `<meeting observation>`. A source the file does not name is refused.
 */
function rolesOf(it, m, sources) {
  const text = xmlText(m.bytes);
  const out = {};
  for (const x of sources) {
    const name = /^([A-Za-z0-9]+)\.([A-Z])\.words\.xml$/.exec(x.file);
    if (!name) throw new Error(`${it.id}: ${x.file} is not named <meeting>.<agent>.words.xml`);
    const [, meeting, agent] = name;
    const block = [...text.matchAll(/<meeting\b([^>]*)>([\s\S]*?)<\/meeting>/g)].find((b) => attrs(b[1]).observation === meeting);
    const sp = block && [...block[2].matchAll(/<speaker\b([^>]*?)\/?>/g)].map((s) => attrs(s[1])).find((a) => a.nxt_agent === agent);
    if (!sp?.role) throw new Error(`${it.id}: ${x.file}: ${m.id} has no speaker ${agent} in meeting ${meeting}`);
    out[x.id] = sp.role;
  }
  return out;
}

/** A source's PCM as `wav.decode` gives it: a WAV as it is, a FLAC decoded. */
function pcm(x) {
  if (x.bytes.toString("latin1", 0, 4) !== "fLaC") return wav.decode(x.bytes);
  const f = decodeFlac(x.bytes);
  return { fmt: { format: 1, channels: f.channels, rate: f.rate, bits: f.bits }, data: f.data };
}

/** A source's length: `{us, frames, rate}` (frames at `rate`; Opus at 48 kHz). */
function audioLength(x) {
  if (x.bytes.toString("latin1", 0, 4) === "OggS") {
    const n = opusSamples(x.bytes);
    return { us: Math.round((n * 1e6) / 48000), frames: n, rate: 48000 };
  }
  const { fmt, data } = pcm(x);
  const frames = Math.floor(data.length / ((fmt.channels * fmt.bits) / 8));
  return { us: Math.round((frames * 1e6) / fmt.rate), frames, rate: fmt.rate };
}

const OGG_CRC = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i << 24;
  for (let k = 0; k < 8; k++) c = c & 0x80000000 ? (c << 1) ^ 0x04c11db7 : c << 1;
  OGG_CRC[i] = c >>> 0;
}

/**
 * The samples (48 kHz) an Ogg Opus file plays: the last page's granule position less the
 * OpusHead pre-skip (RFC 7845 §4), as `fin-probe` counts them. Every page's CRC is checked;
 * one logical stream only.
 */
export function opusSamples(buf) {
  let at = 0;
  let last = -1n;
  let preSkip;
  let serial;
  while (at < buf.length) {
    if (at + 27 > buf.length || buf.toString("latin1", at, at + 4) !== "OggS") throw new Error(`not an Ogg page at byte ${at}`);
    const nseg = buf[at + 26];
    const lacing = buf.subarray(at + 27, at + 27 + nseg);
    const len = 27 + nseg + lacing.reduce((a, b) => a + b, 0);
    if (at + len > buf.length) throw new Error("an Ogg page cut short");
    const page = Buffer.from(buf.subarray(at, at + len));
    const want = page.readUInt32LE(22);
    page.writeUInt32LE(0, 22);
    let c = 0;
    for (const b of page) c = ((c << 8) ^ OGG_CRC[((c >>> 24) ^ b) & 0xff]) >>> 0;
    if (c !== want) throw new Error(`Ogg page CRC mismatch at byte ${at}`);
    const s = page.readUInt32LE(14);
    if (serial === undefined) serial = s;
    else if (s !== serial) throw new Error("an Ogg file with more than one stream");
    const body = page.subarray(27 + nseg);
    if (preSkip === undefined) {
      if (body.toString("latin1", 0, 8) !== "OpusHead" || body.length < 19) throw new Error("not an Ogg Opus file (no OpusHead)");
      preSkip = body.readUInt16LE(10);
    }
    const g = page.readBigInt64LE(6);
    if (g !== -1n) last = g;
    at += len;
  }
  if (preSkip === undefined || last < BigInt(preSkip)) throw new Error("an Ogg Opus file without audio");
  return Number(last) - preSkip;
}
