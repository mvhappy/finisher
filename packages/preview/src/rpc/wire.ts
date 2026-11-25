/**
 * The RPC wire (#317, arch D49): the NDJSON frames of Effect RPC that `finisherd` speaks on
 * `/rpc` (`RpcSerialization.layerNdjson`), encoded and decoded by hand so that a page loads
 * nothing of Effect. `fin` speaks the same frames in Rust; both are tested against the captured
 * fixtures `crates/fin/tests/fixtures/rpc/*.ndjson` (`test/wire.test.ts`).
 *
 * Client to server: `Request {id, tag, payload, headers}`, `Ack {requestId}` after each stream
 * chunk the consumer took, `Interrupt {requestId}` to stop a call. Server to client: `Chunk
 * {requestId, values}`, `Exit {requestId, exit}`, `Pong`, and the connection-wide `Defect` and
 * `ClientProtocolError`. A frame of another `_tag` is skipped and counted, and an unknown field
 * is ignored (arch D39: readers skip members they do not know).
 */
import { finError, type FinErrorLike } from "../session/rpc.ts";

/**
 * The protocol range this client speaks: `PROTOCOL_MIN..PROTOCOL_VERSION` of
 * `@finisher/contracts` (copied: the page imports the contracts' types only; a test checks the
 * values are the contracts').
 */
export const CLIENT_PROTOCOL: ProtocolRange = { min: 2, max: 2 };
/** `WS_PROTOCOL_PREFIX`: a version's subprotocol is `finisher.v<n>`. */
export const PROTOCOL_PREFIX = "finisher.v";
/** `WS_TICKET_PREFIX`: the ticket rides as the subprotocol `finisher.ticket.<ticket>`. */
export const TICKET_PREFIX = "finisher.ticket.";

export interface ProtocolRange {
  readonly min: number;
  readonly max: number;
}

export type ExitEncoded =
  | { readonly _tag: "Success"; readonly value: unknown }
  | { readonly _tag: "Failure"; readonly cause: ReadonlyArray<unknown> };

export type ServerFrame =
  | { readonly _tag: "Chunk"; readonly requestId: string; readonly values: ReadonlyArray<unknown> }
  | { readonly _tag: "Exit"; readonly requestId: string; readonly exit: ExitEncoded }
  | { readonly _tag: "Pong" }
  | { readonly _tag: "Defect"; readonly defect: unknown }
  | { readonly _tag: "ClientProtocolError"; readonly error: unknown };

/** A frame that is not the wire's (not JSON, not an object, a known frame without its fields). */
export class WireError extends Error {
  readonly name = "WireError";
}

/** A connection or call that failed below the RPC layer: no `code`, so callers may retry. */
export class TransportError extends Error {
  readonly name = "TransportError";
}

const line = (frame: object): string => `${JSON.stringify(frame)}\n`;

/** A `Request` frame; its keys in the order `fin` writes them (byte-equal to the fixtures). */
export function encodeRequest(id: string, tag: string, payload: unknown): string {
  return line({ _tag: "Request", id, tag, payload, headers: [] });
}

export function encodeAck(requestId: string): string {
  return line({ _tag: "Ack", requestId });
}

export function encodeInterrupt(requestId: string): string {
  return line({ _tag: "Interrupt", requestId });
}

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const requestIdOf = (f: Record<string, unknown>): string => {
  const id = f.requestId;
  if (typeof id === "string") return id;
  if (typeof id === "number" && Number.isSafeInteger(id)) return String(id);
  throw new WireError(`a ${String(f._tag)} frame without a requestId`);
};

function decodeExit(v: unknown): ExitEncoded {
  if (isObject(v) && v._tag === "Success") return { _tag: "Success", value: v.value };
  if (isObject(v) && v._tag === "Failure") {
    // A cause is an array of reasons, or (as `fin` reads it, `client.rs` `failure`) one reason.
    if (Array.isArray(v.cause)) return { _tag: "Failure", cause: v.cause };
    if (isObject(v.cause)) return { _tag: "Failure", cause: [v.cause] };
  }
  throw new WireError("an Exit frame without a Success or Failure exit");
}

