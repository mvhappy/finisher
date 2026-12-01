// Media bytes over HTTP (6B-1 plan Task 17, Decisions 13 and 14; spec 6 §7.3): `GET` and `HEAD`
// `/media/cap/<token>/<file>`, routed by `upgrade.ts` before the WebSocket path. Checked in order:
//   1. `Host` and `Origin` are the listener's (403, as the HTTP front: DNS rebinding);
//   2. the method is `GET` or `HEAD` (405);
//   3. the path is exactly `/media/cap/<token>/<file>`, the token is live (not unknown, expired
//      or revoked) and was minted for exactly this `<file>` once decoded, and the entry the token
//      names still lists the file in its `meta.json`: every failure is one 404, byte for byte,
//      so nothing says which of them it was (`..`, `%2e%2e`, `meta.json` and every name the
//      entry does not list are among them).
// The file is read by `MediaCache.readFile` (fin-shm's checked opener, no link at any segment),
// 1 MiB at a time, the entry pinned `http:<n>` until the response ends (an evicted entry would
// otherwise vanish mid-stream). Single `bytes=` ranges answer 206, a range past the end 416;
// a `Range` that is not one range of bytes is ignored (200); `If-None-Match` with the file's own
// `ETag` is a 304. A reader that stops reading for `STALL_MS` is cut off. Streams are capped:
// `MAX_MEDIA_STREAMS` on one listener, `MAX_MEDIA_STREAMS_PER_PRINCIPAL` per principal (the
// tokens'), each further one a 503 before it counts; the listener keeps counting the socket
// against its per-address cap (`upgrade.ts`), and a revoked principal's streams are cut. `Cache-Control: private, max-age=600, immutable` (an entry is
// content-addressed and never changes) and `Cross-Origin-Resource-Policy: same-origin`.
// 6F: each token kind has its own source (`SOURCES`): an `entry` token reads its cache entry as
// above; an `asset` token (Decision 17) reads its staged file (`asset-url.ts`) through a
// no-follow handle, as `application/octet-stream` with `Content-Disposition: attachment` and
// `Content-Security-Policy: sandbox; default-src 'none'`, so no asset (an SVG included) is ever
// a document of this origin. A `font` token (Task 5, Decision 18) reads the file of its SHA-256
// (`font-url.ts`: the font cache's, or a font asset's staged copy) the same way, with the same
// headers. The preview harness's
// `/harness/` (Decision 24, `http/harness.ts`) is a raw route too (`isMediaRequest`), dispatched
// by `media/wiring.ts`.
import type { IncomingMessage, ServerResponse } from "node:http";
import { MEDIA_READ_MAX, type MediaCache } from "@finisher/fin-node";
import { hostRefused, originRefused } from "../http/front.ts";
import { isHarnessRequest } from "../http/harness.ts";
import { hostAllowed, type ListenerPolicy, originAllowed } from "../http/policy.ts";
import { strictAnswer, wireJson } from "../strict-errors.ts";
import { type CapGrant, type CapTokens, capFileOf } from "./cap-tokens.ts";
import { openNoFollow } from "./no-follow.ts";

export const MEDIA_PREFIX = "/media/";
/** A reader that takes nothing for this long is cut off (its pin and socket are released). */
export const STALL_MS = 60_000;
/** Streams one listener serves at once; `upgrade.ts` adds them to its connection backstop. */
export const MAX_MEDIA_STREAMS = 16;

export interface MediaHttpDeps {
  readonly tokens: CapTokens;
  /** The cache, read per request (`undefined`: it did not open, every request is a 404). */
  readonly cache: () => MediaCache | undefined;
  readonly stallMs?: number;
  readonly maxStreams?: number;
  /** The path of a staged asset file by its name (`AssetUrls.file`); absent: every asset token is a 404. */
  readonly assetFile?: (name: string) => string | undefined;
  /** The path of a font file by its SHA-256, in the cache or the stage (`FontUrls.file`); absent: every font token is a 404. */
  readonly fontFile?: (sha256: string, from: "cache" | "stage") => string | undefined;
  /** Check a refusal's error against the catalogue (`strictAnswer`, #705); default `FIN_STRICT_ERRORS=1`. */
  readonly strictErrors?: boolean;
}

/** Handles a request `isMediaRequest` accepted; `authorised` is called once its token is live. */
export type MediaRequestHandler = (req: IncomingMessage, res: ServerResponse, authorised: () => void) => void;

