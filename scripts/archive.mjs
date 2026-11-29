// Archive helpers for the pinned downloads of sub-project 8C (`fetch-onnxruntime.mjs`,
// `speech-fixtures.mjs`): SHA-256 of a file, a commit-pinned download into a cache, and
// extraction of **listed members only** from a `.tar.gz` (streamed, so a 30 GB corpus archive
// never sits in memory) or a `.zip` (central directory). Nothing that is not listed is ever
// written. Every extractor fails closed: a listed member that is missing, not a regular file,
// listed twice, of the wrong SHA-256, or an archive cut short removes everything it wrote.
import { createHash } from "node:crypto";
import { closeSync, createReadStream, existsSync, mkdirSync, openSync, readFileSync, renameSync, rmSync, writeSync } from "node:fs";
import { dirname } from "node:path";
import { createGunzip, inflateRawSync } from "node:zlib";

/** Lower-case hex SHA-256 of a file, streamed. */
export function sha256File(file) {
  return new Promise((resolve, reject) => {
    const h = createHash("sha256");
    createReadStream(file)
      .on("data", (c) => h.update(c))
      .on("error", reject)
      .on("end", () => resolve(h.digest("hex")));
  });
}

export const sha256Hex = (buf) => createHash("sha256").update(buf).digest("hex");

/** A member name as both archive flavours write it: no leading `./`, `/` separators. */
export const memberName = (name) => name.replace(/\\/g, "/").replace(/^(\.\/)+/, "");

/** Throws unless `file` exists with SHA-256 `want`; a mismatching file is deleted, so the
 * next run downloads it again instead of trusting it. */
export async function verifyFile(file, want, label = file) {
  if (!existsSync(file)) throw new Error(`${label}: missing`);
  const got = await sha256File(file);
  if (got !== want) {
    rmSync(file, { force: true });
    throw new Error(`${label}: SHA-256 mismatch (expected ${want}, got ${got}); the file was deleted`);
  }
}

/** Opens `path` for writing as a new file: whatever is there (a stale file, or a symlink, which
 * is removed, never followed) goes first, and `wx` refuses anything that appears meanwhile. */
function openFresh(path) {
  rmSync(path, { force: true });
  return openSync(path, "wx");
}

/** Throws unless the URL a download ended at keeps `https:` when `asked` had it and, with
 * `hosts`, is on one of them. The message shows the final URL without userinfo or query. */
function checkFinal(asked, final, hosts, label) {
  let a, f;
  try {
    a = new URL(asked);
    f = new URL(final);
  } catch {
    throw new Error(`${label}: redirected to an unparsable URL`);
  }
  if ((a.protocol === "https:" && f.protocol !== "https:") || (hosts && !hosts.includes(f.hostname))) {
    throw new Error(`${label}: redirected to ${f.protocol}//${f.host}${f.pathname}, refused`);
  }
}

/** Streams `url` into a fresh `<dest>.part` through the named hashes (`["sha256", …]`), read
 * only up to the pinned `bytes` (a longer body is aborted there) and refused unless exactly that
 * long; or, with `maxBytes` instead, only up to that cap (a body of unpinned size whose contents
 * the caller verifies). Redirects are followed, but a body that ends on `http:` when `https:` was
 * asked, or (with `hosts`) on a host off that list, is refused before a byte is written. Returns
 * `{part, digests}`; the `.part` is removed on any failure. */
async function download(url, dest, algos, { fetchFn = fetch, label = url, bytes, maxBytes, hosts } = {}) {
  const exact = bytes !== undefined || maxBytes === undefined;
  if (exact && !(Number.isInteger(bytes) && bytes > 0)) throw new Error(`${label}: no pinned size (bytes)`);
  if (!exact && !(Number.isInteger(maxBytes) && maxBytes > 0)) throw new Error(`${label}: no size cap (maxBytes)`);
  const cap = exact ? bytes : maxBytes;
  mkdirSync(dirname(dest), { recursive: true });
  const part = `${dest}.part`;
  let fd;
  try {
    const res = await fetchFn(url, { redirect: "follow" });
    if (!res.ok || !res.body) throw new Error(`${label}: HTTP ${res.status}`);
    checkFinal(url, res.url || url, hosts, label);
    fd = openFresh(part);
    const hs = algos.map((a) => createHash(a));
    let got = 0;
    const reader = res.body.getReader();
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        got += value.length;
        if (got > cap) throw new Error(`${label}: the body is more than the ${exact ? "pinned" : "allowed"} ${cap} bytes`);
        for (const h of hs) h.update(value);
        writeSync(fd, value);
      }
    } finally {
      await reader.cancel().catch(() => {});
    }
    closeSync(fd);
    fd = undefined;
    if (exact && got !== bytes) throw new Error(`${label}: the body is ${got} bytes, the pin says ${bytes}`);
    return { part, digests: Object.fromEntries(algos.map((a, i) => [a, hs[i].digest("hex")])) };
  } catch (e) {
    if (fd !== undefined) closeSync(fd);
    rmSync(part, { force: true });
    throw e;
  }
}

