// The agent-trace store's content (plan 7A Decisions 25, 26; spec §12.1, §12.4): bodies (inline
// up to ~4 KiB, else a blob, truncated over 4 MiB), the per-turn message deltas of an exact
// capture, and their replay, which rebuilds each request body byte for byte so its BLAKE3 is
// the turn's `bodyHash`.
//
// A turn's `messagesDelta` (`application/json`), version 1, is one of:
//   {v: 1, from, baseTurnId?, messages, keys, rest}: the body's messages after the system
//     message are the first `from` of turn `baseTurnId`'s plus `messages` (a JSON array, as
//     text). `baseTurnId` is the run's last turn whose content the trace store took; without
//     one, `from` is 0 (the delta stands alone). `keys` is the
//     body's key order; `rest` (a JSON object, as text) holds every key but `messages` and
//     `tools`, which come from the turn's `system` and `tools` blobs (`null` when the body had
//     none). JSON text, because the journal stores inline JSON with its keys sorted, and the
//     replay must keep every object's key order to rebuild the bytes;
//   {v: 1, raw}: the body as sent, when it does not rebuild exactly from a delta (checked at
//     record time), or is not a JSON object with a `messages` array.
// The first turn of a run has `from: 0`. `replayBodies` is the reference reader: it drops a turn
// whose base is not the turn it replayed just before, or whose rebuilt body's BLAKE3 is not the
// turn's `bodyBlake3` (the unkeyed hash stored beside the content); `fin-dataset-inputs`'
// `replay` is its Rust twin.
//
// Version 2 (#329; spec §12.4): images given to the model are blobs. `turnContent` finds each
// `data:image/(png|webp);base64,<b64>` URL in the delta's text (`messages`, or `raw`), keeps
// the base64 out as a blob of its decoded bytes (`image/png`, `image/webp`; the store keys it
// by its keyed BLAKE3, so an image is stored once) and stores the text around it as chunks:
//   {v: 2, from, baseTurnId?, messages: string[], images: number[], keys, rest}, or
//   {v: 2, raw: string[], images: number[]}:
// n images, n + 1 chunks; `images[i]` is the index, in the turn's `images` field (its blob
// refs, each image once), of the image between chunk i and i + 1. Chunk + base64(blob) + chunk
// is the v1 text byte for byte, so `bodyBlake3` still checks. Only canonical base64 (it
// re-encodes to itself) of at most `BLOB_MAX` bytes with the media type's signature is taken;
// anything else stays inline, as in v1. A turn with no image taken stays v1, byte for byte. A
// reader drops any other version (the Rust reader of v1 drops v2: fail closed).
import type { BlobRef, Body, StopReason } from "@finisher/core-types";
import { blake3Hex } from "@finisher/fin-node";

export type { Body, StopReason };

/** A content field over this many bytes becomes a blob (spec §12.4). */
export const INLINE_MAX = 4 * 1024;
/** The journal's blob cap; a larger value is truncated (`truncated: true`). */
export const BLOB_MAX = 4 * 1024 * 1024;
const JSON_MEDIA = "application/json";

/** What attaching a blob needs (the trace store's `Journal`). */
export interface BlobSink {
  attachBlob(bytes: Uint8Array, mediaType: string): { blob: BlobRef } | undefined;
}

export const bytesOf = (s: string) => Buffer.byteLength(s, "utf8");

/** `blake3:<hex>` of `text`'s UTF-8 bytes, unkeyed (the journal keys it). */
export const hashOf = (text: string) => `blake3:${blake3Hex(Buffer.from(text, "utf8"))}`;

/** The head of `text` that fits `max` bytes of UTF-8 (a cut character is dropped). */
function headOf(text: string, max: number): string {
  const b = Buffer.from(text, "utf8");
  if (b.length <= max) return text;
  return b.subarray(0, max).toString("utf8").replace(/�$/, "");
}

/**
 * `value` as a content field: inline when its JSON is at most `INLINE_MAX` bytes (unless
 * `alwaysBlob`), else a blob; over `BLOB_MAX`, the blob holds `{truncated: true, head}` and
 * `truncated` is set. Undefined when the store took no blob (training went off meanwhile).
 */
export function bodyOf(sink: BlobSink, value: unknown, alwaysBlob = false): { body: Body; truncated: boolean } | undefined {
  const text = JSON.stringify(value ?? null);
  if (!alwaysBlob && bytesOf(text) <= INLINE_MAX) return { body: { inline: value ?? null }, truncated: false };
  return blobOf(sink, text);
}

