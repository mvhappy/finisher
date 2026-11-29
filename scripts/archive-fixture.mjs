// Test fixtures for `archive.mjs` and its callers: tiny `.tar.gz` and `.zip` archives built in
// memory, so the extraction tests never download anything.
import { createHash } from "node:crypto";
import { deflateRawSync, gzipSync, crc32 } from "node:zlib";

export const sha = (data) => createHash("sha256").update(data).digest("hex");

function tarHeader(name, size, type) {
  const h = Buffer.alloc(512);
  h.write(name, 0, 100, "utf8");
  h.write("0000644\0", 100);
  h.write("0000000\0", 108);
  h.write("0000000\0", 116);
  h.write(size.toString(8).padStart(11, "0") + "\0", 124);
  h.write("00000000000\0", 136);
  h.write(type, 156);
  h.write("ustar\0", 257);
  h.write("00", 263);
  h.fill(0x20, 148, 156);
  let sum = 0;
  for (const b of h) sum += b;
  h.write(sum.toString(8).padStart(6, "0") + "\0 ", 148);
  return h;
}

/** A gzipped tar of `entries` (`{name, data?, type?}`; type `2` is a symlink). Names longer
 * than 100 bytes get a pax `path` record first. */
export function tarGz(entries) {
  const parts = [];
  for (const e of entries) {
    const data = Buffer.from(e.data ?? "");
    if (Buffer.byteLength(e.name) > 100) {
      const rec = ` path=${e.name}\n`;
      let len = rec.length + 2;
      while (`${len}${rec}`.length !== len) len++;
      const body = Buffer.from(`${len}${rec}`);
      parts.push(tarHeader("PaxHeader", body.length, "x"), body, Buffer.alloc((512 - (body.length % 512)) % 512));
    }
    const type = e.type ?? "0";
    parts.push(tarHeader(e.name.slice(0, 100), type === "0" ? data.length : 0, type));
    if (type === "0") parts.push(data, Buffer.alloc((512 - (data.length % 512)) % 512));
  }
  parts.push(Buffer.alloc(1024));
  return gzipSync(Buffer.concat(parts));
}

/** A zip of `entries` (`{name, data}`), deflated. */
export function zip(entries) {
  const locals = [];
  const central = [];
  let offset = 0;
  for (const e of entries) {
    const data = Buffer.from(e.data ?? "");
    // `comp`: the entry's compressed bytes as given (e.g. corrupt ones), instead of `data` deflated.
    const comp = e.comp ?? deflateRawSync(data);
    // `size`: the uncompressed size the headers declare (a lie, for a deflate bomb), else the data's.
    const size = e.size ?? data.length;
    const name = Buffer.from(e.name);
    const crc = crc32(data);
    const l = Buffer.alloc(30);
    l.writeUInt32LE(0x04034b50, 0);
    l.writeUInt16LE(20, 4);
    l.writeUInt16LE(8, 8);
    l.writeUInt32LE(crc, 14);
    l.writeUInt32LE(comp.length, 18);
    l.writeUInt32LE(size, 22);
    l.writeUInt16LE(name.length, 26);
    locals.push(l, name, comp);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0);
    c.writeUInt16LE(20, 4);
    c.writeUInt16LE(20, 6);
    c.writeUInt16LE(8, 10);
    c.writeUInt32LE(crc, 16);
    c.writeUInt32LE(comp.length, 20);
    c.writeUInt32LE(size, 24);
    c.writeUInt16LE(name.length, 28);
    c.writeUInt32LE(offset, 42);
    central.push(c, name);
    offset += 30 + name.length + comp.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cd, end]);
}
