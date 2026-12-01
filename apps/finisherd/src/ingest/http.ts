// The chunk route of remote ingest (plan 2026-11-28-remote-ingest Task 6, Decision 1; arch §20):
// `PUT|HEAD /ingest/<sessionId>`, routed by `upgrade.ts` before the WebSocket path and the HTTP
// front, beside the media route. Checked in order, all before a byte of the body is read:
//   1. `Host` and `Origin` are the listener's (403, the front's errors);
//   2. `OPTIONS` is a CORS preflight, answered for an allowed origin only, never with credentials;
//   3. the method is `PUT` or `HEAD` (405);
//   4. the path is exactly `/ingest/<sessionId>` (no query, no other segment) and the
//      `Ingest-Token` header is live, bound to that session, of a live device, and the session is
//      open or placing: every other case is one `INGEST_NOT_FOUND` 404, the same bytes for each
//      (an unknown, ended, revoked or other session's token says nothing more);
//   5. the session's project is open (409 `INGEST_PAUSED`, owner question 8);
//   6. `HEAD` answers the committed offset (204, `Ingest-Offset`, `Ingest-State`);
//   7. `PUT`: `Content-Type: application/octet-stream` (415), a strict `Content-Length` (400),
//      at most `chunkBytes` (413), `Ingest-Offset` the session's (409 `INGEST_OFFSET`, with the
//      current offset), not past the declared size (413), exactly `min(chunkBytes, bytes −
//      offset)` (400: every chunk is the session's size but the last), a well-formed
//      `Ingest-Chunk-Hash` (400);
//   8. one request at a time per session (409 `INGEST_BUSY`), at most `MAX_INGEST_PER_DEVICE`
//      per device (shared by the listeners, `IngestFlights`) and `MAX_INGEST_STREAMS` per
//      listener (503, `Retry-After: 5`).
// A request with `Expect: 100-continue` is told to go on only once all of that passed; a refusal
// before the body closes the socket (its body is never read). A token that checks out takes the
// socket out of the listener's pre-upgrade pool and its header timeout (its address still counts
// it), and every request on a kept-alive socket is checked afresh.
//
// The body streams into fin-node's chunk writer (`ingestWrite`: `push` per piece of at most
// 1 MiB, `end` at the declared length, `abort` on a cut or a close): nothing is held whole. At
// offset 0 the writer sniffs the head: an unsupported type fails the session (415). A wrong chunk
// hash is 422 and nothing advances. A body that delivers no byte for `INGEST_STALL_MS`, or less
// than `INGEST_MIN_RATE` over a window after the first (`BodyWatch`), is cut: the socket is
// destroyed and the partial chunk discarded. The listener's request timeout is off for this
// (`upgrade.ts`; every request but a chunk's `PUT` keeps a deadline there). An acknowledged chunk
// answers 204 with the new `Ingest-Offset`; the last one moves the session to `placing` (202,
// `Ingest-State: placing`) and starts the finish (`onPlacing`, Task 7). A session that ended
// while a chunk held its staging (a cancel) has the staging removed once the request is over;
// a staging file shorter than the committed offset, or progress the row could not record, fails
// the session. The route is served, but `server.hello` lists `ingest.*` only once Task 7's
// placement lands (`UNBUILT_RPCS`). Every answer is `Cache-Control: no-store`,
// `X-Content-Type-Options: nosniff`; no token is ever answered or logged.
import type { IncomingMessage, ServerResponse } from "node:http";
import { INGEST_MIN_RATE, INGEST_STALL_MS, MAX_INGEST_STREAMS } from "@finisher/contracts";
import type { IngestChunk } from "@finisher/fin-node";
import { finError, toFinError } from "../errors.ts";
import { hostRefused, originRefused } from "../http/front.ts";
import { hostAllowed, type ListenerPolicy, normalOrigin, originAllowed } from "../http/policy.ts";
import { PREFLIGHT_MAX_AGE_S } from "../http/cors.ts";
import { strictAnswer, wireJson } from "../strict-errors.ts";
import type { IngestApi } from "./api.ts";

