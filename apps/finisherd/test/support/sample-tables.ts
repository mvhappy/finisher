// MP4s whose sample tables are large and whose bytes are few (MEDIAIO-2, as fin-probe's
// `fixtures::write_sample_table_mp4`): a few bytes of `stts`, `stsc` and `stsz` declare `n`
// one-byte samples on a video and an audio track, over one `mdat` of `n` zero bytes.
import { closeSync, openSync, writeSync } from "node:fs";

const u32 = (...v: number[]): Buffer => Buffer.concat(v.map((x) => { const b = Buffer.alloc(4); b.writeUInt32BE(x >>> 0); return b; }));
const box = (kind: string, ...body: Buffer[]): Buffer => { const b = Buffer.concat(body); return Buffer.concat([u32(b.length + 8), Buffer.from(kind, "latin1"), b]); };
const full = (kind: string, flags: number, ...body: Buffer[]): Buffer => box(kind, u32(flags), ...body);
const MATRIX = u32(0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000);

function trak(id: number, video: boolean, n: number, mdat: number): Buffer {
  const tkhd = Buffer.concat([u32(0, 0, id, 0, 0, 0, 0), Buffer.alloc(8), MATRIX, u32(320 << 16, 180 << 16)]);
  const mdhd = Buffer.concat([u32(0, 0, 1000, 0), Buffer.from([0x55, 0xc4, 0, 0])]);
  const hdlr = Buffer.concat([u32(0), Buffer.from(video ? "vide" : "soun", "latin1"), Buffer.alloc(13)]);
  let entry: Buffer;
  if (video) {
    const e = Buffer.alloc(78);
    e[7] = 1;
    e.writeUInt16BE(320, 24);
    e.writeUInt16BE(180, 26);
    entry = box("mp4v", e);
  } else {
    const e = Buffer.alloc(28);
    e[7] = 1;
    e.writeUInt16BE(2, 16);
    e.writeUInt16BE(16, 18);
    e.writeUInt32BE((48_000 << 16) >>> 0, 24);
    entry = box("mp4a", e);
  }
  const stbl = box(
    "stbl",
    full("stsd", 0, u32(1), entry),
    full("stts", 0, u32(1, n, 1)),
    full("stsc", 0, u32(1, 1, n, 1)),
    full("stsz", 0, u32(1, n)),
    full("stco", 0, u32(1, mdat)),
  );
  return box("trak", full("tkhd", 3, tkhd), box("mdia", full("mdhd", 0, mdhd), full("hdlr", 0, hdlr), box("minf", stbl)));
}

/** Writes the file at `path` (about `n` bytes; its tables expand to `2n` samples). */
export function writeSampleTableMp4(path: string, n: number): void {
  const ftyp = box("ftyp", Buffer.from("isom\0\0\0\0isom", "latin1"));
  const mvhd = full("mvhd", 0, u32(0, 0, 1000, 0, 0x10000), Buffer.from([1, 0]), Buffer.alloc(10), MATRIX, Buffer.alloc(24), u32(3));
  const moov = (at: number) => box("moov", mvhd, trak(1, true, n, at), trak(2, false, n, at));
  const at = ftyp.length + moov(0).length + 8;
  const fd = openSync(path, "w");
  try {
    for (const b of [ftyp, moov(at), u32(n + 8), Buffer.from("mdat", "latin1")]) writeSync(fd, b);
    const zeros = Buffer.alloc(1 << 20);
    for (let left = n; left > 0; left -= zeros.length) writeSync(fd, zeros, 0, Math.min(left, zeros.length));
  } finally {
    closeSync(fd);
  }
}
