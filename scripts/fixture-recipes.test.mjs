import { test, after } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { deriveItem } from "./fixture-cache.mjs";
import { opusSamples, wav } from "./fixture-recipes.mjs";
import { sha256Hex } from "./archive.mjs";
import { flac, oggOpus } from "./flac-fixture.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

// The recipes of plan 7H Task 12 (`concat` over FLAC, `utterances`, `amiWords` over a segment),
// through `deriveItem` against a loopback file server.
const files = new Map();
const server = createServer((req, res) => {
  const body = files.get(req.url);
  if (!body) return res.writeHead(404).end();
  res.writeHead(200, { "content-length": body.length }).end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}`;
after(() => server.close());

const meta = { licence: "CC-BY-4.0", licenceUrl: "https://example.org/licence", licenceReadAt: "2026-11-18", attribution: "Example" };
const served = (id, file, body) => {
  files.set(`/${file}`, body);
  return { id, source: "test", release: "r1", url: `${base}/${file}`, file, sha256: sha256Hex(body), bytes: body.length, ...meta };
};
const derived = (id, file, from, recipe, body, over = {}) => ({ id, source: "test", release: "r1", file, sha256: sha256Hex(body), bytes: body.length, ...meta, derived: { from, recipe }, ...over });
const manifest = (...items) => ({ v: 1, items });
const json = (v) => Buffer.from(`${JSON.stringify(v)}\n`);
const wave = (n, f) => Array.from({ length: n }, (_, i) => f(i));
const opts = () => ({ cacheDir: join(fixtureRoot({}), "cache"), root: fixtureRoot({}) });

const U0 = flac({ channels: [wave(16000 * 1.5, (i) => Math.round(8000 * Math.sin(i / 9)))] }); // 1.5 s
const U1 = flac({ channels: [wave(16000 * 0.75, (i) => Math.round(5000 * Math.sin(i / 4)))] }); // 0.75 s
const TRANS = Buffer.from("spk-ch-0000 HELLO THERE\nspk-ch-0001 GENERAL KENOBI\nspk-ch-0002 NOT USED\n");

test("concat decodes FLAC utterances and joins them into one WAV", async () => {
  const u0 = served("u0", "spk-ch-0000.flac", U0.file);
  const u1 = served("u1", "spk-ch-0001.flac", U1.file);
  const want = wav.encode({ format: 1, channels: 1, rate: 16000, bits: 16 }, Buffer.concat([U0.pcm, U1.pcm]));
  const both = derived("both", "both.wav", ["u0", "u1"], { kind: "concat" }, want);
  assert.deepEqual(readFileSync(await deriveItem(manifest(u0, u1, both), "both", opts())), want);
});

test("utterances: one row per utterance, laid end to end on one asset as concat lays them", async () => {
  const t = served("t", "spk-ch.trans.txt", TRANS);
  const u0 = served("u0", "spk-ch-0000.flac", U0.file);
  const u1 = served("u1", "spk-ch-0001.flac", U1.file);
  const table = [
    { asset: "a1_<tag>", id: "spk-ch-0000", startUs: 0, endUs: 1_500_000, text: "HELLO THERE" },
    { asset: "a1_<tag>", id: "spk-ch-0001", startUs: 1_500_000, endUs: 2_250_000, text: "GENERAL KENOBI" },
  ];
  const recipe = { kind: "utterances", transcript: "t", asset: "a1_<tag>" };
  const words = derived("words", "words.json", ["t", "u0", "u1"], recipe, json(table));
  assert.deepEqual(JSON.parse(readFileSync(await deriveItem(manifest(t, u0, u1, words), "words", opts()), "utf8")), table);
  // An utterance the transcript does not name is refused.
  const lone = served("lone", "spk-ch-0009.flac", U1.file);
  const bad = derived("bad", "bad.json", ["t", "lone"], recipe, json([]));
  await assert.rejects(deriveItem(manifest(t, lone, bad), "bad", opts()), /spk-ch-0009.*not in t/);
});

test("utterances over Ogg Opus: each utterance its own asset from 0, its length the last granule less the pre-skip", async () => {
  const tsv = served("t", "transcripts.txt", Buffer.from("es_1_000048\tdueño amoroso\nes_1_000137\teres tú\n"));
  const o0 = served("o0", "es_1_000048.opus", oggOpus({ samples: 48000 * 2 + 24, preSkip: 312 }));
  const o1 = served("o1", "es_1_000137.opus", oggOpus({ samples: 48000, preSkip: 120 }));
  const table = [
    { asset: "a1_<tag>", id: "es_1_000048", startUs: 0, endUs: 2_000_500, text: "dueño amoroso" },
    { asset: "a2_<tag>", id: "es_1_000137", startUs: 0, endUs: 1_000_000, text: "eres tú" },
  ];
  const recipe = { kind: "utterances", transcript: "t", assets: ["a1_<tag>", "a2_<tag>"] };
  const words = derived("words", "words.json", ["t", "o0", "o1"], recipe, json(table));
  assert.deepEqual(JSON.parse(readFileSync(await deriveItem(manifest(tsv, o0, o1, words), "words", opts()), "utf8")), table);
  // A page whose CRC does not hold, or a stream without OpusHead, is refused.
  const page = oggOpus({ samples: 960 });
  page[40] ^= 1;
  assert.throws(() => opusSamples(page), /CRC/);
  assert.throws(() => opusSamples(Buffer.from("OggS")), /Ogg|Opus/);
});

test("amiWords over a segment: words inside it, shifted to its start; a word across an edge is refused", async () => {
  const xml = (rows) => Buffer.from(`<?xml version="1.0" encoding="ISO-8859-1"?>\n<nite:root xmlns:nite="http://nite.sourceforge.net/">\n${rows}\n</nite:root>\n`);
  const a = served("wa", "M.A.words.xml", xml(`<w nite:id="M.A.w0" starttime="9.5" endtime="9.9">before</w>\n<w nite:id="M.A.w1" starttime="10.25" endtime="10.5">Um</w>\n<w nite:id="M.A.w2" starttime="11" endtime="11.5">yes</w>`));
  const b = served("wb", "M.B.words.xml", xml(`<w nite:id="M.B.w0" starttime="10.5" endtime="10.75">okay</w>\n<w nite:id="M.B.w1" starttime="12.1" endtime="12.4">after</w>`));
  const table = [
    { asset: "a1_<tag>", id: "M.A.w1", startUs: 250_000, endUs: 500_000, text: "Um", filler: true, speaker: "PM" },
    { asset: "a1_<tag>", id: "M.B.w0", startUs: 500_000, endUs: 750_000, text: "okay", speaker: "ID" },
    { asset: "a1_<tag>", id: "M.A.w2", startUs: 1_000_000, endUs: 1_500_000, text: "yes", speaker: "PM" },
  ];
  const recipe = { kind: "amiWords", asset: "a1_<tag>", speakers: { wa: "PM", wb: "ID" }, fillers: ["um", "uh"] };
  const words = derived("words", "words.json", ["wa", "wb"], recipe, json(table), { segment: { startUs: 10_000_000, endUs: 12_000_000 } });
  assert.deepEqual(JSON.parse(readFileSync(await deriveItem(manifest(a, b, words), "words", opts()), "utf8")), table);
  const across = { ...words, segment: { startUs: 10_000_000, endUs: 12_200_000 } };
  await assert.rejects(deriveItem(manifest(a, b, across), "words", opts()), /M\.B\.w1 crosses the segment/);
});

test("amiWords reads each speaker's role from corpusResources/meetings.xml, refusing a words file it does not name", async () => {
  const xml = (rows) => Buffer.from(`<?xml version="1.0" encoding="ISO-8859-1"?>\n<nite:root xmlns:nite="http://nite.sourceforge.net/">\n${rows}\n</nite:root>\n`);
  const meetings = served("mt", "meetings.xml", xml(`<meeting nite:id="m1" observation="ES2002b"><speaker nxt_agent="A" role="UI"/></meeting>\n<meeting nite:id="m2" observation="ES2002a">\n<speaker nite:id="ES2002a_2" nxt_agent="B" global_name="FEE005" role="PM"/>\n<speaker nite:id="ES2002a_1" nxt_agent="A" role="ID"/>\n</meeting>`));
  const a = served("wa", "ES2002a.A.words.xml", xml(`<w nite:id="ES2002a.A.w0" starttime="1" endtime="1.5">yes</w>`));
  const b = served("wb", "ES2002a.B.words.xml", xml(`<w nite:id="ES2002a.B.w0" starttime="0.5" endtime="0.75">okay</w>`));
  const c = served("wc", "ES2002a.C.words.xml", xml(`<w nite:id="ES2002a.C.w0" starttime="2" endtime="2.5">no</w>`));
  const table = [
    { asset: "a1_<tag>", id: "ES2002a.B.w0", startUs: 500_000, endUs: 750_000, text: "okay", speaker: "PM" },
    { asset: "a1_<tag>", id: "ES2002a.A.w0", startUs: 1_000_000, endUs: 1_500_000, text: "yes", speaker: "ID" },
  ];
  const recipe = { kind: "amiWords", asset: "a1_<tag>", meetings: "mt", fillers: ["um"] };
  const words = derived("words", "words.json", ["mt", "wa", "wb"], recipe, json(table));
  assert.deepEqual(JSON.parse(readFileSync(await deriveItem(manifest(meetings, a, b, words), "words", opts()), "utf8")), table);
  const unnamed = derived("words", "words.json", ["mt", "wa", "wc"], recipe, json(table));
  await assert.rejects(deriveItem(manifest(meetings, a, c, unnamed), "words", opts()), /ES2002a\.C\.words\.xml.*no speaker C in meeting ES2002a/);
});

test("srt: one SubRip cue per row of a word table, at the row's span and with its text", async () => {
  const table = [
    { asset: "a1_<tag>", id: "spk-ch-0001", startUs: 1_500_000, endUs: 3_725_000, text: "GENERAL KENOBI" },
    { asset: "a1_<tag>", id: "spk-ch-0000", startUs: 0, endUs: 1_500_000, text: "HELLO THERE" },
    { asset: "a1_<tag>", id: "spk-ch-0002", startUs: 3_661_725_000, endUs: 3_662_000_000, text: "AN HOUR ON" },
  ];
  const t = served("table", "table.json", json(table));
  const want = Buffer.from(
    "1\n00:00:00,000 --> 00:00:01,500\nHELLO THERE\n\n" + "2\n00:00:01,500 --> 00:00:03,725\nGENERAL KENOBI\n\n" + "3\n01:01:01,725 --> 01:01:02,000\nAN HOUR ON\n",
  );
  const srt = derived("cues", "cues.srt", "table", { kind: "srt" }, want);
  assert.equal(readFileSync(await deriveItem(manifest(t, srt), "cues", opts()), "utf8"), want.toString());
  // A time off the millisecond grid, or a row without text, is refused (SubRip holds milliseconds).
  for (const [row, why] of [
    [{ ...table[1], endUs: 1_500_500 }, /not on the millisecond grid/],
    [{ ...table[1], text: " " }, /no text/],
  ]) {
    const bad = served("bad", "bad.json", json([row]));
    await assert.rejects(deriveItem(manifest(bad, derived("out", "out.srt", "bad", { kind: "srt" }, Buffer.from("x"))), "out", opts()), why);
  }
});