/** Downloads `url` to `dest` unless a file with SHA-256 `sha256` is already there, then
 * verifies it. The body goes to `<dest>.part` first and is renamed only after it verifies; it
 * is read only up to the pinned `bytes` (a longer body is aborted there), must be exactly that
 * long, and the `.part` is removed on any failure. */
export async function fetchPinned(url, dest, sha256, { fetchFn = fetch, label = url, bytes, hosts } = {}) {
  if (!(Number.isInteger(bytes) && bytes > 0)) throw new Error(`${label}: no pinned size (bytes)`);
  if (existsSync(dest)) {
    await verifyFile(dest, sha256, label);
    return dest;
  }
  const { part, digests } = await download(url, dest, ["sha256"], { fetchFn, label, bytes, hosts });
  if (digests.sha256 !== sha256) {
    rmSync(part, { force: true });
    throw new Error(`${label}: SHA-256 mismatch (expected ${sha256}, got ${digests.sha256})`);
  }
  renameSync(part, dest);
  return dest;
}

/** Downloads `url` to `dest` (unless it is there), read only up to `maxBytes`: for a file whose
 * own hash is not pinned but whose **members** are, each checked by the extractor (NuGet's
 * package of ONNX Runtime, #228). Nothing in it may be used before that check. `hosts`: the
 * only hosts the download may end on. */
export async function fetchBounded(url, dest, { fetchFn = fetch, label = url, maxBytes, hosts } = {}) {
  if (!(Number.isInteger(maxBytes) && maxBytes > 0)) throw new Error(`${label}: no size cap (maxBytes)`);
  if (existsSync(dest)) return dest;
  const { part } = await download(url, dest, [], { fetchFn, label, maxBytes, hosts });
  renameSync(part, dest);
  return dest;
}

/** The first fetch of an archive its publisher pins by MD5 only: downloads `url` (exactly
 * `bytes` long) and refuses it unless its MD5 is `md5`; then renames it to `destOf(sha256)` and
 * returns the SHA-256, which the caller records so every later fetch is SHA-256-pinned. */
export async function fetchByMd5(url, destOf, md5, { fetchFn = fetch, label = url, bytes, tmp } = {}) {
  if (!/^[0-9a-f]{32}$/.test(md5 ?? "")) throw new Error(`${label}: no published MD5`);
  const { part, digests } = await download(url, tmp, ["sha256", "md5"], { fetchFn, label, bytes });
  if (digests.md5 !== md5) {
    rmSync(part, { force: true });
    throw new Error(`${label}: MD5 mismatch (published ${md5}, got ${digests.md5})`);
  }
  const dest = destOf(digests.sha256);
  mkdirSync(dirname(dest), { recursive: true });
  renameSync(part, dest);
  return digests.sha256;
}

/** `want` as a checked map: member name → `{dest, sha256?, bytes?, onEnd?}` (`bytes`: the pinned
 * size, never unpacked past; `onEnd`: called, in a `.tar.gz`, once the member is written, and may
 * throw to stop the extraction). */
function wantMap(want) {
  const out = new Map();
  const dests = new Set();
  for (const [member, spec] of want instanceof Map ? want : Object.entries(want)) {
    const name = memberName(member);
    const s = typeof spec === "string" ? { dest: spec } : spec;
    if (out.has(name)) throw new Error(`member listed twice: ${name}`);
    if (dests.has(s.dest)) throw new Error(`two members write ${s.dest}`);
    dests.add(s.dest);
    out.set(name, s);
  }
  return out;
}

