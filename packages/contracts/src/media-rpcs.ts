// The `media.*` RPCs of `FinRpcs`, spread into it (`rpc.ts`) so that file stays small; their
// rules are in `scopes.ts`, their payloads in `media.ts` (6C's audio ones in `audio.ts`, 6E's
// render in `render.ts`).
import { Rpc } from "effect/rpc";
import { Schema } from "effect";
import { MediaListenPayload, MediaListenSuccess, MediaPcmPayload, MediaPcmSuccess, MediaWaveformPayload, MediaWaveformSuccess } from "./audio.ts";
import { FinError } from "./errors.ts";
import { MediaFramesPayload, MediaFramesSuccess } from "./media-frames.ts";
import { MediaRenderPayload, MediaRenderSuccess, MediaTemplatesPayload, MediaTemplatesSuccess } from "./render.ts";
import { AssetReprobePayload, AssetReprobeSuccess, MediaCacheGcPayload, MediaCacheGcSuccess, MediaCacheStatusSuccess, MediaCapabilitiesSuccess, MediaLookPayload, MediaLookSuccess, MediaMatteEncodePayload, MediaMatteEncodeSuccess, MediaPreviewFramesPayload, MediaPreviewFramesSuccess, MediaProbeDeepPayload, MediaProbeDeepSuccess, MediaProxyPayload, MediaProxyStatusPayload, MediaProxyStatusSuccess, MediaProxySuccess, MediaThumbsPayload, MediaThumbsSuccess, MediaUrlPayload, MediaUrlSuccess } from "./media.ts";
import { AssetHashPayload, AssetHashSuccess, AssetRelinkPayload, AssetRelinkSuccess, FontsUrlPayload, MediaFolderMapPayload, MediaFolderMapSuccess, MediaSvgVerdictPayload, MediaSvgVerdictSuccess } from "./media.ts";

export const MEDIA_RPCS = [
  /** Plan 6A Task 13: looks at a timeline, and what this machine's media worker can do. */
  Rpc.make("media.look", { payload: MediaLookPayload, success: MediaLookSuccess, error: FinError }),
  /** 6E Task 30: `requalify` checks the hardware encoders' export quality again (`fin media caps --requalify`). */
  Rpc.make("media.capabilities", { payload: Schema.Struct({ requalify: Schema.optional(Schema.Boolean) }), success: MediaCapabilitiesSuccess, error: FinError }),
  /** 6B-1 Task 13: the media cache's status, and an eviction down to the cap or lower. */
  Rpc.make("media.cache.status", { payload: Schema.Struct({}), success: MediaCacheStatusSuccess, error: FinError }),
  Rpc.make("media.cache.gc", { payload: MediaCacheGcPayload, success: MediaCacheGcSuccess, error: FinError }),
  /** 6B-1 Task 11: the decode-level probe of one asset (commits nothing). */
  Rpc.make("media.probeDeep", { payload: MediaProbeDeepPayload, success: MediaProbeDeepSuccess, error: FinError }),
  /** 6B-1 Task 17: a capability URL for one file of a media cache entry (`project.read`, reach over the entry's projects). */
  Rpc.make("media.url", { payload: MediaUrlPayload, success: MediaUrlSuccess, error: FinError }),
  /** 6B-1 Task 11: probes a media asset's file again and commits one `asset.reprobe` op. */
  Rpc.make("asset.reprobe", { payload: AssetReprobePayload, success: AssetReprobeSuccess, error: FinError }),
  /** Arch D40 (plan arch-schema9 Tasks 11 and 15): hash an asset's file now; convert a `legacy` asset to a root. */
  Rpc.make("asset.hash", { payload: AssetHashPayload, success: AssetHashSuccess, error: FinError }),
  Rpc.make("asset.relink", { payload: AssetRelinkPayload, success: AssetRelinkSuccess, error: FinError }),
  /** 6B-1 Task 14: a proxy of a video asset, and the state of its tiers. */
  Rpc.make("media.proxy", { payload: MediaProxyPayload, success: MediaProxySuccess, error: FinError }),
  Rpc.make("media.proxy.status", { payload: MediaProxyStatusPayload, success: MediaProxyStatusSuccess, error: FinError }),
  /** 6B-1 Task 15: thumbnails at source times, or the filmstrip, of a video asset. */
  Rpc.make("media.thumbs", { payload: MediaThumbsPayload, success: MediaThumbsSuccess, error: FinError }),
  /** 6B-2 Task 16: an analysis frame feed of a video asset's original, computed on this machine's GPU (payloads in `media-frames.ts`). */
  Rpc.make("media.frames", { payload: MediaFramesPayload, success: MediaFramesSuccess, error: FinError }),
  /** 6C Task 18: an asset's `pcm48` or `pcm16m` feed (payloads in `audio.ts`). */
  Rpc.make("media.pcm", { payload: MediaPcmPayload, success: MediaPcmSuccess, error: FinError }),
  /** 6C Task 19: an asset's waveform peaks (payloads in `audio.ts`). */
  Rpc.make("media.waveform", { payload: MediaWaveformPayload, success: MediaWaveformSuccess, error: FinError }),
  /** 6C Task 21: `fin listen`'s measurements of a range, per track and for the mix. */
  Rpc.make("media.listen", { payload: MediaListenPayload, success: MediaListenSuccess, error: FinError }),
  /** 6E Task 14: an export (or a QA render) of a range, after its preflight and `PreRender` (payloads in `render.ts`). */
  Rpc.make("media.render", { payload: MediaRenderPayload, success: MediaRenderSuccess, error: FinError }),
  /** 6E Task 15: the format templates and whether this machine can produce each (`fin render --list-templates`). */
  Rpc.make("media.templates", { payload: MediaTemplatesPayload, success: MediaTemplatesSuccess, error: FinError }),
  /** 6D Task 17: a `matte` asset made for a video asset (a producer, `media.matteEncode`, one `asset.add`). */
  Rpc.make("media.matte.encode", { payload: MediaMatteEncodePayload, success: MediaMatteEncodeSuccess, error: FinError }),
  /** 6F Task 19: server-rendered preview frames, each a cache entry `media.url` fetches. */
  Rpc.make("media.previewFrames", { payload: MediaPreviewFramesPayload, success: MediaPreviewFramesSuccess, error: FinError }),
  /** 6F Task 10: the `media.svgCheck` verdict of an SVG asset's current bytes, for a client that rasterises SVG itself (a miss starts a check). */
  Rpc.make("media.svgVerdict", { payload: MediaSvgVerdictPayload, success: MediaSvgVerdictSuccess, error: FinError }),
  /** 6F Task 5: a capability URL for a font file the project pins, from the server's font cache (`project.read`, reach). */
  Rpc.make("fonts.url", { payload: FontsUrlPayload, success: MediaUrlSuccess, error: FinError }),
  /** Arch D40 (plan arch-schema9 Task 7): the owner maps a linked folder's id to a folder on this server, or moves it. */
  Rpc.make("media.folder.map", { payload: MediaFolderMapPayload, success: MediaFolderMapSuccess, error: FinError }),
] as const;