/** Chunk requests one device may have in flight at once, over every listener. */
export const MAX_INGEST_PER_DEVICE = 4;
/** The minimum rate's window: the first is free, every later one must reach the rate. */
export const RATE_WINDOW_MS = 30_000;
/** How often a body's watch is checked. */
const WATCH_EVERY_MS = 1_000;
/** fin-node takes a piece of at most this. */
const PIECE_MAX = 1 << 20;

const SESSION_ID = /^[a-z0-9_-]{1,64}$/;
/** A decimal integer, no sign or leading zero, at most 16 digits (then checked ≤ 2^53 − 1). */
const DECIMAL = /^(0|[1-9][0-9]{0,15})$/;
const CHUNK_HASH = /^blake3:[0-9a-f]{64}$/;
const OCTET_STREAM = /^application\/octet-stream\s*(;.*)?$/i;

/** A request `upgrade.ts` routes here: everything under `/ingest`. */
export function isIngestRequest(url: string | undefined): boolean {
  return url !== undefined && (url.startsWith("/ingest/") || url === "/ingest" || url.startsWith("/ingest?"));
}

/** Handles a request `isIngestRequest` accepted: `authorised` once its token is live; `expectContinue` when the client waits for `100 Continue`. */
export type IngestRequestHandler = (req: IncomingMessage, res: ServerResponse, authorised: () => void, expectContinue: boolean) => void;

/**
 * The chunk requests in flight, shared by every listener: one per session, `perDevice` per
 * device. `cut` ends a session's request (its socket destroyed), for the revoke path (Task 8).
 */
export class IngestFlights {
  readonly #sessions = new Map<string, () => void>();
  readonly #devices = new Map<string, number>();
  readonly #perDevice: number;

  constructor(perDevice: number = MAX_INGEST_PER_DEVICE) {
    this.#perDevice = perDevice;
  }