/** `text` (JSON) as a blob, truncated over `BLOB_MAX`. */
export function blobOf(sink: BlobSink, text: string): { body: Body; truncated: boolean } | undefined {
  let out = text;
  let truncated = false;
  if (bytesOf(out) > BLOB_MAX) {
    truncated = true;
    let room = BLOB_MAX - 64 * 1024;
    do {
      out = JSON.stringify({ truncated: true, head: headOf(text, room) });
      room = Math.floor(room * 0.8);
    } while (bytesOf(out) > BLOB_MAX);
  }
  const body = sink.attachBlob(Buffer.from(out, "utf8"), JSON_MEDIA);
  return body === undefined ? undefined : { body, truncated };
}

// Message deltas ----------------------------------------------------------------------------

type Json = Record<string, unknown>;

export type MessagesDelta =
  | { readonly v: 1; readonly from: number; readonly baseTurnId?: string; readonly messages: string; readonly keys: string[]; readonly rest: string }
  | { readonly v: 1; readonly raw: string };

/** A delta with its images cut out (`v: 2`, #329): text chunks around each image's base64. */
export type ImageDelta =
  | { readonly v: 2; readonly from: number; readonly baseTurnId?: string; readonly messages: string[]; readonly images: number[]; readonly keys: string[]; readonly rest: string }
  | { readonly v: 2; readonly raw: string[]; readonly images: number[] };

/** A turn's `messagesDelta` as the trace store holds it. */
export type StoredDelta = MessagesDelta | ImageDelta;

/** One exact request split for the trace store. */
export interface SplitRequest {
  readonly delta: MessagesDelta;
  /** The system message's JSON (`null` when the body has none), always a blob. */
  readonly system: string;
  /** The tool definitions' JSON (`null` when none), always a blob. */
  readonly tools: string;
  /** The body's messages after the system message: the next turn's base. */
  readonly messages: unknown[];
}

const isObject = (v: unknown): v is Json => v !== null && typeof v === "object" && !Array.isArray(v);

/** `request` (the body as sent) against the messages of turn `baseTurnId` (none: `previous` is empty). */
export function splitRequest(request: string, previous: readonly unknown[], baseTurnId?: string): SplitRequest {
  let body: unknown;
  try {
    body = JSON.parse(request);
  } catch {
    body = undefined;
  }
  if (!isObject(body) || !Array.isArray(body.messages)) return { delta: { v: 1, raw: request }, system: "null", tools: "null", messages: [] };
  const all = body.messages as unknown[];
  const head = all[0];
  const hasSystem = isObject(head) && head.role === "system";
  const messages = hasSystem ? all.slice(1) : all;
  const system = hasSystem ? JSON.stringify(head) : "null";
  const tools = JSON.stringify(body.tools ?? null);
  let from = 0;
  while (from < previous.length && from < messages.length && JSON.stringify(previous[from]) === JSON.stringify(messages[from])) from += 1;
  const rest: Json = {};
  for (const [k, v] of Object.entries(body)) if (k !== "messages" && k !== "tools") rest[k] = v;
  const delta: MessagesDelta = {
    v: 1,
    from,
    ...(baseTurnId === undefined || from === 0 ? {} : { baseTurnId }),
    messages: JSON.stringify(messages.slice(from)),
    keys: Object.keys(body),
    rest: JSON.stringify(rest),
  };
  // Kept only when it rebuilds the exact bytes; else the body itself.
  const rebuilt = rebuild(delta, previous, system, tools);
  return { delta: rebuilt?.body === request ? delta : { v: 1, raw: request }, system, tools, messages };
}

/** A delta field's text: v1's as stored; v2's chunks with each image's base64 between them. */
function textOf(d: StoredDelta, text: unknown, images: ReadonlyArray<Uint8Array | undefined>): string | undefined {
  if (d.v === 1) return typeof text === "string" ? text : undefined;
  if (d.v !== 2 || !Array.isArray(text) || !Array.isArray(d.images) || text.length !== d.images.length + 1) return undefined;
  if (typeof text[0] !== "string") return undefined;
  let out = text[0];
  for (let i = 0; i < d.images.length; i++) {
    const image = images[d.images[i]!];
    if (image === undefined || typeof text[i + 1] !== "string") return undefined;
    out += Buffer.from(image.buffer, image.byteOffset, image.byteLength).toString("base64") + (text[i + 1] as string);
  }
  return out;
}

