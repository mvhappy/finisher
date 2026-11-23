/**
 * The browser's RPC client (#317, arch D49): `ClientRpc` over one WebSocket to `/rpc`, speaking
 * the wire `fin` speaks (`wire.ts`). It is what sub-project 9 ships and what the harness runs.
 *
 * - **Connection.** Opened on the first call. It offers one `finisher.v<n>` per version of the
 *   client's range and `finisher.ticket.<ticket>`, the ticket from the embedder's `ticket()`
 *   (the page never holds a credential); the server answers the highest version it speaks.
 *   A browser cannot read a refused upgrade (an `error` and an abnormal `close`, no status or
 *   body), so when the socket fails before it opens the client asks the same origin's plain
 *   `/rpc` over HTTP, which answers 426 with `{protocol: {min, max}}`: a range that meets none
 *   of the client's versions is `PROTOCOL_MISMATCH {serverRange, clientRange}`; anything else
 *   (no answer, a range that meets the client's) is a `TransportError`.
 * - **After a close** every open call and stream fails with a `TransportError`; the next call
 *   opens a new socket with a new ticket. Nothing is replayed: `PreviewSession` owns re-snapshot
 *   and backoff.
 * - **Streams** (`opsSubscribe`, `patchesSubscribe`) acknowledge a chunk once the consumer took
 *   its last value and asks for more (back-pressure reaches the server), end on a clean `Exit`,
 *   throw the `FinErrorLike` of a failed one, and on `signal` (or a consumer that stops) end and
 *   send `Interrupt`.
 * - **Unknown frames** are skipped and counted (`stats().skipped`, arch D39).
 */
import type { ClientRpc, FinErrorLike } from "../session/rpc.ts";
import { finError } from "../session/rpc.ts";
import {
  CLIENT_PROTOCOL,
  decodeFrames,
  encodeAck,
  encodeInterrupt,
  encodeRequest,
  type ExitEncoded,
  exitResult,
  PROTOCOL_PREFIX,
  type ProtocolRange,
  TICKET_PREFIX,
  TransportError,
} from "./wire.ts";

/** What the client uses of a WebSocket (the WHATWG API; tests pass a double). */
export interface WebSocketLike {
  readonly protocol: string;
  binaryType: string;
  send(data: string): void;
  close(): void;
  addEventListener(type: "open" | "error" | "close" | "message", listener: (event: Event) => void): void;
}
export type WebSocketConstructor = new (url: string, protocols: string[]) => WebSocketLike;

export interface ConnectOptions {
  /** The server's `/rpc` as a `ws:` or `wss:` URL. */
  readonly url: string;
  /** A fresh one-time ticket (`auth.ticket`), minted by the embedder for each socket. */
  readonly ticket: () => Promise<string>;
  /** Default the global `WebSocket`. */
  readonly WebSocket?: WebSocketConstructor;
  /** For the HTTP check after a failed open; default the global `fetch`. */
  readonly fetch?: (url: string, init: RequestInit) => Promise<Response>;
  /** The versions offered (default `CLIENT_PROTOCOL`, the contracts' `PROTOCOL_MIN..PROTOCOL_VERSION`). */
  readonly protocol?: ProtocolRange;
}

export interface WireClient extends ClientRpc {
  /** `skipped`: frames of an unknown `_tag`; `protocol`: the open socket's subprotocol, if one is open. */
  stats(): { skipped: number; protocol: string | undefined };
  /** Closes the socket; every later call fails with a `TransportError`. */
  close(): void;
}

interface Call {
  chunk?(values: ReadonlyArray<unknown>): void;
  exit(exit: ExitEncoded): void;
  lost(error: TransportError): void;
}

/** One socket and the calls running on it. */
class Connection {
  readonly #ws: WebSocketLike;
  readonly #calls = new Map<string, Call>();
  readonly #onSkipped: (n: number) => void;
  readonly #onLost: () => void;
  #next = 1;
  #lost: TransportError | undefined;

