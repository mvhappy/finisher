// Test fixtures for `flac.mjs` and the fixture recipes: FLAC and Ogg Opus files built in
// memory, so no media is committed and no test downloads anything.
import { createHash } from "node:crypto";

// A small FLAC writer: STREAMINFO, then frames whose
// subframes are written in the form each test names, with CRC-8, CRC-16 and the MD5 the
// decoder checks. The decoder is the code under test; this writer follows the format
// (https://xiph.org/flac/format.html) directly.

class Bits {
  constructor() {
    this.bytes = [];
    this.acc = 0;
    this.n = 0;
  }
  put(v, width) {
    for (let i = width - 1; i >= 0; i--) {
      this.acc = (this.acc << 1) | (Math.floor(v / 2 ** i) & 1);
      if (++this.n === 8) {
        this.bytes.push(this.acc);
        this.acc = 0;
        this.n = 0;
      }
    }
  }
  signed(v, width) {
    this.put(v < 0 ? v + 2 ** width : v, width);
  }
  unary(q) {
    for (let i = 0; i < q; i++) this.put(0, 1);
    this.put(1, 1);
  }
  align() {
    while (this.n) this.put(0, 1);
  }
}

const crc8 = (bytes) => {
  let c = 0;
  for (const b of bytes) {
    c ^= b;
    for (let i = 0; i < 8; i++) c = c & 0x80 ? ((c << 1) ^ 0x07) & 0xff : (c << 1) & 0xff;
  }
  return c;
};
const crc16 = (bytes) => {
  let c = 0;
  for (const b of bytes) {
    c ^= b << 8;
    for (let i = 0; i < 8; i++) c = c & 0x8000 ? ((c << 1) ^ 0x8005) & 0xffff : (c << 1) & 0xffff;
  }
  return c;
};

const FIXED = [[], [1], [2, -1], [3, -3, 1], [4, -6, 4, -1]];

/** One residual block: rice, partition order `po`, parameter `k` (15 = escape with 16 raw bits). */
function residual(w, res, blockSize, order, po, k) {
  w.put(0, 2);
  w.put(po, 4);
  const per = blockSize >> po;
  let at = 0;
  for (let p = 0; p < 1 << po; p++) {
    const n = p === 0 ? per - order : per;
    w.put(k, 4);
    if (k === 15) w.put(16, 5);
    for (let i = 0; i < n; i++) {
      const v = res[at++];
      if (k === 15) w.signed(v, 16);
      else {
        const u = v >= 0 ? v * 2 : -v * 2 - 1;
        w.unary(Math.floor(u / 2 ** k));
        w.put(u % 2 ** k, k);
      }
    }
  }
}

/** One subframe of `s` (one channel's samples, `bps` bits) in form `f`. */
function subframe(w, s, bps, f) {
  const wasted = f.wasted ?? 0;
  w.put(0, 1);
  const kind = f.kind;
  const typeBits = kind === "constant" ? 0 : kind === "verbatim" ? 1 : kind === "fixed" ? 8 | f.order : 32 | (f.coefs.length - 1);
  w.put(typeBits, 6);
  if (wasted) {
    w.put(1, 1);
    w.unary(wasted - 1);
  } else w.put(0, 1);
  const x = s.map((v) => v / 2 ** wasted);
  const b = bps - wasted;
  if (kind === "constant") return w.signed(x[0], b);
  if (kind === "verbatim") return x.forEach((v) => w.signed(v, b));
  const coefs = kind === "fixed" ? FIXED[f.order] : f.coefs;
  const order = coefs.length;
  for (let i = 0; i < order; i++) w.signed(x[i], b);
  const shift = kind === "fixed" ? 0 : f.shift;
  if (kind === "lpc") {
    w.put(f.precision - 1, 4);
    w.signed(shift, 5);
    for (const c of coefs) w.signed(c, f.precision);
  }
  const res = [];
  for (let i = order; i < x.length; i++) {
    let p = 0;
    for (let j = 0; j < order; j++) p += coefs[j] * x[i - 1 - j];
    res.push(x[i] - Math.floor(p / 2 ** shift));
  }
  residual(w, res, x.length, order, f.po ?? 0, f.k ?? 4);
}