/** Writes `chunks` of one member through a hash; returns the hex digest. */
class Sink {
  constructor(dest) {
    mkdirSync(dirname(dest), { recursive: true });
    this.dest = dest;
    this.fd = openFresh(dest);
    this.hash = createHash("sha256");
  }
  write(buf) {
    this.hash.update(buf);
    writeSync(this.fd, buf);
  }
  close() {
    closeSync(this.fd);
    return this.hash.digest("hex");
  }
}

function finish(map, done, written) {
  const missing = [...map.keys()].filter((m) => !done.has(m));
  if (missing.length) throw new Error(`listed members missing from the archive: ${missing.join(", ")}`);
  return written;
}

function checkHash(name, spec, got) {
  if (spec.sha256 && got !== spec.sha256) throw new Error(`${name}: SHA-256 mismatch (expected ${spec.sha256}, got ${got})`);
}

const octal = (b) => {
  if (b[0] & 0x80) return Number(b.readBigUInt64BE(b.length - 8) & 0x7fffffffffffffffn);
  return parseInt(b.toString("latin1").replace(/\0.*$/, "").trim() || "0", 8);
};
const cstr = (b) => b.toString("utf8").replace(/\0.*$/s, "");

function paxPath(body) {
  let rest = body;
  while (rest.length) {
    const sp = rest.indexOf(0x20);
    const len = Number(rest.subarray(0, sp).toString());
    if (!(len > 0)) return undefined;
    const rec = rest.subarray(sp + 1, len - 1).toString("utf8");
    if (rec.startsWith("path=")) return rec.slice(5);
    rest = rest.subarray(len);
  }
  return undefined;
}

/** Streams `stream` (a `.tar.gz` byte stream) and writes only the listed members. Returns
 * `[{member, dest, sha256, bytes}]`. Stops reading once every listed member is written. */
export async function extractTarGz(stream, want) {
  const map = wantMap(want);
  const done = new Set();
  const written = [];
  let state = "header";
  let hdr = Buffer.alloc(0);
  let remaining = 0;
  let pad = 0;
  let cur; // { name, spec, sink, bytes } of a listed member being written
  let special; // { type, chunks } of a pax or GNU long-name record
  let override; // path from the preceding pax or long-name record
  let ended = false;
  const endBody = () => {
    if (cur) {
      const got = cur.sink.close();
      checkHash(cur.name, cur.spec, got);
      cur.spec.onEnd?.();
      written.push({ member: cur.name, dest: cur.spec.dest, sha256: got, bytes: cur.bytes });
      done.add(cur.name);
      cur = undefined;
    }
    if (special) {
      const body = Buffer.concat(special.chunks);
      override = special.type === "x" ? paxPath(body) : cstr(body);
      special = undefined;
    }
    state = pad ? "pad" : "header";
  };
  const gunzip = createGunzip();
  try {
    outer: for await (const chunk of stream.pipe(gunzip)) {
      let buf = chunk;
      while (buf.length) {
        if (ended || done.size === map.size) break outer;
        if (state === "header") {
          const take = buf.subarray(0, 512 - hdr.length);
          hdr = Buffer.concat([hdr, take]);
          buf = buf.subarray(take.length);
          if (hdr.length < 512) continue;
          const h = hdr;
          hdr = Buffer.alloc(0);
          if (h.every((b) => b === 0)) {
            ended = true;
            continue;
          }
          const type = String.fromCharCode(h[156] || 0x30);
          const size = octal(h.subarray(124, 136));
          remaining = size;
          pad = (512 - (size % 512)) % 512;
          if (type === "x" || type === "L") {
            special = { type, chunks: [] };
          } else {
            const prefix = cstr(h.subarray(345, 500));
            const raw = override ?? (prefix ? `${prefix}/${cstr(h.subarray(0, 100))}` : cstr(h.subarray(0, 100)));
            override = undefined;
            const name = memberName(raw);
            const spec = map.get(name);
            if (spec && type !== "g") {
              if (done.has(name)) throw new Error(`${name} appears twice in the archive`);
              if (type !== "0" && type !== "\0") throw new Error(`${name} is not a regular file in the archive (type ${type})`);
              cur = { name, spec, sink: new Sink(spec.dest), bytes: 0 };
            }
          }
          if (remaining === 0) endBody();
          else state = "body";
        } else if (state === "body") {
          const take = buf.subarray(0, remaining);
          buf = buf.subarray(take.length);
          remaining -= take.length;
          if (cur) {
            if (cur.spec.bytes !== undefined && cur.bytes + take.length > cur.spec.bytes) throw new Error(`${cur.name}: more than the pinned ${cur.spec.bytes} bytes`);
            cur.sink.write(take);
            cur.bytes += take.length;
          } else if (special) special.chunks.push(Buffer.from(take));
          if (remaining === 0) endBody();
        } else {
          const take = Math.min(pad, buf.length);
          buf = buf.subarray(take);
          pad -= take;
          if (pad === 0) state = "header";
        }
      }
    }
    if (cur || special || state !== "header" || hdr.length) {
      if (done.size !== map.size) throw new Error("the archive is cut short");
    }
    return finish(map, done, written);
  } catch (e) {
    if (cur) {
      try {
        cur.sink.close();
      } catch {}
    }
    for (const s of map.values()) rmSync(s.dest, { force: true });
    throw e;
  } finally {
    gunzip.destroy();
    stream.destroy?.();
  }
}