function rebuild(d: StoredDelta, previous: readonly unknown[], system: string, tools: string, images: ReadonlyArray<Uint8Array | undefined> = []): { body: string; messages: unknown[] } | undefined {
  if (d.v !== 1 && d.v !== 2) return undefined;
  if ("raw" in d) {
    const raw = textOf(d, d.raw, images);
    if (raw === undefined) return undefined;
    let body: unknown;
    try {
      body = JSON.parse(raw);
    } catch {
      return { body: raw, messages: [] };
    }
    const all = isObject(body) && Array.isArray(body.messages) ? (body.messages as unknown[]) : [];
    const first = all[0];
    return { body: raw, messages: isObject(first) && first.role === "system" ? all.slice(1) : all };
  }
  if (d.from > previous.length) return undefined;
  const text = textOf(d, d.messages, images);
  if (text === undefined) return undefined;
  try {
    const messages = [...previous.slice(0, d.from), ...(JSON.parse(text) as unknown[])];
    const rest = JSON.parse(d.rest) as Json;
    const sys = JSON.parse(system) as unknown;
    const out: Json = {};
    for (const k of d.keys) {
      if (k === "messages") out[k] = sys === null ? messages : [sys, ...messages];
      else if (k === "tools") out[k] = JSON.parse(tools) as unknown;
      else out[k] = rest[k];
    }
    return { body: JSON.stringify(out), messages };
  } catch {
    return undefined;
  }
}

/** One turn of the trace store as the replay reads it: its id, delta, blobs' text and `bodyBlake3`. */
export interface ReplayTurn {
  readonly turnId: string;
  readonly delta: StoredDelta;
  readonly system: string;
  readonly tools: string;
  readonly bodyBlake3: string | undefined;
  /** The bytes of the turn's `images` blobs, in its order (undefined: the blob is gone); a v2 delta reads them. */
  readonly images?: ReadonlyArray<Uint8Array | undefined>;
}

/**
 * The dataset builder's replay of one run's turns, oldest first: each turn's exact request
 * body, or undefined where it cannot be trusted (that example is dropped): a delta based on a
 * turn other than the one replayed just before, one that does not apply, or a body whose
 * BLAKE3 is not `bodyBlake3` (none counts as a mismatch). After a drop, only a turn that
 * stands alone (`from: 0`, or raw) replays again.
 */
export function replayBodies(turns: ReadonlyArray<ReplayTurn>): Array<string | undefined> {
  let previous: unknown[] = [];
  let previousTurnId: string | undefined;
  return turns.map((t) => {
    const d = t.delta;
    const based = "raw" in d || d.from === 0 || (d.baseTurnId !== undefined && d.baseTurnId === previousTurnId);
    const r = based ? rebuild(d, previous, t.system, t.tools, t.images) : undefined;
    if (r === undefined || t.bodyBlake3 === undefined || hashOf(r.body) !== t.bodyBlake3) {
      previous = [];
      previousTurnId = undefined;
      return undefined;
    }
    previous = r.messages;
    previousTurnId = t.turnId;
    return r.body;
  });
}

// A turn's content -----------------------------------------------------------------------------

/**
 * What a `v: 2` delta cuts out: `data:image/<png|webp>;base64,<b64>` that is an image part's
 * whole `url` string (`request.ts`), never a data URL in text or with escapes in it.
 */
const IMAGE_URL = /(?<="url":\s*")data:image\/(png|webp);base64,([A-Za-z0-9+/]+={0,2})(?=")/g;
/** The base64 length of `BLOB_MAX` bytes: anything longer is too large, and is not decoded. */
const B64_MAX = Math.ceil(BLOB_MAX / 3) * 4;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** Whether `b` starts as a file of `kind` does (the PNG signature; `RIFF` … `WEBP`). */
function signed(kind: string, b: Buffer): boolean {
  if (kind === "png") return b.length > PNG_SIGNATURE.length && b.subarray(0, 8).equals(PNG_SIGNATURE);
  return b.length > 12 && b.toString("latin1", 0, 4) === "RIFF" && b.toString("latin1", 8, 12) === "WEBP";
}

/**
 * `text` with its images taken out as blobs: the chunks around each, each one's index in
 * `images` (an image the turn shows twice is attached once), and the blobs. Undefined when the
 * store refused a blob (the turn goes without content).
 */
