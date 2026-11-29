/**
 * The RPC surface the preview engine needs (6F Task 11). `PreviewRpc` is an interface: the
 * package ships its own client over the wire `fin` speaks (`../rpc/ws-client.ts`, #317), which
 * the test harness runs over a ticketed WebSocket (ticket minted by the test runner through
 * `auth.ticket`) and sub-project 9 ships; tests pass a fake. `ClientRpc` is the wider surface a
 * client page needs beside it (connect, open, edit, patches, server frames). Payloads and results
 * are the contracts' types (`@finisher/contracts`, types only: nothing of Effect is loaded here).
 *
 * Failures are thrown as `FinErrorLike` objects `{code, message, details, fix?, class?}` (what the
 * RPC client decodes a `FinError` to, and the client's own `SERVER_TIMEOUT` for a unary call
 * that got no answer in time, `INTERNAL` for a server fault). Anything thrown without a string
 * `code` is a transport failure (a socket that did not open, closed or broke the protocol, a call
 * the server interrupted), which the session treats as retryable.
 *
 * Seam for 6F Task 5 (fonts): add `fontsUrl(payload: FontsUrlPayload)` here and a `{fontsSha256}`
 * member to `CapTarget` (`cap-urls.ts`); `CapUrls` mints through its `mint` option
 * (`CapUrlsOptions`, `cap-urls.ts`), so nothing else in the pool changes.
 */
import type { CommittedTx, PatchRecord, ProxyCodec, ProxyTier } from "@finisher/core-types";
import type { PcmAnswerLike } from "../audio/sources.ts";
import type {
  JobsWatchPayload,
  JobWatchEventSchema,
  MediaPcmPayload,
  MediaProxyPayload,
  MediaPreviewFramesPayload,
  MediaPreviewFramesSuccess,
  MediaSvgVerdictPayload,
  MediaSvgVerdictSuccess,
  MediaTemplateVerdictPayload,
  MediaTemplateVerdictSuccess,
  MediaUrlPayload,
  MediaUrlSuccess,
  OpsSubscribePayload,
  PresenceItem,
  PresenceSubscribePayload,
  PresenceUpdatePayload,
  PresenceUpdateSuccess,
  ProjectCreatePayload,
  ProjectListPayload,
  ProjectListSuccess,
  ProjectOpenPayload,
  ProjectRefSuccess,
  ServerHelloPayload,
  ServerHelloSuccess,
  SnapshotGetPayload,
  SnapshotGetSuccess,
  TxCommitPayload,
  TxGetPayload,
  TxGetSuccess,
} from "@finisher/contracts";

export type SnapshotGetParams = typeof SnapshotGetPayload.Type;
export type SnapshotGetResult = typeof SnapshotGetSuccess.Type;
export type OpsSubscribeParams = typeof OpsSubscribePayload.Type;
export type MediaUrlParams = typeof MediaUrlPayload.Type;
export type MediaUrlResult = typeof MediaUrlSuccess.Type;
export type ServerHelloParams = typeof ServerHelloPayload.Type;
export type ServerHelloResult = typeof ServerHelloSuccess.Type;
export type ProjectListParams = typeof ProjectListPayload.Type;
export type ProjectListResult = typeof ProjectListSuccess.Type;
export type ProjectOpenParams = typeof ProjectOpenPayload.Type;
export type ProjectCreateParams = typeof ProjectCreatePayload.Type;
export type ProjectRefResult = typeof ProjectRefSuccess.Type;
/** `generation` is required: the one read with the snapshot the tx was made against. */
export type TxCommitParams = typeof TxCommitPayload.Type;
export type TxGetParams = typeof TxGetPayload.Type;
/** `tx.get`'s answer as the wire carries it (#571): `{kind: "committed", record}`, `{kind: "setAside", setAside}` or `{kind: "unseen"}`. */
export type TxGetWire = typeof TxGetSuccess.Encoded;
export type MediaPreviewFramesParams = typeof MediaPreviewFramesPayload.Type;
export type MediaProxyParams = typeof MediaProxyPayload.Type;
/**
 * The fields of a `media.proxy` answer the decoder pool reads (6F Task 13). `MediaProxySuccess`
 * is pinned as an encoded answer in the contracts, so its schema type is opaque here.
 */