/** An entry name that points outside the archive: absolute, a drive letter, or a `..` segment
 * (either separator). */
const unsafeName = (raw) => {
  const n = raw.replace(/\\/g, "/");
  return n.startsWith("/") || /^[A-Za-z]:/.test(n) || n.split("/").includes("..");
};

/** Extracts the listed members of the `.zip` at `file` (stored or deflated entries, read
 * through the central directory). Returns `[{member, dest, sha256, bytes}]`. With
 * `refuseUnsafe`, an archive naming any entry outside itself (listed or not) is refused whole:
 * for an archive whose own hash is not pinned (#228). Unlisted entries are never inflated. */
export function extractZip(file, want, { refuseUnsafe = false } = {}) {
  const map = wantMap(want);
  const z = readFileSync(file);
  const written = [];
  const done = new Set();
  try {
    let eocd = -1;
    for (let i = z.length - 22; i >= Math.max(0, z.length - 65557); i--) {
      if (z.readUInt32LE(i) === 0x06054b50) {
        eocd = i;
        break;
      }
    }
    if (eocd < 0) throw new Error(`${file} is not a zip archive (no end of central directory)`);
    const count = z.readUInt16LE(eocd + 10);
    const cd = z.readUInt32LE(eocd + 16);
    // Every name is checked before anything is written.
    for (let n = 0, q = cd; refuseUnsafe && n < count; n++) {
      if (q + 46 > z.length || z.readUInt32LE(q) !== 0x02014b50) throw new Error(`${file}: bad central directory entry`);
      const nlen = z.readUInt16LE(q + 28);
      const raw = z.subarray(q + 46, q + 46 + nlen).toString("utf8");
      if (unsafeName(raw)) throw new Error(`${file}: unsafe entry name ${JSON.stringify(raw)}`);
      q += 46 + nlen + z.readUInt16LE(q + 30) + z.readUInt16LE(q + 32);
    }
    let p = cd;
    for (let n = 0; n < count; n++) {
      if (z.readUInt32LE(p) !== 0x02014b50) throw new Error(`${file}: bad central directory entry`);
      const method = z.readUInt16LE(p + 10);
      const csize = z.readUInt32LE(p + 20);
      const usize = z.readUInt32LE(p + 24);
      const nlen = z.readUInt16LE(p + 28);
      const elen = z.readUInt16LE(p + 30);
      const clen = z.readUInt16LE(p + 32);
      const attrs = z.readUInt32LE(p + 38);
      const local = z.readUInt32LE(p + 42);
      const name = memberName(z.subarray(p + 46, p + 46 + nlen).toString("utf8"));
      p += 46 + nlen + elen + clen;
      const spec = map.get(name);
      if (!spec) continue;
      if (done.has(name)) throw new Error(`${name} appears twice in the archive`);
      // Unix mode in the high 16 bits: a symlink (0o120000) is refused, as in a tar.
      if (((attrs >>> 16) & 0o170000) === 0o120000 || name.endsWith("/")) throw new Error(`${name} is not a regular file in the archive`);
      if (csize === 0xffffffff || usize === 0xffffffff) throw new Error(`${name}: zip64 entries are not supported`);
      if (z.readUInt32LE(local) !== 0x04034b50) throw new Error(`${name}: bad local header`);
      const start = local + 30 + z.readUInt16LE(local + 26) + z.readUInt16LE(local + 28);
      const data = z.subarray(start, start + csize);
      if (data.length !== csize) throw new Error("the archive is cut short");
      // Never inflated past the pinned size (or, unpinned, the size the entry declares).
      const cap = spec.bytes ?? usize;
      if (spec.bytes !== undefined && usize > spec.bytes) throw new Error(`${name}: more than the pinned ${spec.bytes} bytes`);
      let body = null;
      if (method === 0) body = data;
      else if (method === 8) {
        try {
          body = inflateRawSync(data, { maxOutputLength: Math.max(1, cap) });
        } catch (e) {
          if (e.code === "ERR_BUFFER_TOO_LARGE" || e instanceof RangeError) throw new Error(`${name}: more than ${spec.bytes !== undefined ? "the pinned" : "its declared"} ${cap} bytes`);
          throw e;
        }
      }
      if (!body) throw new Error(`${name}: unsupported compression method ${method}`);
      if (body.length !== usize) throw new Error(`${name}: size mismatch`);
      const got = sha256Hex(body);
      checkHash(name, spec, got);
      const sink = new Sink(spec.dest);
      sink.write(body);
      sink.close();
      written.push({ member: name, dest: spec.dest, sha256: got, bytes: body.length });
      done.add(name);
    }
    return finish(map, done, written);
  } catch (e) {
    for (const s of map.values()) rmSync(s.dest, { force: true });
    throw e;
  }
}

