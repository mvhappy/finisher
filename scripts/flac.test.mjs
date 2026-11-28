import { test } from "node:test";
import assert from "node:assert/strict";
import { decodeFlac } from "./flac.mjs";
import { flac } from "./flac-fixture.mjs";

const wave = (n, f) => Array.from({ length: n }, (_, i) => f(i));
const tone = (i) => Math.round(9000 * Math.sin(i / 7) + 3000 * Math.sin(i / 2.3));

test("flac decodes fixed, LPC, verbatim and constant subframes to the samples", () => {
  const x = wave(1000, tone);
  for (const form of [
    () => ({ kind: "fixed", order: 0, k: 14 }),
    () => ({ kind: "fixed", order: 1, k: 10 }),
    (n) => ({ kind: "fixed", order: n % 5, k: 12, po: n % 3 }),
    () => ({ kind: "lpc", coefs: [1800, -900], precision: 13, shift: 10, k: 9, po: 2 }),
    () => ({ kind: "lpc", coefs: [-3, 7, 120, 900, -5, 2, 1, 0], precision: 12, shift: 9, k: 15 }),
    () => ({ kind: "verbatim" }),
  ]) {
    const { file, pcm } = flac({ channels: [x], form });
    const got = decodeFlac(file);
    assert.deepEqual({ rate: got.rate, channels: got.channels, bits: got.bits, frames: got.frames }, { rate: 16000, channels: 1, bits: 16, frames: 1000 });
    assert.deepEqual(got.data, pcm);
  }
  const flat = wave(300, () => -1234);
  assert.deepEqual(decodeFlac(flac({ channels: [flat], form: () => ({ kind: "constant" }) }).file).data, flac({ channels: [flat] }).pcm);
});

test("flac undoes stereo decorrelation and wasted bits", () => {
  const l = wave(700, tone);
  const r = wave(700, (i) => Math.round(tone(i + 3) * 0.8));
  for (const assign of [0, 8, 9, 10]) {
    const { file, pcm } = flac({ channels: [l, r], assign, form: () => ({ kind: "fixed", order: 2, k: 11 }) });
    assert.deepEqual(decodeFlac(file).data, pcm, `channel assignment ${assign}`);
  }
  const even = wave(512, (i) => Math.round(tone(i) / 4) * 4);
  const w = flac({ channels: [even], form: () => ({ kind: "fixed", order: 1, wasted: 2, k: 9 }) });
  assert.deepEqual(decodeFlac(w.file).data, w.pcm);
});

test("flac fails closed: a wrong MD5, a broken CRC, a cut-short file, not FLAC", () => {
  const x = wave(600, tone);
  const { file } = flac({ channels: [x] });
  const md5At = 4 + 4 + 18; // marker, block header, STREAMINFO up to the MD5
  const badMd5 = Buffer.from(file);
  badMd5[md5At] ^= 1;
  assert.throws(() => decodeFlac(badMd5), /MD5/);
  const badCrc = Buffer.from(file);
  badCrc[badCrc.length - 3] ^= 0x10;
  assert.throws(() => decodeFlac(badCrc), /CRC|residual|frame/);
  assert.throws(() => decodeFlac(file.subarray(0, file.length - 40)), /short|samples|frame/);
  assert.throws(() => decodeFlac(Buffer.from("RIFF0000WAVE")), /not a FLAC/);
  // No MD5 in STREAMINFO: the frames' CRCs still hold, so it decodes.
  const noMd5 = flac({ channels: [x], md5: false });
  assert.deepEqual(decodeFlac(noMd5.file).data, noMd5.pcm);
});