/** Whether `url` (a request target) is a raw route's: everything under `/media/`, and the preview harness's `/harness/`. */
export function isMediaRequest(url: string | undefined): boolean {
  return url !== undefined && (url.startsWith(MEDIA_PREFIX) || url === "/media" || url.startsWith("/media?") || isHarnessRequest(url));
}

const TYPES: Readonly<Record<string, string>> = {
  mp4: "video/mp4",
  m4v: "video/mp4",
  webm: "video/webm",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  json: "application/json",
};

/** The `Content-Type` of an entry file, by its extension; `application/octet-stream` for the rest. */
export function contentTypeOf(file: string): string {
  const dot = file.lastIndexOf(".");
  return (dot < 0 ? undefined : TYPES[file.slice(dot + 1).toLowerCase()]) ?? "application/octet-stream";
}

export type RangeAnswer = { readonly kind: "whole" } | { readonly kind: "range"; readonly start: number; readonly end: number } | { readonly kind: "unsatisfiable" };

const RANGE = /^bytes=(\d*)-(\d*)$/i;
/** More digits than this are past any file's end. */
const MAX_DIGITS = 15;

/**
 * A `Range` header against a file of `size` bytes: one `bytes=a-b`, `a-` or `-n` is a range
 * (clamped to the file) or unsatisfiable (416); any other header, several ranges included, is
 * ignored (the whole file).
 */
export function parseRange(header: string | undefined, size: number): RangeAnswer {
  if (header === undefined) return { kind: "whole" };
  const m = RANGE.exec(header);
  if (m === null || (m[1] === "" && m[2] === "")) return { kind: "whole" };
  const [first, last] = [m[1]!, m[2]!];
  if (first === "") {
    // A suffix: the last `n` bytes (leading zeros say nothing).
    const digits = last.replace(/^0+(?=\d)/, "");
    const n = digits.length > MAX_DIGITS ? size : Number(digits);
    if (n === 0 || size === 0) return { kind: "unsatisfiable" };
    return { kind: "range", start: Math.max(0, size - n), end: size - 1 };
  }
  if (first.length > MAX_DIGITS) return { kind: "unsatisfiable" };
  const start = Number(first);
  const end = last === "" ? size - 1 : last.length > MAX_DIGITS ? size - 1 : Number(last);
  if (start >= size || (last !== "" && last.length <= MAX_DIGITS && start > end)) return { kind: "unsatisfiable" };
  return { kind: "range", start, end: Math.min(end, size - 1) };
}

/** The same bytes for every refusal of a token: nothing but the status says anything. */
const NOT_FOUND = { "Cache-Control": "no-store", "Content-Length": "0", "X-Content-Type-Options": "nosniff" } as const;

function notFound(res: ServerResponse): void {
  if (res.headersSent) return void res.destroy();
  res.writeHead(404, NOT_FOUND);
  res.end();
}

/** Over a stream cap: nothing was served, try again later. */
function busy(res: ServerResponse): void {
  res.writeHead(503, { "Retry-After": "5", "Cache-Control": "no-store", "Content-Length": "0", "X-Content-Type-Options": "nosniff", Connection: "close" });
  res.end();
}

function refuse(res: ServerResponse, strict: boolean, status: number, e: { code: string; message: string; fix?: string | undefined }): void {
  const raised = { status, body: { error: { code: e.code, message: e.message, details: {}, ...(e.fix === undefined ? {} : { fix: e.fix }) } } };
  // Strict mode (tests, #705) checks the error against the catalogue, as the HTTP front does.
  const a = strict ? strictAnswer(raised) : raised;
  // The class stamp (#323 Task 3b), after the strict check, as the HTTP front's.
  const text = wireJson(a.body);
  res.writeHead(a.status, { "Content-Type": "application/json", "Content-Length": String(Buffer.byteLength(text)), "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff", Connection: "close" });
  res.end(text);
}