  constructor(ws: WebSocketLike, onSkipped: (n: number) => void, onLost: () => void) {
    this.#ws = ws;
    this.#onSkipped = onSkipped;
    this.#onLost = onLost;
    ws.binaryType = "arraybuffer";
    ws.addEventListener("message", (e) => this.#message((e as MessageEvent).data));
    ws.addEventListener("close", () => this.#fail(new TransportError("the connection to the server closed")));
  }

  get protocol(): string {
    return this.#ws.protocol;
  }

  /** Sends a `Request`; its id. On a lost connection `call.lost` runs (asynchronously). */
  start(tag: string, payload: unknown, call: Call): string {
    const id = String(this.#next++);
    const lost = this.#lost;
    if (lost !== undefined) {
      queueMicrotask(() => call.lost(lost));
      return id;
    }
    this.#calls.set(id, call);
    this.#send(encodeRequest(id, tag, payload));
    return id;
  }

  ack(id: string): void {
    if (this.#calls.has(id)) this.#send(encodeAck(id));
  }

  /** Stops a call: its later frames are dropped. */
  interrupt(id: string): void {
    if (this.#calls.delete(id)) this.#send(encodeInterrupt(id));
  }

  close(): void {
    this.#fail(new TransportError("the client was closed"));
  }

  #send(text: string): void {
    try {
      this.#ws.send(text);
    } catch (e) {
      this.#fail(new TransportError(`the connection to the server failed: ${String(e)}`));
    }
  }

  #message(data: unknown): void {
    const text = typeof data === "string" ? data : data instanceof ArrayBuffer ? new TextDecoder().decode(data) : undefined;
    if (text === undefined) return this.#fail(new TransportError("the server sent a frame that is not text"));
    let decoded: ReturnType<typeof decodeFrames>;
    try {
      decoded = decodeFrames(text);
    } catch (e) {
      return this.#fail(new TransportError(`the server broke the protocol: ${(e as Error).message}`));
    }
    if (decoded.skipped > 0) this.#onSkipped(decoded.skipped);
    for (const frame of decoded.frames) {
      switch (frame._tag) {
        case "Chunk":
          this.#calls.get(frame.requestId)?.chunk?.(frame.values);
          break;
        case "Exit": {
          const call = this.#calls.get(frame.requestId);
          this.#calls.delete(frame.requestId);
          call?.exit(frame.exit);
          break;
        }
        case "Pong":
          break;
        case "Defect":
        case "ClientProtocolError":
          return this.#fail(new TransportError(`the server ended the connection (${frame._tag})`));
      }
    }
  }

  #fail(error: TransportError): void {
    if (this.#lost !== undefined) return;
    this.#lost = error;
    const calls = [...this.#calls.values()];
    this.#calls.clear();
    try {
      this.#ws.close();
    } catch {
      // Already closing.
    }
    this.#onLost();
    for (const call of calls) call.lost(error);
  }
}

const meets = (a: ProtocolRange, b: ProtocolRange): boolean => Math.max(a.min, b.min) <= Math.min(a.max, b.max);
const isRange = (v: unknown): v is ProtocolRange =>
  typeof v === "object" && v !== null && Number.isSafeInteger((v as ProtocolRange).min) && Number.isSafeInteger((v as ProtocolRange).max);

/** `/rpc` over HTTP(S): the same origin as the WebSocket's. */
function httpUrl(wsUrl: string): string {
  const u = new URL(wsUrl);
  u.protocol = u.protocol === "wss:" ? "https:" : "http:";
  return u.href;
}

/** `promise`'s value, or `undefined` once `signal` aborts first. */
function untilAborted<T>(promise: Promise<T>, signal: AbortSignal): Promise<T | undefined> {
  return new Promise((resolve, reject) => {
    const onAbort = (): void => resolve(undefined);
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(
      (v) => (signal.removeEventListener("abort", onAbort), resolve(v)),
      (e: unknown) => (signal.removeEventListener("abort", onAbort), reject(e)),
    );
  });
}

export function connect(opts: ConnectOptions): WireClient {
  const range = opts.protocol ?? CLIENT_PROTOCOL;
  const Ctor: WebSocketConstructor = opts.WebSocket ?? (globalThis.WebSocket as unknown as WebSocketConstructor);
  const fetchFn = opts.fetch ?? ((url, init) => globalThis.fetch(url, init));
  let current: Promise<Connection> | undefined;
  let live: Connection | undefined;
  let closed = false;
  let skipped = 0;

  /** Why the socket did not open: a protocol mismatch the HTTP check shows, else a transport failure. */
  const refusal = async (): Promise<FinErrorLike | TransportError> => {
    const failed = new TransportError(`the connection to ${opts.url} did not open`);
    try {
      const res = await fetchFn(httpUrl(opts.url), { method: "GET", cache: "no-store" });
      if (res.status !== 426) return failed;
      const server: unknown = ((await res.json()) as { protocol?: unknown } | null)?.protocol;
      if (!isRange(server) || meets(server, range)) return failed;
      return finError(
        "PROTOCOL_MISMATCH",
        `the server speaks protocol ${server.min} to ${server.max}, this client ${range.min} to ${range.max}`,
        { serverRange: { min: server.min, max: server.max }, clientRange: { min: range.min, max: range.max } },
        "update the app or the server so that both speak a common protocol version",
      );
    } catch {
      return failed;
    }
  };

  const open = async (onLost: () => void): Promise<Connection> => {
    const ticket = await opts.ticket();
    if (closed) throw new TransportError("the client was closed");
    const offers: string[] = [];
    for (let v = range.min; v <= range.max; v++) offers.push(`${PROTOCOL_PREFIX}${v}`);
    offers.push(`${TICKET_PREFIX}${ticket}`);
    let ws: WebSocketLike;
    try {
      ws = new Ctor(opts.url, offers);
    } catch (e) {
      throw new TransportError(`the connection to ${opts.url} could not start: ${String(e)}`);
    }
    const opened = new Promise<boolean>((resolve) => {
      ws.addEventListener("open", () => resolve(true));
      ws.addEventListener("error", () => resolve(false));
      ws.addEventListener("close", () => resolve(false));
    });
    const conn: Connection = new Connection(
      ws,
      (n) => (skipped += n),
      () => {
        if (live === conn) live = undefined;
        onLost();
      },
    );
    if (!(await opened)) {
      conn.close();
      throw await refusal();
    }
    if (closed) {
      conn.close();
      throw new TransportError("the client was closed");
    }
    live = conn;
    return conn;
  };

  const connection = (): Promise<Connection> => {
    if (closed) return Promise.reject(new TransportError("the client was closed"));
    if (current === undefined) {
      const p: Promise<Connection> = open(() => {
        if (current === p) current = undefined;
      });
      current = p;
      p.catch(() => {
        if (current === p) current = undefined;
      });
    }
    return current;
  };

  const call = async <T>(tag: string, payload: unknown): Promise<T> => {
    const conn = await connection();
    return new Promise<T>((resolve, reject) => {
      conn.start(tag, payload, {
        exit: (exit) => {
          const r = exitResult(exit);
          if (r.ok) resolve(r.value as T);
          else reject(r.error);
        },
        lost: reject,
      });
    });
  };

  async function* stream<T>(tag: string, payload: unknown, signal: AbortSignal): AsyncGenerator<T> {
    if (signal.aborted) return;
    const conn = await untilAborted(connection(), signal);
    if (conn === undefined) return;
    type Item = { values: ReadonlyArray<unknown> } | { exit: ExitEncoded } | { error: TransportError };
    const queue: Item[] = [];
    let wake: (() => void) | undefined;
    const push = (item: Item): void => {
      queue.push(item);
      wake?.();
    };
    const id = conn.start(tag, payload, { chunk: (values) => push({ values }), exit: (exit) => push({ exit }), lost: (error) => push({ error }) });
    const onAbort = (): void => wake?.();
    signal.addEventListener("abort", onAbort);
    let ended = false;
    try {
      for (;;) {
        if (signal.aborted) return;
        const next = queue.shift();
        if (next === undefined) {
          await new Promise<void>((resolve) => (wake = resolve));
          wake = undefined;
          continue;
        }
        if ("values" in next) {
          for (const v of next.values) {
            yield v as T;
            if (signal.aborted) return;
          }
          // The consumer took the chunk's last value and asks for more.
          conn.ack(id);
          continue;
        }
        ended = true;
        if ("error" in next) throw next.error;
        const r = exitResult(next.exit);
        if (r.ok) return;
        throw r.error;
      }
    } finally {
      signal.removeEventListener("abort", onAbort);
      if (!ended) conn.interrupt(id);
    }
  }

  return {
    serverHello: (params) => call("server.hello", params.protocol === undefined ? { ...params, protocol: { min: range.min, max: range.max } } : params),
    projectList: (params) => call("project.list", params),
    projectOpen: (params) => call("project.open", params),
    projectCreate: (params) => call("project.create", params),
    snapshotGet: (params) => call("snapshot.get", params),
    txCommit: (params) => call("tx.commit", params),
    mediaUrl: (params) => call("media.url", params),
    mediaPreviewFrames: (params) => call("media.previewFrames", params),
    opsSubscribe: (params, signal) => stream("ops.subscribe", params, signal),
    patchesSubscribe: (params, signal) => stream("patches.subscribe", params, signal),
    stats: () => ({ skipped, protocol: live?.protocol }),
    close: () => {
      closed = true;
      live?.close();
      live = undefined;
      current = undefined;
    },
  };
}
