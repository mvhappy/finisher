// A FLAC decoder for the eval fixture recipes (plan 7H Task 12): LibriSpeech ships its
// utterances as FLAC, and a recipe joins them into one WAV (`fixture-cache.mjs` `concat`). It
// reads what the format allows for PCM up to 24 bits (https://xiph.org/flac/format.html):
// CONSTANT, VERBATIM, FIXED and LPC subframes, Rice and Rice2 residuals with escapes, wasted
// bits, and left/side, right/side and mid/side stereo. It fails closed: every frame's CRC-8
// and CRC-16 are checked, the sample count must be STREAMINFO's, and when STREAMINFO carries
// an MD5 of the samples, the decoded samples must match it. Nothing here writes a file.
import { createHash } from "node:crypto";

class BitReader {
  constructor(buf, at) {
    this.buf = buf;
    this.pos = at * 8;
  }
  get byte() {
    return this.pos >> 3;
  }
  bit() {
    const p = this.pos++;
    if (p >> 3 >= this.buf.length) throw new Error("FLAC frame cut short");
    return (this.buf[p >> 3] >> (7 - (p & 7))) & 1;
  }
  /** `n` bits (n ≤ 36) as an unsigned number. */
  read(n) {
    let v = 0;
    for (let i = 0; i < n; i++) v = v * 2 + this.bit();
    return v;
  }
  signed(n) {
    if (n === 0) return 0;
    const v = this.read(n);
    return v >= 2 ** (n - 1) ? v - 2 ** n : v;
  }
  unary() {
    let q = 0;
    while (this.bit() === 0) q++;
    return q;
  }
  align() {
    this.pos = (this.pos + 7) & ~7;
  }
}

const CRC8 = new Uint8Array(256);
const CRC16 = new Uint16Array(256);
for (let i = 0; i < 256; i++) {
  let a = i;
  let b = i << 8;
  for (let k = 0; k < 8; k++) {
    a = a & 0x80 ? ((a << 1) ^ 0x07) & 0xff : (a << 1) & 0xff;
    b = b & 0x8000 ? ((b << 1) ^ 0x8005) & 0xffff : (b << 1) & 0xffff;
  }
  CRC8[i] = a;
  CRC16[i] = b;
}
const crc8 = (buf, a, b) => {
  let c = 0;
  for (let i = a; i < b; i++) c = CRC8[c ^ buf[i]];
  return c;
};
const crc16 = (buf, a, b) => {
  let c = 0;
  for (let i = a; i < b; i++) c = ((c << 8) & 0xffff) ^ CRC16[(c >> 8) ^ buf[i]];
  return c;
};

const FIXED = [[], [1], [2, -1], [3, -3, 1], [4, -6, 4, -1]];

/** STREAMINFO and where the first frame starts. */
function readHeader(buf) {
  if (buf.length < 42 || buf.toString("latin1", 0, 4) !== "fLaC") throw new Error("not a FLAC file");
  let at = 4;
  let info;
  for (let last = false; !last; ) {
    if (at + 4 > buf.length) throw new Error("FLAC metadata cut short");
    last = (buf[at] & 0x80) !== 0;
    const type = buf[at] & 0x7f;
    const len = buf.readUIntBE(at + 1, 3);
    if (type === 0) {
      const r = new BitReader(buf, at + 4);
      r.read(16); // min block size
      const maxBlock = r.read(16);
      r.read(24);
      r.read(24);
      const rate = r.read(20);
      const channels = r.read(3) + 1;
      const bps = r.read(5) + 1;
      const total = r.read(36);
      const md5 = buf.subarray(at + 4 + 18, at + 4 + 34);
      info = { maxBlock, rate, channels, bps, total, md5 };
    }
    at += 4 + len;
  }
  if (!info) throw new Error("FLAC without STREAMINFO");
  if (info.bps > 24) throw new Error(`FLAC with ${info.bps}-bit samples (24 at most)`);
  if (!info.rate || !info.total) throw new Error("FLAC without a sample rate or a sample count");
  return { info, at };
}