/** One frame, or `undefined` for a frame of a `_tag` this client does not know. */
function decodeFrame(f: Record<string, unknown>): ServerFrame | undefined {
  switch (f._tag) {
    case "Chunk":
      if (!Array.isArray(f.values)) throw new WireError("a Chunk frame without values");
      return { _tag: "Chunk", requestId: requestIdOf(f), values: f.values };
    case "Exit":
      return { _tag: "Exit", requestId: requestIdOf(f), exit: decodeExit(f.exit) };
    case "Pong":
      return { _tag: "Pong" };
    case "Defect":
      return { _tag: "Defect", defect: f.defect };
    case "ClientProtocolError":
      return { _tag: "ClientProtocolError", error: f.error };
    default:
      if (typeof f._tag !== "string") throw new WireError("a frame without a _tag");
      return undefined;
  }
}

/** The frames of one WebSocket message (NDJSON: one frame per line); throws `WireError`. */
export function decodeFrames(text: string): { frames: ServerFrame[]; skipped: number } {
  const frames: ServerFrame[] = [];
  let skipped = 0;
  for (const raw of text.split("\n")) {
    if (raw.trim().length === 0) continue;
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      throw new WireError("a frame that is not JSON");
    }
    if (!isObject(parsed)) throw new WireError("a frame that is not an object");
    const frame = decodeFrame(parsed);
    if (frame === undefined) skipped++;
    else frames.push(frame);
  }
  return { frames, skipped };
}

/** The fix of every `INTERNAL` this client raises for the server (as `fin`'s). */
const REPORT = "report this as a bug in finisherd";

/**
 * A `FinError` as `FinErrorLike` (`{code, message, details, fix?, class?}`, the server's stamped
 * class kept, #323 Task 3b); without a code, `INTERNAL`.
 */
function finErrorOf(e: unknown): FinErrorLike {
  if (!isObject(e) || typeof e.code !== "string") return finError("INTERNAL", "the server failed without an error code", { error: e ?? null }, REPORT);
  const details = isObject(e.details) ? e.details : {};
  const message = typeof e.message === "string" ? e.message : e.code;
  const error = finError(e.code, message, details, typeof e.fix === "string" ? e.fix : undefined);
  return typeof e.class === "string" ? { ...error, class: e.class } : error;
}

/**
 * The `INTERNAL` of a connection-wide `Defect` or `ClientProtocolError` frame (as `fin`,
 * `client_stream.rs`, `client.rs`): the server's bug or a frame it could not read, not a
 * transport failure a session would retry.
 */
export function connectionError(frame: Extract<ServerFrame, { _tag: "Defect" | "ClientProtocolError" }>): FinErrorLike {
  return frame._tag === "Defect"
    ? finError("INTERNAL", "the server reported a protocol defect", { defect: frame.defect ?? null }, REPORT)
    : finError("INTERNAL", "the server rejected a frame from this client", { error: frame.error ?? null }, REPORT);
}

/**
 * A call's result: the value of a `Success`; for a `Failure`, as `fin` reads it
 * (`crates/fin/src/client.rs` `failure`): the first `Fail` (its `FinError`, or `INTERNAL` without
 * a code), else a `Die` as `INTERNAL`. A cause of interrupts only is a `TransportError` where
 * `fin` says `CANCELLED`: a page sees one when the server stops the call (it is stopping, or the
 * connection is going), which `PreviewSession` must answer by reconnecting, and an uncoded error
 * is what it retries.
 */
export function exitResult(exit: ExitEncoded): { ok: true; value: unknown } | { ok: false; error: FinErrorLike | TransportError } {
  if (exit._tag === "Success") return { ok: true, value: exit.value };
  const causes = exit.cause.filter(isObject);
  const fail = causes.find((c) => c._tag === "Fail");
  if (fail !== undefined) return { ok: false, error: finErrorOf(fail.error) };
  const die = causes.find((c) => c._tag === "Die");
  if (die !== undefined) return { ok: false, error: finError("INTERNAL", "the server crashed while handling the request", { defect: die.defect ?? null }, REPORT) };
  if (causes.some((c) => c._tag === "Interrupt")) return { ok: false, error: new TransportError("the server interrupted the call") };
  return { ok: false, error: new TransportError("the server broke the protocol: a failure without a reason") };
}