/** `/media/cap/<token>/<file>` → the token and the decoded file; `undefined` for any other shape. */
function parsePath(url: string): { token: string; file: string } | undefined {
  const target = url.split(/[?#]/, 1)[0]!;
  const parts = target.split("/");
  if (parts.length !== 5 || parts[0] !== "" || parts[1] !== "media" || parts[2] !== "cap" || parts[3] === "" || parts[4] === "") return undefined;
  try {
    return { token: parts[3]!, file: decodeURIComponent(parts[4]!) };
  } catch {
    return undefined;
  }
}

let seq = 0;

export function makeMediaHttp(deps: MediaHttpDeps, policy: ListenerPolicy): MediaRequestHandler {
  const stallMs = deps.stallMs ?? STALL_MS;
  const maxStreams = deps.maxStreams ?? MAX_MEDIA_STREAMS;
  const strict = deps.strictErrors ?? process.env.FIN_STRICT_ERRORS === "1";
  let streams = 0;
  return (req, res, authorised) => {
    const host = typeof req.headers.host === "string" ? req.headers.host : undefined;
    if (!hostAllowed(policy, host)) return refuse(res, strict, 403, hostRefused());
    const origin = typeof req.headers.origin === "string" ? req.headers.origin : undefined;
    if (!originAllowed(policy, origin)) return refuse(res, strict, 403, originRefused());
    const method = (req.method ?? "GET").toUpperCase();
    if (method !== "GET" && method !== "HEAD") {
      res.writeHead(405, { Allow: "GET, HEAD", "Content-Length": "0", "Cache-Control": "no-store" });
      return void res.end();
    }
    const asked = parsePath(req.url ?? "");
    const grant = asked === undefined ? undefined : deps.tokens.resolve(asked.token);
    if (asked === undefined || grant === undefined || capFileOf(grant) !== asked.file) return notFound(res);
    if (streams >= maxStreams) return busy(res);
    const release = deps.tokens.stream(grant, () => res.destroy());
    if (release === undefined) return busy(res);
    streams++;
    // A frame token serves one GET (a HEAD reads no bytes and leaves it). It is spent here, as the
    // GET is taken: a refusal before this point (a wrong file, a stream cap) leaves it; an answer
    // after it (a 404 for a file gone from the cache, a 304, a 416) has spent it.
    if (method === "GET" && grant.single === true) deps.tokens.spend(asked.token);
    // A token that checks out is a client the server has reason to serve: its socket no longer
    // counts against the pre-upgrade pool or its header timeout (a stream outlives both), but
    // still against its address's share.
    authorised();
    void serve(deps, grant, req, res, method === "HEAD", stallMs)
      .catch(() => notFound(res))
      .finally(() => {
        streams--;
        release();
      });
  };
}

/** Resolves when `res` drains, closes or `stallMs` passes (then it is cut off); false when it is gone. */
function drained(res: ServerResponse, stallMs: number): Promise<boolean> {
  return new Promise((resolve) => {
    if (res.destroyed) return resolve(false);
    const done = (ok: boolean) => {
      clearTimeout(timer);
      res.off("drain", onDrain);
      res.off("close", onClose);
      resolve(ok);
    };
    const onDrain = () => done(true);
    const onClose = () => done(false);
    const timer = setTimeout(() => {
      res.destroy();
      done(false);
    }, stallMs);
    res.once("drain", onDrain);
    res.once("close", onClose);
  });
}

/** The bytes one token serves: its size, validator, type, reads, and what ends it. */
interface Source {
  readonly size: number;
  readonly etag: string;
  readonly headers: Readonly<Record<string, string>>;
  /** `length` bytes at `at` (fewer at the end); `null` when the file is gone or not what was listed. */
  readonly read: (at: number, length: number) => Promise<Buffer | null>;
  readonly close: () => Promise<void>;
}

/** One source per token kind: `undefined` is a 404. */
const SOURCES: { readonly [K in CapGrant["kind"]]: (deps: MediaHttpDeps, grant: Extract<CapGrant, { kind: K }>) => Promise<Source | undefined> } = {
  entry: async (deps, grant) => {
    const cache = deps.cache();
    if (cache === undefined) return undefined;
    const holder = `http:${++seq}`;
    // Pin first, then look: an entry that is evicted between the two is a miss, never a vanishing file.
    const pinned = await cache.pin(grant.key, holder);
    const close = async () => {
      if (pinned) await cache.unpin(grant.key, holder).catch(() => undefined);
    };
    try {
      const meta = pinned ? await cache.lookup(grant.key) : null;
      const entry = meta?.files.find((f) => f.name === grant.file);
      if (entry === undefined) {
        await close();
        return undefined;
      }
      return { size: entry.bytes, etag: `"${entry.blake3}"`, headers: { "Content-Type": contentTypeOf(grant.file) }, read: (at, length) => cache.readFile(grant.key, grant.file, at, length), close };
    } catch (e) {
      await close();
      throw e;
    }
  },
  asset: (deps, grant) => fileSource(deps.assetFile?.(grant.file), grant.file),
  font: (deps, grant) => fileSource(deps.fontFile?.(grant.sha256, grant.from), grant.sha256),
};

/** A file named by its SHA-256 (a staged asset, a cached or staged font), through a no-follow handle, never a document of this origin. */
async function fileSource(path: string | undefined, sha256: string): Promise<Source | undefined> {
  if (path === undefined) return undefined;
  const fh = await openNoFollow(path);
  if (fh === undefined) return undefined;
  const st = await fh.stat().catch(() => undefined);
  if (st === undefined || !st.isFile()) {
    await fh.close().catch(() => undefined);
    return undefined;
  }
  return {
    size: st.size,
    etag: `"sha256-${sha256}"`,
    headers: { "Content-Type": "application/octet-stream", "Content-Disposition": "attachment", "Content-Security-Policy": "sandbox; default-src 'none'" },
    read: async (at, length) => {
      const b = Buffer.alloc(length);
      const { bytesRead } = await fh.read(b, 0, length, at);
      return b.subarray(0, bytesRead);
    },
    close: () => fh.close().catch(() => undefined),
  };
}

function sourceOf(deps: MediaHttpDeps, grant: CapGrant): Promise<Source | undefined> {
  switch (grant.kind) {
    case "entry":
      return SOURCES.entry(deps, grant);
    case "asset":
      return SOURCES.asset(deps, grant);
    case "font":
      return SOURCES.font(deps, grant);
  }
}

async function serve(deps: MediaHttpDeps, grant: CapGrant, req: IncomingMessage, res: ServerResponse, head: boolean, stallMs: number): Promise<void> {
  const src = await sourceOf(deps, grant);
  if (src === undefined) return notFound(res);
  try {
    const { size, etag } = src;
    let answer = parseRange(typeof req.headers.range === "string" ? req.headers.range : undefined, size);
    // `If-Range` names a validator: anything but this file's own is a stale copy, sent whole.
    const ifRange = req.headers["if-range"];
    if (answer.kind !== "whole" && ifRange !== undefined && ifRange !== etag) answer = { kind: "whole" };
    const ifNoneMatch = req.headers["if-none-match"];
    if (typeof ifNoneMatch === "string" && ifNoneMatch.split(",").some((t) => t.trim() === etag || t.trim() === "*")) {
      res.writeHead(304, { ETag: etag, "Cache-Control": "private, max-age=600, immutable" });
      return void res.end();
    }
    const headers: Record<string, string> = {
      ...src.headers,
      "Accept-Ranges": "bytes",
      ETag: etag,
      "Cache-Control": "private, max-age=600, immutable",
      "Cross-Origin-Resource-Policy": "same-origin",
      "X-Content-Type-Options": "nosniff",
    };
    if (answer.kind === "unsatisfiable") {
      res.writeHead(416, { ...headers, "Content-Range": `bytes */${size}`, "Content-Length": "0" });
      return void res.end();
    }
    const [start, end] = answer.kind === "range" ? [answer.start, answer.end] : [0, size - 1];
    const length = size === 0 ? 0 : end - start + 1;
    // The first read comes before the headers: a file that does not open (a link, one larger
    // than listed) is a 404, not half an answer.
    const first = length === 0 ? Buffer.alloc(0) : await src.read(start, Math.min(length, MEDIA_READ_MAX));
    if (first === null || (length > 0 && first.length === 0)) return notFound(res);
    res.writeHead(answer.kind === "range" ? 206 : 200, {
      ...headers,
      ...(answer.kind === "range" ? { "Content-Range": `bytes ${start}-${end}/${size}` } : {}),
      "Content-Length": String(length),
    });
    if (head) return void res.end();
    let closed = false;
    res.once("close", () => (closed = true));
    let sent = 0;
    let chunk: Buffer | null = first;
    while (chunk !== null && !closed) {
      if (chunk.length === 0) break;
      sent += chunk.length;
      if (!res.write(chunk) && !(await drained(res, stallMs))) return;
      if (sent >= length) break;
      chunk = await src.read(start + sent, Math.min(length - sent, MEDIA_READ_MAX));
    }
    // A file shorter than listed, or gone: the length promised was not sent, so the client must see an abort.
    if (sent < length || chunk === null) return void res.destroy();
    res.end();
  } finally {
    void src.close();
  }
}
