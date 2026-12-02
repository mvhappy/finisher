// The files the ingest finish tests upload: small random media, and large WAV files of silence
// (a 44-byte PCM header and zeros) streamed chunk by chunk, never held whole in memory.
import { randomBytes } from "node:crypto";
import { blake3Hex } from "@finisher/fin-node";

export const MIB = 1 << 20;
export const GIB = 2 ** 30;

/** A file to upload: its size, its whole `blake3:` hash, its bytes `[off, off + len)` and their hash. */
export interface Content {
  readonly size: number;
  readonly hash: string;
  slice(off: number, len: number): Buffer;
  chunkHash(off: number, len: number): string;
}

export const hashOf = (b: Buffer): string => `blake3:${blake3Hex(b)}`;

/** Bytes held in memory. */
export function inMemory(bytes: Buffer): Content {
  const slice = (off: number, len: number) => bytes.subarray(off, off + len);
  return { size: bytes.length, hash: hashOf(bytes), slice, chunkHash: (off, len) => hashOf(slice(off, len)) };
}

/** An MP4 head (`ftyp isom`) and random bytes: what the first chunk's sniff takes as media. */
export function media(size: number): Buffer {
  const head = Buffer.from("000000186674797069736f6d0000020069736f6d69736f32", "hex");
  return Buffer.concat([head, randomBytes(size - head.length)]);
}

/** A PCM WAV header (48 kHz, stereo, 16-bit) for a file of `size` bytes. */
export function wavHeader(size: number): Buffer {
  const h = Buffer.alloc(44);
  h.write("RIFF", 0, "ascii");
  h.writeUInt32LE(size - 8, 4);
  h.write("WAVEfmt ", 8, "ascii");
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(48_000, 24);
  h.writeUInt32LE(48_000 * 4, 28);
  h.writeUInt16LE(4, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36, "ascii");
  h.writeUInt32LE(size - 44, 40);
  return h;
}

/** A WAV of `size` bytes of noise: a file the probe reads as media. */
export function wav(size: number): Buffer {
  return Buffer.concat([wavHeader(size), randomBytes(size - 44)]);
}

/**
 * The whole BLAKE3 of `wavHeader(size)` and `size - 44` zero bytes, for the sizes the tests use:
 * computed once with the `blake3` crate (`Hasher::update` over the header, then the zeros), as
 * no binding hashes a stream. A wrong value fails the upload's finish (`INGEST_HASH_MISMATCH`).
 */
const SILENCE_HASH: Record<number, string> = {
  [300 * MIB]: "blake3:2c24fcc427b6f3111005347dcb2ef148f8f115f50584897265b7c8765b7a3acf",
  [3 * GIB]: "blake3:ec667ab8157d25a2bedd4035c153403d1bbbac6c693a3cc1bb5d62116204a9af",
};

/** A WAV of silence of `size` bytes (a size `SILENCE_HASH` lists), sliced lazily. */
export function silence(size: number): Content {
  const hash = SILENCE_HASH[size];
  if (hash === undefined) throw new Error(`no hash recorded for a ${size}-byte WAV`);
  const header = wavHeader(size);
  let zeros = Buffer.alloc(0);
  // Chunks of zeros of one length share their hash.
  const zeroHashes = new Map<number, string>();
  const slice = (off: number, len: number): Buffer => {
    if (zeros.length < len) zeros = Buffer.alloc(len);
    if (off >= header.length) return zeros.subarray(0, len);
    const b = Buffer.alloc(len);
    header.copy(b, 0, off, Math.min(header.length, off + len));
    return b;
  };
  const chunkHash = (off: number, len: number): string => {
    if (off < header.length) return hashOf(slice(off, len));
    let h = zeroHashes.get(len);
    if (h === undefined) zeroHashes.set(len, (h = hashOf(slice(off, len))));
    return h;
  };
  return { size, hash, slice, chunkHash };
}