function extractImages(sink: BlobSink, text: string): { chunks: string[]; at: number[]; images: BlobRef[] } | undefined {
  const chunks: string[] = [];
  const at: number[] = [];
  const images: BlobRef[] = [];
  /** base64 → its index in `images`, or -1: it stays inline. */
  const seen = new Map<string, number>();
  let last = 0;
  for (const m of text.matchAll(IMAGE_URL)) {
    const b64 = m[2]!;
    let i = seen.get(b64);
    if (i === undefined) {
      const bytes = b64.length > B64_MAX ? undefined : Buffer.from(b64, "base64");
      i = -1;
      if (bytes !== undefined && bytes.length <= BLOB_MAX && signed(m[1]!, bytes) && bytes.toString("base64") === b64) {
        const r = sink.attachBlob(bytes, `image/${m[1]}`);
        if (r === undefined) return undefined;
        i = images.push(r.blob) - 1;
      }
      seen.set(b64, i);
    }
    if (i < 0) continue;
    const start = m.index + m[0].length - b64.length;
    chunks.push(text.slice(last, start));
    at.push(i);
    last = start + b64.length;
  }
  chunks.push(text.slice(last));
  return { chunks, at, images };
}

/** An `agent.turn`'s content in the trace store (`journal.ts`). */
export interface TurnContent {
  readonly bodyBlake3: string;
  readonly messagesDelta: Body;
  readonly output: Body;
  readonly system: Body;
  readonly tools: Body;
  /** The images the delta names (v2), each once; absent when it names none. */
  readonly images?: BlobRef[];
}

/**
 * The content of a turn whose `request` (the body as sent) was split as `split`: its images
 * as blobs (v2 delta) or none (v1, unchanged), the delta and `response` inline or as blobs,
 * the system message and tool definitions always blobs. Undefined when the store refused a
 * blob (training went off meanwhile): the turn is recorded without content.
 */
export function turnContent(sink: BlobSink, request: string, response: unknown, split: SplitRequest): TurnContent | undefined {
  const d = split.delta;
  const x = extractImages(sink, "raw" in d ? d.raw : d.messages);
  if (x === undefined) return undefined;
  let delta: StoredDelta = d;
  if (x.at.length > 0) {
    delta =
      "raw" in d
        ? { v: 2, raw: x.chunks, images: x.at }
        : { v: 2, from: d.from, ...(d.baseTurnId === undefined ? {} : { baseTurnId: d.baseTurnId }), messages: x.chunks, images: x.at, keys: d.keys, rest: d.rest };
  }
  const parts = [bodyOf(sink, delta), bodyOf(sink, response), blobOf(sink, split.system), blobOf(sink, split.tools)];
  if (parts.some((p) => p === undefined)) return undefined;
  const [messagesDelta, output, system, tools] = parts.map((p) => p!.body) as [Body, Body, Body, Body];
  return { bodyBlake3: hashOf(request), messagesDelta, output, system, tools, ...(x.images.length === 0 ? {} : { images: x.images }) };
}

// The capture event ---------------------------------------------------------------------------

const STOPS: ReadonlySet<string> = new Set(["endTurn", "toolUse", "maxTokens", "stopSequence", "refusal", "other"]);

/** What a turn takes from a `capture` event (`RuntimeJournal.capture`). */
export interface CaptureMeta {
  /** The request body as sent (JSON text), or undefined when the capture carries none. */
  readonly request: string | undefined;
  /** The response as received (the stream's chunks). */
  readonly response: unknown;
  readonly stopReason: StopReason;
  readonly upstream?: string;
  readonly latencyMs: number;
  readonly ttftMs?: number;
  /** `compaction`: the built-in loop's summary call (7B Decision 24). */
  readonly purpose?: "compaction";
}

const count = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? Math.round(v) : undefined);

/**
 * Reads a capture: `request` the body text (an object is serialised), `response` either the
 * chunks or `{chunks, stopReason?, upstream?, latencyMs?, ttftMs?, purpose?}` (the client's
 * `ModelResult` fields, and the loop's `purpose`; see `RuntimeJournal.capture`).
 */
export function captureMeta(request: unknown, response: unknown): CaptureMeta {
  const text = typeof request === "string" ? request : request === undefined || request === null ? undefined : JSON.stringify(request);
  if (!isObject(response) || !("chunks" in response)) return { request: text, response, stopReason: "other", latencyMs: 0 };
  const stop = typeof response.stopReason === "string" && STOPS.has(response.stopReason) ? (response.stopReason as StopReason) : "other";
  const ttft = count(response.ttftMs);
  return {
    request: text,
    response: response.chunks,
    stopReason: stop,
    ...(typeof response.upstream === "string" && response.upstream.length > 0 ? { upstream: response.upstream } : {}),
    latencyMs: count(response.latencyMs) ?? 0,
    ...(ttft === undefined ? {} : { ttftMs: ttft }),
    ...(response.purpose === "compaction" ? { purpose: "compaction" as const } : {}),
  };
}
