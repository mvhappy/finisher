// BLAKE3 (hash mode, 32-byte output) in plain TypeScript, for an analyzer artifact's
// `contentBlake3` (plan 8C Task 26): Node's `crypto` has no BLAKE3 and a plugin bundle imports
// only `node:` builtins. Held to the Rust `blake3` crate the SDKs share by
// `test/blake3.test.ts`'s vectors (every tree boundary up to 1 MiB).

const IV = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
const PERMUTE = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const CHUNK_START = 1;
const CHUNK_END = 2;
const PARENT = 4;
const ROOT = 8;
const BLOCK = 64;
const CHUNK = 1024;

const rotr = (v: number, n: number): number => (v >>> n) | (v << (32 - n));

function g(s: Uint32Array, a: number, b: number, c: number, d: number, x: number, y: number): void {
  s[a] = s[a]! + s[b]! + x;
  s[d] = rotr(s[d]! ^ s[a]!, 16);
  s[c] = s[c]! + s[d]!;
  s[b] = rotr(s[b]! ^ s[c]!, 12);
  s[a] = s[a]! + s[b]! + y;
  s[d] = rotr(s[d]! ^ s[a]!, 8);
  s[c] = s[c]! + s[d]!;
  s[b] = rotr(s[b]! ^ s[c]!, 7);
}

/** The compression function: all 16 words of its output. */
function compress(cv: Uint32Array, block: Uint32Array, counter: number, len: number, flags: number): Uint32Array {
  const s = new Uint32Array(16);
  s.set(cv.subarray(0, 8), 0);
  s.set(IV.subarray(0, 4), 8);
  s[12] = counter >>> 0;
  s[13] = Math.floor(counter / 0x1_0000_0000) >>> 0;
  s[14] = len;
  s[15] = flags;
  let m = block.slice();
  let t = new Uint32Array(16);
  for (let r = 0; r < 7; r++) {
    g(s, 0, 4, 8, 12, m[0]!, m[1]!);
    g(s, 1, 5, 9, 13, m[2]!, m[3]!);
    g(s, 2, 6, 10, 14, m[4]!, m[5]!);
    g(s, 3, 7, 11, 15, m[6]!, m[7]!);
    g(s, 0, 5, 10, 15, m[8]!, m[9]!);
    g(s, 1, 6, 11, 12, m[10]!, m[11]!);
    g(s, 2, 7, 8, 13, m[12]!, m[13]!);
    g(s, 3, 4, 9, 14, m[14]!, m[15]!);
    for (let i = 0; i < 16; i++) t[i] = m[PERMUTE[i]!]!;
    [m, t] = [t, m];
  }
  for (let i = 0; i < 8; i++) {
    s[i] = s[i]! ^ s[i + 8]!;
    s[i + 8] = s[i + 8]! ^ cv[i]!;
  }
  return s;
}

/** The block of `len` (≤ 64) bytes at `off` as 16 little-endian words, zero-padded. */
function words(data: Uint8Array, off: number, len: number): Uint32Array {
  const w = new Uint32Array(16);
  for (let i = 0; i < len; i++) w[i >> 2] = w[i >> 2]! | (data[off + i]! << (8 * (i & 3)));
  return w;
}

/** A compression not yet run: a chunk's last block or a parent, whose flags may still gain `ROOT`. */
interface Output {
  readonly cv: Uint32Array;
  readonly block: Uint32Array;
  readonly counter: number;
  readonly len: number;
  readonly flags: number;
}

const chainingValue = (o: Output): Uint32Array => compress(o.cv, o.block, o.counter, o.len, o.flags).subarray(0, 8);

/** Chunk `index` (`data[start, end)`, at most 1024 bytes): every block but the last compressed. */
function chunkOutput(data: Uint8Array, start: number, end: number, index: number): Output {
  const blocks = Math.max(1, Math.ceil((end - start) / BLOCK));
  let cv: Uint32Array = IV;
  for (let b = 0; b < blocks - 1; b++) cv = compress(cv, words(data, start + b * BLOCK, BLOCK), index, BLOCK, b === 0 ? CHUNK_START : 0).subarray(0, 8);
  const last = start + (blocks - 1) * BLOCK;
  return { cv, block: words(data, last, end - last), counter: index, len: end - last, flags: (blocks === 1 ? CHUNK_START : 0) | CHUNK_END };
}

function parent(left: Uint32Array, right: Uint32Array): Output {
  const block = new Uint32Array(16);
  block.set(left, 0);
  block.set(right, 8);
  return { cv: IV, block, counter: 0, len: BLOCK, flags: PARENT };
}

/** BLAKE3 of `data`: 64 lower-case hex digits. */
export function blake3Hex(data: Uint8Array): string {
  const chunks = Math.max(1, Math.ceil(data.length / CHUNK));
  const stack: Uint32Array[] = [];
  for (let i = 0; i < chunks - 1; i++) {
    let cv = chainingValue(chunkOutput(data, i * CHUNK, (i + 1) * CHUNK, i));
    // Merge every completed subtree: one per trailing zero bit of the chunk count so far.
    for (let total = i + 1; (total & 1) === 0; total >>= 1) cv = chainingValue(parent(stack.pop()!, cv));
    stack.push(cv);
  }
  let out = chunkOutput(data, (chunks - 1) * CHUNK, data.length, chunks - 1);
  while (stack.length > 0) out = parent(stack.pop()!, chainingValue(out));
  const root = compress(out.cv, out.block, out.counter, out.len, out.flags | ROOT);
  let hex = "";
  for (let i = 0; i < 8; i++) {
    const w = root[i]!;
    for (let k = 0; k < 4; k++) hex += ((w >>> (8 * k)) & 0xff).toString(16).padStart(2, "0");
  }
  return hex;
}