export interface MediaProxyResult {
  readonly asset: string;
  readonly tier: ProxyTier;
  readonly codec: ProxyCodec;
  readonly key: string;
  readonly state: "ready" | "making";
  readonly job?: string | null;
}
export type JobsWatchParams = typeof JobsWatchPayload.Type;
export type MediaPcmParams = typeof MediaPcmPayload.Type;
/** One `jobs.watch` item as the wire carries it (the job's view under `jobView`, #571). */
export type JobWatchEvent = typeof JobWatchEventSchema.Encoded;
/** Untyped in the contracts (`{timeline, rev, frames: [{at, key, file, plan, …}], …}`, `media.ts`). */
export type MediaPreviewFramesResult = typeof MediaPreviewFramesSuccess.Type;
export type MediaTemplateVerdictParams = typeof MediaTemplateVerdictPayload.Type;
export type MediaTemplateVerdictResult = typeof MediaTemplateVerdictSuccess.Type;
export type MediaSvgVerdictParams = typeof MediaSvgVerdictPayload.Type;
export type MediaSvgVerdictResult = typeof MediaSvgVerdictSuccess.Type;

/**
 * `{code, message, details, fix?, class?}`: the shape of every error the server and `fin-wasm`
 * give. `class` is the one the server stamped from its catalogue (#323 Task 3b): what to do about
 * a code this page does not know.
 */
export interface FinErrorLike {
  readonly code: string;
  readonly message: string;
  readonly details?: unknown;
  readonly fix?: string;
  readonly class?: string;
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
  /** `media.proxy`: a proxy's cache entry, or the job making it (`wait: false`; 6F Task 13). */
  mediaProxy(params: MediaProxyParams): Promise<MediaProxyResult>;
  /** `jobs.watch {ids}`: each job's view, then its events, as `opsSubscribe` streams; `signal` ends it. */
  jobsWatch(params: JobsWatchParams, signal: AbortSignal): AsyncIterable<JobWatchEvent>;
  /** `media.pcm`: an audio-only asset's `pcm48` entry, or the job making it (`wait: false`; 6F Tasks 14, 16). */
  mediaPcm(params: MediaPcmParams): Promise<PcmAnswerLike>;
  /** `media.previewFrames`: server-rendered frames (6F Decision 22), the server-frames provider's source. */
  mediaPreviewFrames(params: MediaPreviewFramesParams): Promise<MediaPreviewFramesResult>;
  /** `media.templateVerdict`: the look's listing of a Lottie template, before the Lottie worker draws it (6F Task 17; `side` starts a sized check). */
  mediaTemplateVerdict(params: MediaTemplateVerdictParams): Promise<MediaTemplateVerdictResult>;
  /** `media.svgVerdict`: the `media.svgCheck` verdict of an SVG asset's current bytes, before the raster worker draws it (6F Decision 16, #860; a miss starts a check). */
  mediaSvgVerdict(params: MediaSvgVerdictParams): Promise<MediaSvgVerdictResult>;
  /** `fonts.url`: a capability URL for a font file the project pins (6F Task 5; the Lottie worker's text slots, Task 9). */
  fontsUrl(params: { readonly projectId: string; readonly sha256: string; readonly branch?: string }): Promise<MediaUrlResult>;
}

/**
 * A client page's RPC surface (#317): `PreviewRpc` and what connecting, opening and editing
 * need. `serverHello` states the client's protocol range when `params.protocol` is absent.
 * `patchesSubscribe` (arch D50, #320) follows the same rules as `opsSubscribe`.
 */
export interface ClientRpc extends PreviewRpc {
  serverHello(params: ServerHelloParams): Promise<ServerHelloResult>;
  projectList(params: ProjectListParams): Promise<ProjectListResult>;
  projectOpen(params: ProjectOpenParams): Promise<ProjectRefResult>;
  projectCreate(params: ProjectCreateParams): Promise<ProjectRefResult>;
  txCommit(params: TxCommitParams): Promise<CommittedTx>;
  /** What became of a tx on its branch's current history (`PendingQueue`, a sent edit across a rewind). */
  txGet(params: TxGetParams): Promise<TxGetWire>;
  patchesSubscribe(params: OpsSubscribeParams, signal: AbortSignal): AsyncIterable<PatchRecord>;
  /** `presence.subscribe` (arch D50, #321): the project's senders, as `opsSubscribe` streams; `Presence` (`presence.ts`) reads it. */
  presenceSubscribe(params: typeof PresenceSubscribePayload.Type, signal: AbortSignal): AsyncIterable<typeof PresenceItem.Encoded>;
  /** `presence.update`: the caller's state on a branch (an empty one clears it); never queued by the server. */
  presenceUpdate(params: typeof PresenceUpdatePayload.Encoded): Promise<typeof PresenceUpdateSuccess.Type>;
}
