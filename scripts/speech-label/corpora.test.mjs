// The corpus readers behind the reference-set draw (8C Task 23a), on tiny in-memory archives.
import { test } from "node:test";
import assert from "node:assert/strict";
import { Readable } from "node:stream";
import { cvSpeaker, flacMs, listSource, opusMs, sourcesOf } from "./corpora.mjs";
import { tarGz } from "../archive-fixture.mjs";

/** A FLAC head: `fLaC`, a STREAMINFO block header, then STREAMINFO with `rate` and `samples`. */
function flac(rate, samples) {
  const b = Buffer.alloc(42);
  b.write("fLaC", 0, "latin1");
  b[4] = 0x80; // last block, type 0 (STREAMINFO)
  b.writeUIntBE(34, 5, 3);
  b[18] = (rate >> 12) & 0xff;
  b[19] = (rate >> 4) & 0xff;
  b[20] = ((rate & 0x0f) << 4) | 0x01; // mono, part of bps
  b[21] = 0xf0 | Math.floor(samples / 2 ** 32);
  b.writeUInt32BE(samples % 2 ** 32, 22);
  return b;
}

/** An Ogg Opus file: an OpusHead page with `preSkip`, then a last page at `granule`. */
function opus(preSkip, granule) {
  const page = (g, body) => {
    const h = Buffer.alloc(27);
    h.write("OggS", 0, "latin1");
    h.writeBigInt64LE(BigInt(g), 6);
    return Buffer.concat([h, body]);
  };
  const head = Buffer.alloc(19);
  head.write("OpusHead", 0, "latin1");
  head[8] = 1;
  head[9] = 1;
  head.writeUInt16LE(preSkip, 10);
  return Buffer.concat([page(0, head), page(granule, Buffer.from("audio"))]);
}

const stream = (entries) => Readable.from([tarGz(entries)]);

test("flac and opus lengths come from their headers", () => {
  assert.equal(flacMs(flac(16000, 16000 * 12)), 12000);
  assert.equal(opusMs(opus(312, 312 + 48000 * 9)), 9000);
  assert.throws(() => flacMs(Buffer.alloc(42)), /not a FLAC/);
});

test("LibriSpeech: utterances with their text, speaker, stratum and length", async () => {
  const base = "LibriSpeech/test-other/700/12";
  const got = await listSource(sourcesOf("en")[1], stream([
    { name: `${base}/700-12.trans.txt`, data: "700-12-0000 HELLO THERE\n700-12-0001 NO AUDIO HERE\n" },
    { name: `${base}/700-12-0000.flac`, data: Buffer.concat([flac(16000, 160000), Buffer.alloc(100)]) },
    { name: "LibriSpeech/test-clean/1/1/1-1-0000.flac", data: flac(16000, 160000) },
  ]));
  assert.deepEqual(got, [{ id: "ls-700-12-0000", corpus: "librispeech", archive: "test-other.tar.gz", file: `${base}/700-12-0000.flac`, speaker: "700", durationMs: 10000, text: "HELLO THERE", stratum: "test-other" }]);
});

test("MLS: the test split only, lengths from the Opus files", async () => {
  const root = "mls_german_opus";
  const got = await listSource(sourcesOf("de")[0], stream([
    { name: `${root}/dev/transcripts.txt`, data: "1_2_000001\tnot this\n" },
    { name: `${root}/test/transcripts.txt`, data: "10_20_000003\tguten tag\n" },
    { name: `${root}/test/audio/10/20/10_20_000003.opus`, data: opus(312, 312 + 48000 * 15) },
    { name: `${root}/train/transcripts.txt`, data: "never read" },
  ]));
  assert.deepEqual(got, [{ id: "mls-german-10_20_000003", corpus: "mls", archive: "mls_german_opus.tar.gz", file: `${root}/test/audio/10/20/10_20_000003.opus`, speaker: "10", durationMs: 15000, text: "guten tag", stratum: "mls" }]);
});

test("Common Voice: test.tsv rows, hashed speakers, clip durations", async () => {
  const root = "cv-corpus-27.0-2026-09-11/uk";
  const got = await listSource(sourcesOf("uk")[0], stream([
    { name: `${root}/test.tsv`, data: "client_id\tpath\tsentence_id\tsentence\n" + "abc\tcommon_voice_uk_1.mp3\ts1\tдобрий день усім\n" },
    { name: `${root}/clip_durations.tsv`, data: "clip\tduration[ms]\ncommon_voice_uk_1.mp3\t4100\n" },
    { name: `${root}/train.tsv`, data: "client_id\tpath\tsentence_id\tsentence\nx\ty.mp3\ts\tnot test\n" },
  ]));
  assert.deepEqual(got, [{ id: "cv-common_voice_uk_1", corpus: "common-voice", archive: "cv-corpus-27.0-2026-09-11-uk.tar.gz", file: `${root}/clips/common_voice_uk_1.mp3`, speaker: cvSpeaker("abc"), durationMs: 4100, text: "добрий день усім", stratum: "common-voice" }]);
  assert.match(cvSpeaker("abc"), /^cv:[0-9a-f]{16}$/);
});

test("sources per language, in stratum order", () => {
  assert.deepEqual(sourcesOf("pt").map((s) => s.stratum), ["mls", "common-voice"]);
  assert.deepEqual(sourcesOf("en").map((s) => s.stratum), ["test-clean", "test-other"]);
  assert.throws(() => sourcesOf("xx"), /no reference-set source/);
});