const BLOCK = (code, r) => (code === 1 ? 192 : code <= 5 ? 576 << (code - 2) : code === 6 ? r.read(8) + 1 : code === 7 ? r.read(16) + 1 : 256 << (code - 8));
const SIZE = [0, 8, 12, 0, 16, 20, 24, 0];

/** The frame number's UTF-8-like coding: its bytes, skipped (the decoder counts samples). */
function skipCodedNumber(r) {
  const first = r.read(8);
  let more = 0;
  for (let m = 0x80; first & m; m >>= 1) more++;
  if (more === 1 || more > 7) throw new Error("FLAC frame with a bad frame number");
  for (let i = 1; i < more; i++) if (r.read(8) >> 6 !== 2) throw new Error("FLAC frame with a bad frame number");
}

function readResidual(r, out, blockSize, order) {
  const method = r.read(2);
  if (method > 1) throw new Error("FLAC residual with a reserved coding method");
  const paramBits = method === 0 ? 4 : 5;
  const escape = method === 0 ? 15 : 31;
  const po = r.read(4);
  const per = blockSize >> po;
  if (per << po !== blockSize || per < order) throw new Error("FLAC residual with a bad partition order");
  let at = order;
  for (let p = 0; p < 1 << po; p++) {
    const n = p === 0 ? per - order : per;
    const k = r.read(paramBits);
    if (k === escape) {
      const bits = r.read(5);
      for (let i = 0; i < n; i++) out[at++] = r.signed(bits);
    } else {
      for (let i = 0; i < n; i++) {
        const u = r.unary() * 2 ** k + r.read(k);
        out[at++] = u % 2 === 0 ? u / 2 : -(u + 1) / 2;
      }
    }
  }
}

function readSubframe(r, blockSize, bps) {
  if (r.bit() !== 0) throw new Error("FLAC subframe with a bad padding bit");
  const type = r.read(6);
  let wasted = 0;
  if (r.bit()) wasted = r.unary() + 1;
  const b = bps - wasted;
  const x = new Array(blockSize);
  if (type === 0) x.fill(r.signed(b));
  else if (type === 1) for (let i = 0; i < blockSize; i++) x[i] = r.signed(b);
  else if ((type & 0x38) === 0x08 || type >= 0x20) {
    const lpc = type >= 0x20;
    const order = lpc ? (type & 0x1f) + 1 : type & 0x07;
    if (!lpc && order > 4) throw new Error("FLAC fixed subframe of a reserved order");
    if (order > blockSize) throw new Error("FLAC subframe order beyond its block");
    for (let i = 0; i < order; i++) x[i] = r.signed(b);
    let coefs = FIXED[order];
    let shift = 0;
    if (lpc) {
      const precision = r.read(4) + 1;
      if (precision === 16) throw new Error("FLAC LPC with an invalid precision");
      shift = r.signed(5);
      if (shift < 0) throw new Error("FLAC LPC with a negative shift");
      coefs = Array.from({ length: order }, () => r.signed(precision));
    }
    readResidual(r, x, blockSize, order);
    const div = 2 ** shift;
    for (let i = order; i < blockSize; i++) {
      let p = 0;
      for (let j = 0; j < order; j++) p += coefs[j] * x[i - 1 - j];
      x[i] += Math.floor(p / div);
    }
  } else throw new Error(`FLAC subframe of a reserved type ${type}`);
  if (wasted) for (let i = 0; i < blockSize; i++) x[i] *= 2 ** wasted;
  return x;
}

