// A `frames` entry checked before the cache commits it (6B-2 Task 16, review O3): its
// `feed.json` (fin-media's `FeedMeta`) is the feed the job was asked for (format, GPU identity,
// at most the planned frames), its `index.bin` (`FINFRIX\0` v1, `fin_media::frames::index_bin`)
// holds one record per frame, each in the chunk and at the offset the feed's layout puts it
// (`chunkFrames` whole frames a chunk, back to back), and every `frames-<k>.bin` is exactly its
// frames' bytes. The worker makes the same check (`fin_media::frames::check_entry`) before it
// writes `meta.json`; `MediaCache.commit` then checks `meta.json`'s sizes and BLAKE3 digests.
// Anything else is `MEDIA_CORRUPT {at}`; the job's answer is the feed's `FramesResult`.
import { open, stat } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { FeedMeta, FramesParams, FramesResult } from "@finisher/core-types";
import { mediaFeedSize } from "@finisher/fin-node";
import { finError } from "../errors.ts";

/** `index.bin`'s magic, version and sizes (`fin_media::frames::index_bin`). */
export const INDEX_MAGIC = "FINFRIX\0";
export const INDEX_VERSION = 1;
export const INDEX_HEADER = 16;
export const INDEX_RECORD = 22;

/** One `index.bin` record. */
export interface FeedIndexRecord {
  readonly originalIndex: number;
  readonly ptsNum: bigint;
  readonly ptsDen: number;
  readonly chunk: number;
  readonly offset: number;
}

/** The most `feed.json` may hold (a few hundred bytes in practice). */
export const FEED_JSON_CAP = 64 * 1024;

/** `path`'s bytes, refused past `cap` before any is read (`undefined` when it is missing). */
async function readCapped(path: string, cap: number, at: string): Promise<Buffer | undefined> {
  const f = await open(path, "r").catch(() => undefined);
  if (f === undefined) return undefined;
  try {
    const { size } = await f.stat();
    if (size > cap) throw corrupt(at, `${size} bytes, at most ${cap}`);
    const b = Buffer.alloc(size);
    const { bytesRead } = await f.read(b, 0, size, 0);
    return b.subarray(0, bytesRead);
  } finally {
    await f.close();
  }
}

const corrupt = (at: string, why: string): FinError => finError("MEDIA_CORRUPT", `frame feed ${at}: ${why}`, { at }, "ask for the feed again");

/** The records of `bytes` (`MEDIA_CORRUPT {at: index.bin}` when it is not a v1 index). */
export function decodeFeedIndex(bytes: Uint8Array): FeedIndexRecord[] {
  const b = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (b.length < INDEX_HEADER || b.subarray(0, 8).toString("latin1") !== INDEX_MAGIC) throw corrupt("index.bin", "not a frame index");
  const version = b.readUInt32LE(8);
  if (version !== INDEX_VERSION) throw corrupt("index.bin", `version ${version}, this server reads ${INDEX_VERSION}`);
  const n = b.readUInt32LE(12);
  if (b.length !== INDEX_HEADER + n * INDEX_RECORD) throw corrupt("index.bin", "its length does not match its frame count");
  const out: FeedIndexRecord[] = [];
  for (let i = 0, at = INDEX_HEADER; i < n; i++, at += INDEX_RECORD) {
    const ptsDen = b.readUInt32LE(at + 12);
    if (ptsDen === 0) throw corrupt("index.bin", "a pts with denominator 0");
    out.push({ originalIndex: b.readUInt32LE(at), ptsNum: b.readBigInt64LE(at + 4), ptsDen, chunk: b.readUInt16LE(at + 16), offset: b.readUInt32LE(at + 18) });
  }
  return out;
}

const sameGpu = (a: FeedMeta["gpu"], b: FramesParams["gpu"]): boolean =>
  a.backend === b.backend && a.name === b.name && a.vendor === b.vendor && a.device === b.device && a.software === b.software && a.driverId === b.driverId;

/** Checks the entry at `dir` (module docs) for the job's params `p`; its `FramesResult`. */
export async function checkFeedEntry(dir: string, p: FramesParams): Promise<FramesResult> {
  const text = await readCapped(join(dir, "feed.json"), FEED_JSON_CAP, "feed.json");
  if (text === undefined) throw corrupt("feed.json", "missing");
  let meta: FeedMeta;
  try {
    meta = JSON.parse(text.toString("utf8")) as FeedMeta;
  } catch {
    throw corrupt("feed.json", "not JSON");
  }
  if (meta.version !== 1) throw corrupt("feed.json", `version ${String(meta.version)}`);
  if (meta.format !== p.format) throw corrupt("feed.json", `format ${String(meta.format)}, asked ${p.format}`);
  if (typeof meta.gpu !== "object" || meta.gpu === null || !sameGpu(meta.gpu, p.gpu)) throw corrupt("feed.json", "made on another GPU than the key's");
  const ints = [meta.width, meta.height, meta.frames, meta.chunkFrames, meta.outOfRange];
  if (!ints.every((v) => Number.isSafeInteger(v) && v >= 0) || meta.width === 0 || meta.height === 0 || meta.chunkFrames === 0) throw corrupt("feed.json", "a size or count is not a whole number");
  if (meta.frames === 0 || meta.frames > p.frames) throw corrupt("feed.json", `${meta.frames} frames, ${p.frames} planned`);
  const planned = mediaFeedSize(p.display, p.maxSide);
  if (meta.width !== planned.width || meta.height !== planned.height) throw corrupt("feed.json", `${meta.width} × ${meta.height}, planned ${planned.width} × ${planned.height}`);
  const frameBytes = meta.width * meta.height * (meta.format === "rgb8" ? 3 : 1);
  const chunks = Math.ceil(meta.frames / meta.chunkFrames);
  if (chunks > p.chunks) throw corrupt("feed.json", `${chunks} chunks, ${p.chunks} planned`);
  const bytes = await readCapped(join(dir, "index.bin"), INDEX_HEADER + INDEX_RECORD * p.frames, "index.bin");
  if (bytes === undefined) throw corrupt("index.bin", "missing");
  const index = decodeFeedIndex(bytes);
  if (index.length !== meta.frames) throw corrupt("index.bin", `${index.length} records for ${meta.frames} frames`);
  index.forEach((r, i) => {
    const chunk = Math.floor(i / meta.chunkFrames);
    const offset = (i % meta.chunkFrames) * frameBytes;
    if (r.chunk !== chunk || r.offset !== offset) throw corrupt("index.bin", `frame ${i} is at chunk ${r.chunk} offset ${r.offset}, its layout puts it at ${chunk}:${offset}`);
  });
  for (let k = 0; k < chunks; k++) {
    const name = `frames-${k}.bin`;
    const want = Math.min(meta.chunkFrames, meta.frames - k * meta.chunkFrames) * frameBytes;
    const size = await stat(join(dir, name)).then(
      (s) => s.size,
      () => -1,
    );
    if (size !== want) throw corrupt(name, size < 0 ? "missing" : `${size} bytes, its frames are ${want}`);
  }
  return {
    key: p.key,
    width: meta.width,
    height: meta.height,
    frames: meta.frames,
    chunks,
    outOfRange: meta.outOfRange,
    decoder: meta.decoder,
    gpu: meta.gpu,
    toneMapped: meta.toneMapped != null,
  };
}