/** A FLAC file of `channels` (arrays of samples) at `rate`, `bps`, cut in blocks of `blockSize`. */
export function flac({ channels, rate = 16000, bps = 16, blockSize = 256, form = () => ({ kind: "fixed", order: 2 }), assign = 0, md5 = true }) {
  const total = channels[0].length;
  const head = new Bits();
  head.put(0, 1); // not last
  head.put(0, 7);
  head.put(34, 24);
  head.put(blockSize, 16);
  head.put(blockSize, 16);
  head.put(0, 24);
  head.put(0, 24);
  head.put(rate, 20);
  head.put(channels.length - 1, 3);
  head.put(bps - 1, 5);
  head.put(total, 36);
  const pcm = Buffer.alloc(total * channels.length * Math.ceil(bps / 8));
  let o = 0;
  for (let i = 0; i < total; i++) for (const c of channels) o = bps <= 8 ? pcm.writeInt8(c[i], o) : bps <= 16 ? pcm.writeInt16LE(c[i], o) : pcm.writeIntLE(c[i], o, 3);
  const digest = md5 ? createHash("md5").update(pcm).digest() : Buffer.alloc(16);
  for (const b of digest) head.put(b, 8);
  // A last, empty PADDING block.
  head.put(1, 1);
  head.put(1, 7);
  head.put(4, 24);
  head.put(0, 32);
  const frames = [];
  for (let start = 0, n = 0; start < total; start += blockSize, n++) {
    const len = Math.min(blockSize, total - start);
    const w = new Bits();
    w.put(0x3ffe, 14);
    w.put(0, 1);
    w.put(0, 1); // fixed block size
    w.put(len === blockSize && blockSize === 256 ? 8 : 7, 4);
    w.put(0, 4); // rate from STREAMINFO
    w.put(assign || channels.length - 1, 4);
    w.put(bps === 16 ? 4 : bps === 8 ? 1 : bps === 24 ? 6 : 0, 3);
    w.put(0, 1);
    w.put(n, 8); // frame number < 128, one UTF-8 byte
    if (!(len === blockSize && blockSize === 256)) w.put(len - 1, 16);
    w.put(crc8(w.bytes), 8);
    const blk = channels.map((c) => c.slice(start, start + len));
    let subs = blk;
    if (assign === 8) subs = [blk[0], blk[0].map((v, i) => v - blk[1][i])];
    if (assign === 9) subs = [blk[0].map((v, i) => v - blk[1][i]), blk[1]];
    if (assign === 10) subs = [blk[0].map((v, i) => (v + blk[1][i]) >> 1), blk[0].map((v, i) => v - blk[1][i])];
    subs.forEach((s, ch) => {
      const side = (assign === 8 && ch === 1) || (assign === 9 && ch === 0) || (assign === 10 && ch === 1);
      subframe(w, s, bps + (side ? 1 : 0), form(n, ch, s));
    });
    w.align();
    w.put(crc16(w.bytes), 16);
    frames.push(Buffer.from(w.bytes));
  }
  return { file: Buffer.concat([Buffer.from("fLaC"), Buffer.from(head.bytes), ...frames]), pcm };
}


const OGG_CRC = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i << 24;
  for (let k = 0; k < 8; k++) c = c & 0x80000000 ? (c << 1) ^ 0x04c11db7 : c << 1;
  OGG_CRC[i] = c >>> 0;
}

/** One Ogg page holding `packet` whole (it must be under 255 × 255 bytes). */
export function oggPage(packet, { granule, seq, flags = 0, serial = 7 }) {
  const lacing = [];
  for (let left = packet.length; ; left -= 255) {
    lacing.push(Math.min(255, left));
    if (left < 255) break;
  }
  const h = Buffer.alloc(27 + lacing.length);
  h.write("OggS", 0, "latin1");
  h[5] = flags;
  h.writeBigInt64LE(BigInt(granule), 6);
  h.writeUInt32LE(serial, 14);
  h.writeUInt32LE(seq, 18);
  h[26] = lacing.length;
  lacing.forEach((l, i) => (h[27 + i] = l));
  const page = Buffer.concat([h, packet]);
  let c = 0;
  for (const b of page) c = ((c << 8) ^ OGG_CRC[((c >>> 24) ^ b) & 0xff]) >>> 0;
  page.writeUInt32LE(c, 22);
  return page;
}

/** An Ogg Opus file's pages (OpusHead with `preSkip`, OpusTags, one audio page ending at
 * `samples` + `preSkip` at 48 kHz). The audio packet is not real Opus: only the pages are read. */
export function oggOpus({ samples, preSkip = 312 }) {
  const head = Buffer.alloc(19);
  head.write("OpusHead", 0, "latin1");
  head[8] = 1;
  head[9] = 1;
  head.writeUInt16LE(preSkip, 10);
  head.writeUInt32LE(48000, 12);
  const tags = Buffer.concat([Buffer.from("OpusTags", "latin1"), Buffer.alloc(8)]);
  return Buffer.concat([
    oggPage(head, { granule: 0, seq: 0, flags: 2 }),
    oggPage(tags, { granule: 0, seq: 1 }),
    oggPage(Buffer.alloc(40, 0xfc), { granule: samples + preSkip, seq: 2, flags: 4 }),
  ]);
}