/** One frame at byte `at`: `{blocks: [channel samples…], next}`. */
function readFrame(buf, at, info) {
  const r = new BitReader(buf, at);
  if (r.read(14) !== 0x3ffe || r.bit() !== 0) throw new Error(`FLAC frame sync missing at byte ${at}`);
  r.bit(); // blocking strategy: the decoder counts samples, so either is read the same way
  const blockCode = r.read(4);
  const rateCode = r.read(4);
  const assign = r.read(4);
  const sizeCode = r.read(3);
  r.bit();
  if (blockCode === 0 || rateCode === 15 || assign > 10 || sizeCode === 3 || sizeCode === 7) throw new Error("FLAC frame header with a reserved value");
  skipCodedNumber(r);
  const blockSize = BLOCK(blockCode, r);
  if (rateCode === 12) r.read(8);
  else if (rateCode === 13 || rateCode === 14) r.read(16);
  const headerEnd = r.byte;
  if (r.read(8) !== crc8(buf, at, headerEnd)) throw new Error(`FLAC frame header CRC mismatch at byte ${at}`);
  const bps = sizeCode === 0 ? info.bps : SIZE[sizeCode];
  if (bps !== info.bps) throw new Error("FLAC frame with a sample size other than STREAMINFO's");
  const nch = assign <= 7 ? assign + 1 : 2;
  if (nch !== info.channels) throw new Error("FLAC frame with a channel count other than STREAMINFO's");
  const subs = [];
  for (let ch = 0; ch < nch; ch++) {
    const side = (assign === 8 && ch === 1) || (assign === 9 && ch === 0) || (assign === 10 && ch === 1);
    subs.push(readSubframe(r, blockSize, bps + (side ? 1 : 0)));
  }
  r.align();
  const end = r.byte;
  if (end + 2 > buf.length) throw new Error("FLAC frame cut short");
  if (buf.readUInt16BE(end) !== crc16(buf, at, end)) throw new Error(`FLAC frame CRC-16 mismatch at byte ${at}`);
  let blocks = subs;
  if (assign === 8) blocks = [subs[0], subs[0].map((v, i) => v - subs[1][i])];
  else if (assign === 9) blocks = [subs[0].map((v, i) => v + subs[1][i]), subs[1]];
  else if (assign === 10) {
    const [mid, side] = subs;
    const l = [];
    const rr = [];
    for (let i = 0; i < blockSize; i++) {
      const m = mid[i] * 2 + (side[i] & 1);
      l.push((m + side[i]) / 2);
      rr.push((m - side[i]) / 2);
    }
    blocks = [l, rr];
  }
  return { blocks, next: end + 2 };
}

/**
 * Decodes `buf` (a whole FLAC file) to interleaved little-endian PCM, as a WAV file holds it:
 * `{rate, channels, bits, frames, data}`; `bits` is a whole number of bytes (8-bit PCM is
 * unsigned, as WAV's is). Throws on anything it cannot check or does not read.
 */
export function decodeFlac(buf) {
  const { info, at: first } = readHeader(buf);
  const bytes = Math.ceil(info.bps / 8);
  const data = Buffer.alloc(info.total * info.channels * bytes);
  let at = first;
  let done = 0;
  let o = 0;
  while (done < info.total) {
    if (at >= buf.length) throw new Error(`FLAC cut short: ${done} of ${info.total} samples`);
    const { blocks, next } = readFrame(buf, at, info);
    const n = blocks[0].length;
    if (done + n > info.total) throw new Error("FLAC holds more samples than STREAMINFO says");
    for (let i = 0; i < n; i++) {
      for (let c = 0; c < info.channels; c++) {
        const v = blocks[c][i];
        if (bytes === 1) data[o] = v + 128;
        else data.writeIntLE(v, o, bytes);
        o += bytes;
      }
    }
    done += n;
    at = next;
  }
  // The MD5 is of the signed samples: WAV's 8-bit PCM is unsigned, so that one is shifted back.
  const signed = bytes === 1 ? Buffer.from(data.map((b) => b ^ 0x80)) : data;
  if (info.md5.some((b) => b !== 0) && !createHash("md5").update(signed).digest().equals(info.md5)) throw new Error("FLAC samples do not match STREAMINFO's MD5");
  return { rate: info.rate, channels: info.channels, bits: bytes * 8, frames: info.total, data };
}