/** Streams `stream` (a `.tar.gz`) and calls `want(name, size)` for each regular member; it
 * returns how many leading bytes of the body it wants (0 for none, `Infinity` for all), which
 * `got(name, body)` then receives. For listing a corpus (transcripts, audio headers) without
 * writing anything. Links and other entries are skipped; `want` returning a negative number stops
 * the scan there (the rest of the archive is not read). */
export async function scanTarGz(stream, want, got) {
  let state = "header";
  let hdr = Buffer.alloc(0);
  let remaining = 0;
  let pad = 0;
  let cur; // { name, keep, chunks, have } of a member being read
  let special;
  let override;
  let finished = false; // the end blocks were read, or `want` stopped the scan
  const endBody = () => {
    if (cur) got(cur.name, Buffer.concat(cur.chunks));
    if (special) {
      const body = Buffer.concat(special.chunks);
      override = special.type === "x" ? paxPath(body) : cstr(body);
    }
    cur = special = undefined;
    state = pad ? "pad" : "header";
  };
  const gunzip = createGunzip();
  try {
    outer: for await (const chunk of stream.pipe(gunzip)) {
      let buf = chunk;
      while (buf.length) {
        if (state === "header") {
          const take = buf.subarray(0, 512 - hdr.length);
          hdr = Buffer.concat([hdr, take]);
          buf = buf.subarray(take.length);
          if (hdr.length < 512) continue;
          const h = hdr;
          hdr = Buffer.alloc(0);
          if (h.every((b) => b === 0)) {
            finished = true;
            break outer;
          }
          const type = String.fromCharCode(h[156] || 0x30);
          remaining = octal(h.subarray(124, 136));
          pad = (512 - (remaining % 512)) % 512;
          if (type === "x" || type === "L") special = { type, chunks: [] };
          else {
            const prefix = cstr(h.subarray(345, 500));
            const raw = override ?? (prefix ? `${prefix}/${cstr(h.subarray(0, 100))}` : cstr(h.subarray(0, 100)));
            override = undefined;
            if (type === "0" || type === "\0") {
              const name = memberName(raw);
              const keep = want(name, remaining);
              if (keep < 0) {
                finished = true;
                break outer;
              }
              if (keep > 0) cur = { name, keep, chunks: [], have: 0 };
            }
          }
          if (remaining === 0) endBody();
          else state = "body";
        } else if (state === "body") {
          const take = buf.subarray(0, remaining);
          buf = buf.subarray(take.length);
          remaining -= take.length;
          if (cur && cur.have < cur.keep) {
            const part = take.subarray(0, Math.min(take.length, cur.keep - cur.have));
            cur.chunks.push(Buffer.from(part));
            cur.have += part.length;
          } else if (special) special.chunks.push(Buffer.from(take));
          if (remaining === 0) endBody();
        } else {
          const take = Math.min(pad, buf.length);
          buf = buf.subarray(take);
          pad -= take;
          if (pad === 0) state = "header";
        }
      }
    }
    if (!finished) throw new Error("the archive is cut short");
  } finally {
    gunzip.destroy();
    stream.destroy?.();
  }
}
