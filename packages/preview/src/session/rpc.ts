/**
 * The RPC surface the preview engine needs (6F Task 11). `PreviewRpc` is an interface: the test
 * harness passes an Effect RPC client over `ws` (ticket minted by the test runner through
 * `auth.ticket`), sub-project 9 passes its own. Payloads and results are the contracts' types
 * (`@finisher/contracts`, types only: nothing of Effect is loaded here).
 *
 * Failures are thrown as `FinErrorLike` objects `{code, message, details, fix?}` (what the
 * RPC client decodes a `FinError` to). Anything thrown without a string `code` is a transport
 * failure (a closed socket, a timeout in the client), which the session treats as retryable.
 *
 * Seam for 6F Task 5 (fonts): add `fontsUrl(payload: FontsUrlPayload)` here and a `{fontsSha256}`
 * member to `CapTarget` (`cap-urls.ts`); `CapUrls` mints through its `mint` option
 * (`CapUrlsOptions`, `cap-urls.ts`), so nothing else in the pool changes.
 */
import type { CommittedTx } from "@finisher/core-types";
import type { MediaUrlPayload, MediaUrlSuccess, SnapshotGetPayload, SnapshotGetSuccess, OpsSubscribePayload } from "@finisher/contracts";

export type SnapshotGetParams = typeof SnapshotGetPayload.Type;
export type SnapshotGetResult = typeof SnapshotGetSuccess.Type;
export type OpsSubscribeParams = typeof OpsSubscribePayload.Type;
export type MediaUrlParams = typeof MediaUrlPayload.Type;
export type MediaUrlResult = typeof MediaUrlSuccess.Type;

/** `{code, message, details, fix?}`: the shape of every error the server and `fin-wasm` give. */
export interface FinErrorLike {
  readonly code: string;
  readonly message: string;
  readonly details?: unknown;
  readonly fix?: string;
}

export function isFinError(e: unknown): e is FinErrorLike {
  return typeof e === "object" && e !== null && typeof (e as { code?: unknown }).code === "string";
}

export function finError(code: string, message: string, details: Record<string, unknown> = {}, fix?: string): FinErrorLike {
  return fix === undefined ? { code, message, details } : { code, message, details, fix };
}

export interface PreviewRpc {
  snapshotGet(params: SnapshotGetParams): Promise<SnapshotGetResult>;
  /**
   * `ops.subscribe`: every committed record after `fromRev`, once, in order. The iterable ends
   * normally when the server ends the stream (a lag, a close) and throws the `FinError` it
   * ended with (`HISTORY_REWOUND`, `ENGINE_CLOSED`) or a transport error. `signal` aborts it.
   */
  opsSubscribe(params: OpsSubscribeParams, signal: AbortSignal): AsyncIterable<CommittedTx>;
  mediaUrl(params: MediaUrlParams): Promise<MediaUrlResult>;
}