  /** Takes `session` for one request of `device`: its release, or why not. */
  take(session: string, device: string, cut: () => void): (() => void) | "busy" | "device" {
    if (this.#sessions.has(session)) return "busy";
    const n = this.#devices.get(device) ?? 0;
    if (n >= this.#perDevice) return "device";
    this.#sessions.set(session, cut);
    this.#devices.set(device, n + 1);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.#sessions.delete(session);
      const left = (this.#devices.get(device) ?? 1) - 1;
      if (left <= 0) this.#devices.delete(device);
      else this.#devices.set(device, left);
    };
  }

  busy(session: string): boolean {
    return this.#sessions.has(session);
  }

  /** Cuts the request in flight for `session`, if any. */
  cut(session: string): boolean {
    const f = this.#sessions.get(session);
    f?.();
    return f !== undefined;
  }
}

/**
 * A body's pace: `stall` once no byte came for `stallMs`; `slow` once the bytes of a window of
 * `windowMs` (any after the first, measured from the samples `check` keeps) average under
 * `minRate` bytes a second.
 */
export class BodyWatch {
  readonly #start: number;
  readonly #stallMs: number;
  readonly #minRate: number;
  readonly #windowMs: number;
  #last: number;
  #total = 0;
  /** The total at each check, oldest first; the first is the newest at or before a window ago. */
  readonly #samples: Array<{ readonly at: number; readonly total: number }>;

  constructor(start: number, stallMs: number = INGEST_STALL_MS, minRate: number = INGEST_MIN_RATE, windowMs: number = RATE_WINDOW_MS) {
    this.#start = start;
    this.#last = start;
    this.#stallMs = stallMs;
    this.#minRate = minRate;
    this.#windowMs = windowMs;
    this.#samples = [{ at: start, total: 0 }];
  }

  /** The bytes received so far. */
  get received(): number {
    return this.#total;
  }

  got(bytes: number, now: number): void {
    this.#total += bytes;
    if (bytes > 0) this.#last = now;
  }

  check(now: number): "stall" | "slow" | undefined {
    if (now - this.#last >= this.#stallMs) return "stall";
    this.#samples.push({ at: now, total: this.#total });
    const from = now - this.#windowMs;
    while (this.#samples.length > 1 && this.#samples[1]!.at <= from) this.#samples.shift();
    if (now - this.#start < 2 * this.#windowMs) return undefined;
    const base = this.#samples[0]!;
    if (base.at > from) return undefined;
    return ((this.#total - base.total) * 1000) / (now - base.at) < this.#minRate ? "slow" : undefined;
  }
}

export interface IngestHttpDeps {
  readonly sessions: Pick<IngestApi, "check" | "chunkWritten" | "discardEnded" | "end" | "reopen">;
  /** fin-node `ingestWrite`. */
  readonly write: (sessionId: string, offset: number, len: number, chunkHash: string) => Promise<IngestChunk>;
  /** Whether the project is open here (its folder in the devices' roots); a closed one pauses its sessions. */
  readonly projectOpen: (projectId: string) => boolean;
  readonly flights: IngestFlights;
  /** A session got its last byte and is `placing`: the finish starts (Task 7). */
  readonly onPlacing?: (session: string) => void;
  readonly now?: () => number;
  /** Runs `f` every `ms` until the answer is called (tests run it by hand). */
  readonly every?: (ms: number, f: () => void) => () => void;
  readonly stallMs?: number;
  readonly minRate?: number;
  /** Chunk requests this listener serves at once (default `MAX_INGEST_STREAMS`). */
  readonly maxStreams?: number;
  /** Check a refusal against the catalogue (`strictAnswer`, #705); default `FIN_STRICT_ERRORS=1`. */
  readonly strictErrors?: boolean;
  readonly log?: (message: string) => void;
  /** A test hook: a body's watch, once its streaming starts. */
  readonly onBody?: (session: string, watch: BodyWatch) => void;
}

interface WireError {
  readonly code: string;
  readonly message: string;
  /** Its details (an object; anything else is sent as `{}`). */
  readonly details?: unknown;
  readonly fix?: string | undefined;
}

const BASE = { "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" } as const;
const EXPOSED = "Ingest-Offset, Ingest-State";
const ALLOWED_HEADERS = "ingest-token, ingest-offset, ingest-chunk-hash, content-type";

const defaultEvery = (ms: number, f: () => void) => {
  const t = setInterval(f, ms);
  t.unref();
  return () => clearInterval(t);
};

/** The one header value of `name`, or `undefined` (absent, or sent more than once). */
function one(req: IncomingMessage, name: string): string | undefined {
  const v = req.headers[name];
  return typeof v === "string" ? v : undefined;
}

/** A strict decimal integer header (no sign, no leading zero, at most 2^53 − 1), or `undefined`. */
function decimal(v: string | undefined): number | undefined {
  if (v === undefined || !DECIMAL.test(v)) return undefined;
  const n = Number(v);
  return Number.isSafeInteger(n) ? n : undefined;
}

/** `/ingest/<sessionId>` → the id; `undefined` for any other target (a query, another segment, an escape). */
function sessionOf(url: string | undefined): string | undefined {
  if (url === undefined || !url.startsWith("/ingest/")) return undefined;
  const id = url.slice("/ingest/".length);
  return SESSION_ID.test(id) ? id : undefined;
}

export function makeIngestHttp(deps: IngestHttpDeps, policy: ListenerPolicy): IngestRequestHandler {
  const strict = deps.strictErrors ?? process.env.FIN_STRICT_ERRORS === "1";
  const now = deps.now ?? Date.now;
  const every = deps.every ?? defaultEvery;
  const maxStreams = deps.maxStreams ?? MAX_INGEST_STREAMS;
  let streams = 0;

  /** Sends an answer: `close` for one whose body was not read (the socket is not reused). */
  const send = (res: ServerResponse, status: number, cors: Record<string, string>, o: { readonly error?: WireError; readonly headers?: Record<string, string>; readonly close?: boolean } = {}) => {
    if (res.headersSent) return void res.destroy();
    let text = "";
    let code = status;
    if (o.error !== undefined) {
      const e = o.error;
      const raised = { status, body: { error: { code: e.code, message: e.message, details: typeof e.details === "object" && e.details !== null ? e.details : {}, ...(e.fix === undefined ? {} : { fix: e.fix }) } } };
      const a = strict ? strictAnswer(raised) : raised;
      code = a.status;
      text = wireJson(a.body);
    }
    const headers: Record<string, string> = { ...o.headers, ...BASE, ...cors, ...(o.close === true ? { Connection: "close" } : {}) };
    if (text !== "") headers["Content-Type"] = "application/json";
    if (code !== 204) headers["Content-Length"] = String(Buffer.byteLength(text));
    res.writeHead(code, headers);
    res.end(text);
  };

  const notFound = (res: ServerResponse, session: string, cors: Record<string, string>, close: boolean) =>
    send(res, 404, cors, { close, error: { code: "INGEST_NOT_FOUND", message: "no such upload session", details: { session }, fix: "Begin the upload again with `ingest.begin`; it resumes a session of the same file if one is open." } });

  const invalid = (res: ServerResponse, status: number, cors: Record<string, string>, reason: string, message: string, extra: Record<string, unknown> = {}) =>
    send(res, status, cors, { close: true, error: { code: "INVALID_REQUEST", message, details: { reason, ...extra } } });

  return (req, res, authorised, expectContinue) => {
    const host = one(req, "host");
    if (!hostAllowed(policy, host)) return send(res, 403, {}, { close: true, error: hostRefused() });
    const rawOrigin = one(req, "origin");
    if (!originAllowed(policy, rawOrigin)) return send(res, 403, {}, { close: true, error: originRefused() });
    const origin = rawOrigin === undefined ? undefined : normalOrigin(rawOrigin);
    const cors: Record<string, string> = origin === undefined ? {} : { "Access-Control-Allow-Origin": origin, Vary: "Origin", "Access-Control-Expose-Headers": EXPOSED };
    const method = (req.method ?? "GET").toUpperCase();
    const session = sessionOf(req.url);
    if (method === "OPTIONS") {
      // A preflight names no token: it is answered for the route's shape, never for a session.
      if (origin === undefined || session === undefined) return send(res, 404, {}, { close: true });
      return send(res, 204, cors, { headers: { "Access-Control-Allow-Methods": "PUT, HEAD", "Access-Control-Allow-Headers": ALLOWED_HEADERS, "Access-Control-Max-Age": String(PREFLIGHT_MAX_AGE_S) } });
    }
    if (method !== "PUT" && method !== "HEAD") return send(res, 405, cors, { close: true, headers: { Allow: "PUT, HEAD" } });
    const put = method === "PUT";
    const token = one(req, "ingest-token");
    const row = session === undefined || token === undefined ? undefined : deps.sessions.check(token, session);
    if (row === undefined) return notFound(res, session ?? "", cors, put);
    if (!deps.projectOpen(row.projectId)) {
      return send(res, 409, cors, { close: put, error: { code: "INGEST_PAUSED", message: "the project of this upload is closed", details: { projectId: row.projectId }, fix: "Open the project again; the upload goes on from where it stopped." } });
    }
    // The token checked out: the socket leaves the pre-upgrade pool (and its header timeout).
    authorised();
    const at = { "Ingest-Offset": String(row.offset) };
    if (!put) return send(res, 204, cors, { headers: { ...at, "Ingest-State": row.state } });
    if (row.state !== "open") {
      return send(res, 409, cors, { close: true, headers: { ...at, "Ingest-State": row.state }, error: { code: "INGEST_OFFSET", message: "every byte of this upload is there", details: { expected: row.offset } } });
    }
    if (!OCTET_STREAM.test(one(req, "content-type") ?? "")) return invalid(res, 415, cors, "contentType", "a chunk is `application/octet-stream`");
    const len = req.headers["transfer-encoding"] === undefined ? decimal(one(req, "content-length")) : undefined;
    if (len === undefined || len < 1) return invalid(res, 400, cors, "contentLength", "a chunk has a `Content-Length` of at least one byte");
    if (len > row.chunkBytes) return invalid(res, 413, cors, "chunkTooLarge", `a chunk is at most ${row.chunkBytes} bytes`, { limit: row.chunkBytes });
    const offset = decimal(one(req, "ingest-offset"));
    if (offset === undefined) return invalid(res, 400, cors, "offset", "`Ingest-Offset` is a decimal byte offset");
    if (offset !== row.offset) {
      return send(res, 409, cors, { close: true, headers: at, error: { code: "INGEST_OFFSET", message: "the upload is at another offset", details: { expected: row.offset }, fix: "Send the chunk at `Ingest-Offset`." } });
    }
    if (offset + len > row.bytes) return invalid(res, 413, cors, "pastEnd", "the chunk goes past the file's declared size", { limit: row.bytes - offset });
    const expected = Math.min(row.chunkBytes, row.bytes - offset);
    if (len !== expected) return invalid(res, 400, cors, "chunkLength", `this chunk is ${expected} bytes`, { expected });
    const hash = one(req, "ingest-chunk-hash");
    if (hash === undefined || !CHUNK_HASH.test(hash)) return invalid(res, 400, cors, "chunkHash", "`Ingest-Chunk-Hash` is `blake3:` and 64 lower-case hex digits");
    if (streams >= maxStreams) return send(res, 503, cors, { close: true, headers: { "Retry-After": "5" } });
    const release = deps.flights.take(row.id, row.device, () => req.destroy());
    if (release === "busy") return send(res, 409, cors, { close: true, error: { code: "INGEST_BUSY", message: "a chunk of this upload is already being sent", details: { session: row.id } } });
    if (release === "device") return send(res, 503, cors, { close: true, headers: { "Retry-After": "5" } });
    streams++;
    if (expectContinue) res.writeContinue();
    void receive({ req, res, cors, session: row.id, offset, len, hash, bytes: row.bytes, row })
      .catch((e: unknown) => {
        deps.log?.(`ingest: a chunk failed (${toFinError(e).code})`);
        send(res, 500, cors, { close: true, error: { code: "INTERNAL", message: "the server could not take this chunk" } });
      })
      .finally(async () => {
        streams--;
        release();
        // A session that ended while this request held its chunk (a cancel, a failure) could not
        // drop its staging then: it does now.
        await deps.sessions.discardEnded(row.id).catch(() => undefined);
      });
  };

  /** The chunk writer of a session, reopening its staging once when this process no longer holds it. */
  async function writerOf(row: Parameters<IngestHttpDeps["sessions"]["reopen"]>[0], offset: number, len: number, hash: string): Promise<IngestChunk> {
    try {
      return await deps.write(row.id, offset, len, hash);
    } catch (e) {
      if (toFinError(e).code !== "INGEST_NOT_FOUND") throw e;
      try {
        await deps.sessions.reopen(row);
      } catch (r) {
        // The staged file is shorter than the committed offset: the session cannot go on (a 409
        // would send the client back to the same offset for ever), it fails.
        if (toFinError(r).code === "INGEST_OFFSET") throw finError("IO_ERROR", "the staged upload is shorter than its committed offset", { op: "ingestResume" });
        throw r;
      }
      return deps.write(row.id, offset, len, hash);
    }
  }

  async function receive(c: {
    readonly req: IncomingMessage;
    readonly res: ServerResponse;
    readonly cors: Record<string, string>;
    readonly session: string;
    readonly offset: number;
    readonly len: number;
    readonly hash: string;
    readonly bytes: number;
    readonly row: Parameters<IngestHttpDeps["sessions"]["reopen"]>[0];
  }): Promise<void> {
    const { req, res, cors, session } = c;
    let chunk: IngestChunk;
    try {
      chunk = await writerOf(c.row, c.offset, c.len, c.hash);
    } catch (e) {
      return refuseWrite(res, cors, session, toFinError(e));
    }
    const watch = new BodyWatch(now(), deps.stallMs ?? INGEST_STALL_MS, deps.minRate ?? INGEST_MIN_RATE);
    deps.onBody?.(session, watch);
    let cut: "stall" | "slow" | undefined;
    const stop = every(WATCH_EVERY_MS, () => {
      const v = watch.check(now());
      if (v === undefined || cut !== undefined) return;
      cut = v;
      req.destroy();
    });
    let to: number;
    try {
      // A piece the writer refused (an unsupported type at offset 0) ends the chunk; the rest of
      // the body is read and dropped, still under the watch, so the client reads the answer
      // (closing on a body still coming would reset the connection under it).
      let refused: unknown;
      try {
        for await (const piece of req as AsyncIterable<Buffer>) {
          watch.got(piece.length, now());
          if (refused !== undefined) continue;
          try {
            for (let at = 0; at < piece.length; at += PIECE_MAX) await chunk.push(piece.subarray(at, Math.min(at + PIECE_MAX, piece.length)));
          } catch (e) {
            refused = e;
            await chunk.abort().catch(() => undefined);
          }
        }
      } catch {
        // The body was cut (the watch) or the client went: the partial chunk is discarded.
        await chunk.abort().catch(() => undefined);
        return void res.destroy();
      }
      if (refused !== undefined) {
        const err = toFinError(refused);
        if (err.code === "ASSET_TYPE_UNSUPPORTED") {
          await deps.sessions.end(session, "failed", { error: { code: err.code, message: "the file is of a type that cannot be added" } });
          return send(res, 415, cors, { close: true, error: { code: err.code, message: err.message, details: err.details } });
        }
        return refuseWrite(res, cors, session, err);
      }
      if (res.destroyed) {
        await chunk.abort().catch(() => undefined);
        return;
      }
      try {
        to = await chunk.end();
      } catch (e) {
        const err = toFinError(e);
        if (err.code === "INGEST_CHUNK_HASH") {
          return send(res, 422, cors, { headers: { "Ingest-Offset": String(c.offset) }, error: { code: err.code, message: "the chunk does not hash to `Ingest-Chunk-Hash`", details: { offset: c.offset }, fix: "Send the chunk again." } });
        }
        return refuseWrite(res, cors, session, err);
      }
    } finally {
      stop();
    }
    let state: "open" | "placing" | undefined;
    try {
      state = deps.sessions.chunkWritten(session, c.offset, to);
    } catch (e) {
      // fin-node has the chunk but the row's offset did not move: the two disagree, the session fails.
      return refuseWrite(res, cors, session, toFinError(e));
    }
    if (state === undefined) return notFound(res, session, cors, false);
    if (state === "open") return send(res, 204, cors, { headers: { "Ingest-Offset": String(to) } });
    send(res, 202, cors, { headers: { "Ingest-Offset": String(to), "Ingest-State": "placing" } });
    deps.onPlacing?.(session);
  }

  /** A write fin-node refused: the statuses the route answers; a poisoned session fails. */
  async function refuseWrite(res: ServerResponse, cors: Record<string, string>, session: string, err: ReturnType<typeof toFinError>): Promise<void> {
    if (err.code === "INGEST_BUSY") return send(res, 409, cors, { close: true, error: { code: err.code, message: "a chunk of this upload is already being sent", details: { session } } });
    if (err.code === "INGEST_OFFSET") return send(res, 409, cors, { close: true, error: { code: err.code, message: "the upload is at another offset", details: err.details } });
    if (err.code === "INGEST_NOT_FOUND") return notFound(res, session, cors, true);
    if (err.code === "INVALID_REQUEST") return send(res, 400, cors, { close: true, error: { code: err.code, message: err.message, details: err.details } });
    // A failed file operation poisons the session (Task 2): it takes only a discard.
    deps.log?.(`ingest: a chunk's write failed (${err.code}); the upload fails`);
    await deps.sessions.end(session, "failed", { error: { code: err.code, message: "the server could not write the upload" } });
    send(res, 500, cors, { close: true, error: { code: "INTERNAL", message: "the server could not write this chunk" } });
  }
}
