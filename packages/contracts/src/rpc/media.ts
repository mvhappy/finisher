// The media feature (#230): `media.*` with `asset.probe|reprobe|hash|relink`, `eval.*` and
// `fonts.*`, which media serves: their RPCs, their rules and their streams. Payloads are in
// `media.ts` (`asset.probe`'s in `workspace.ts`, 6C's audio ones in `audio.ts`, 6E's render in
// `render.ts`, 6B-2's frames in `media-frames.ts`).
import { Rpc } from "effect/rpc";
import { Schema } from "effect";
import type { ResolverName, RulesFor } from "./rule.ts";
import { MediaListenPayload, MediaListenSuccess, MediaPcmPayload, MediaPcmSuccess, MediaWaveformPayload, MediaWaveformSuccess } from "../audio.ts";
import { FinError } from "../errors.ts";
import { AssetProbePayload, AssetProbeSuccess } from "../workspace.ts";
import { MediaFramesPayload, MediaFramesSuccess } from "../media-frames.ts";
import { MediaRefreshPayload, MediaRefreshSuccess } from "../media-refresh.ts";
import { MediaRenderPayload, MediaRenderSuccess, MediaTemplatesPayload, MediaTemplatesSuccess } from "../render.ts";
import { AssetReprobePayload, AssetReprobeSuccess, MediaCacheGcPayload, MediaCacheGcSuccess, MediaCacheStatusSuccess, MediaCapabilitiesSuccess, MediaLookPayload, MediaLookSuccess, MediaMatteEncodePayload, MediaMatteEncodeSuccess, MediaPreviewFramesPayload, MediaPreviewFramesSuccess, MediaProbeDeepPayload, MediaProbeDeepSuccess, MediaProxyPayload, MediaProxyStatusPayload, MediaProxyStatusSuccess, MediaProxySuccess, MediaThumbsPayload, MediaThumbsSuccess, MediaUrlPayload, MediaUrlSuccess } from "../media.ts";
import { AssetHashPayload, AssetHashSuccess, AssetRelinkPayload, AssetRelinkSuccess, AudioPlanSchema, EvalAudioPayload, EvalFramePayload, FontCatalogSchema, FontStatusSchema, FontsFetchPayload, FontsPlanPayload, FontsPlanSchema, FontsUrlPayload, FramePlanSchema, MediaFolderMapPayload, MediaFolderMapSuccess, MediaSvgVerdictPayload, MediaSvgVerdictSuccess, MediaTemplateVerdictPayload, MediaTemplateVerdictSuccess } from "../media.ts";

export const RPCS = [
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
  /** 6E Task 28: a person refreshes changed originals (one `asset.update` each), or keeps the old file (payloads in `media-refresh.ts`). */
  Rpc.make("media.refresh", { payload: MediaRefreshPayload, success: MediaRefreshSuccess, error: FinError }),
  /** 6E Task 15: the format templates and whether this machine can produce each (`fin render --list-templates`). */
  Rpc.make("media.templates", { payload: MediaTemplatesPayload, success: MediaTemplatesSuccess, error: FinError }),
  /** 6D Task 17: a `matte` asset made for a video asset (a producer, `media.matteEncode`, one `asset.add`). */
  Rpc.make("media.matte.encode", { payload: MediaMatteEncodePayload, success: MediaMatteEncodeSuccess, error: FinError }),
  /** 6F Task 19: server-rendered preview frames, each a cache entry `media.url` fetches. */
  Rpc.make("media.previewFrames", { payload: MediaPreviewFramesPayload, success: MediaPreviewFramesSuccess, error: FinError }),
  /** 6F Task 10: the `media.svgCheck` verdict of an SVG asset's current bytes, for a client that rasterises SVG itself (a miss starts a check). */
  Rpc.make("media.svgVerdict", { payload: MediaSvgVerdictPayload, success: MediaSvgVerdictSuccess, error: FinError }),
  /** 6F Task 17: the look's listing of a Lottie template asset, for a client that draws Lottie itself (a miss starts the look's check). */
  Rpc.make("media.templateVerdict", { payload: MediaTemplateVerdictPayload, success: MediaTemplateVerdictSuccess, error: FinError }),
  /** 6F Task 5: a capability URL for a font file the project pins, from the server's font cache (`project.read`, reach). */
  Rpc.make("fonts.url", { payload: FontsUrlPayload, success: MediaUrlSuccess, error: FinError }),
  /** Arch D40 (plan arch-schema9 Task 7): the owner maps a linked folder's id to a folder on this server, or moves it. */
  Rpc.make("media.folder.map", { payload: MediaFolderMapPayload, success: MediaFolderMapSuccess, error: FinError }),
  Rpc.make("asset.probe", {
    payload: AssetProbePayload,
    success: AssetProbeSuccess,
    error: FinError,
  }),
  /** Plan 4C Task 22: evaluation and fonts. Edits keep going through `tx.commit`. */
  Rpc.make("eval.frame", { payload: EvalFramePayload, success: FramePlanSchema, error: FinError }),
  Rpc.make("eval.audio", { payload: EvalAudioPayload, success: AudioPlanSchema, error: FinError }),
  Rpc.make("fonts.catalog", { payload: Schema.Struct({}), success: FontCatalogSchema, error: FinError }),
  Rpc.make("fonts.status", { payload: Schema.Struct({}), success: FontStatusSchema, error: FinError }),
  Rpc.make("fonts.fetch", { payload: FontsFetchPayload, success: FontStatusSchema, error: FinError }),
  Rpc.make("fonts.plan", { payload: FontsPlanPayload, success: FontsPlanSchema, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

export const RULES: RulesFor<typeof RPCS> = {
  // Plan 6A Task 13. A look reads the project and submits a job (`jobs.submit` and the kind's own
  // `project.read`, spec §6.7); its frames go to `out`, which an agent or MCP principal may name only
  // inside its project's folder. It commits nothing, so it takes no branch write guard.
  // A read-only token gets the default place only: naming a folder (`out`) writes files where
  // the caller chooses, which takes `project.write` (owner decision, review of Tasks 11-12, M1).
  "media.look": {
    branchDefault: "main",
    scopes: ["project.read", "jobs.submit"],
    resolve: [...BRANCH, "outDir"],
    escalate: (p) => (p.out === undefined ? [] : ["project.write"]),
  },
  // What this machine's media worker can decode and draw on.
  "media.capabilities": { scopes: ["server.read"] },
  // The media cache (6B-1 Task 13): its status is the server's to read; evicting is the owner's, as
  // the other server-wide settings are (no new scope).
  "media.cache.status": { scopes: ["server.read"] },
  "media.cache.gc": { scopes: ["settings.admin"] },
  // 6B-1 Task 17: reach is the handler's (the entry's projects come from the cache index, not the
  // payload): `project.read`, and over one of the entry's projects, else `NOT_FOUND`.
  "media.url": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // Plan 6B-1 Task 11: reads the project and submits a job; commits nothing.
  "media.probeDeep": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6B-1 Task 14: a proxy reads the project and may submit a job; its status only reads.
  "media.proxy": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  "media.proxy.status": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // 6F Task 19: preview frames read the project and submit a worker job, like a look or thumbs (owner, #24).
  "media.previewFrames": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // Thumbnails and filmstrips (6B-1 Task 15): read the project, submit the job.
  "media.thumbs": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6B-2 Task 16: an analysis frame feed reads the project and submits the job.
  "media.frames": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 18: an asset's PCM feed reads the project and may submit a job.
  "media.pcm": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 19: an asset's waveform peaks, the same.
  "media.waveform": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 21: `fin listen` reads the project and submits a `media.listen` job.
  "media.listen": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6E Task 14: reads and submits a job; `out` or `overwrite` writes: `project.write` (`exportScopes`).
  "media.render": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: [...BRANCH, "outFile"], escalate: (p) => (p.out === undefined && p.overwrite !== true ? [] : ["project.write"]) },
  // 6E Task 15: the templates, what this machine produces; with `projectId`, the packs it offers (8I Task 11a).
  "media.templates": { scopes: ["server.read"], resolve: ["projectReach"] },
  // 6D Task 17: a write of the branch (one `asset.add` of a matte, committed by the job it runs).
  "media.matte.encode": { scopes: ["project.write", "jobs.submit"], resolve: BRANCH, writes: ["branch"] },
  // 6F Task 10: a verdict read; a miss starts the server's own check.
  "media.svgVerdict": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // 6F Task 17: a verdict read; a miss starts the look's own check.
  "media.templateVerdict": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // Arch D40 (plan arch-schema9 Task 7): mapping a linked folder is the owner's, gated as
  // `library.add` is (human-only, the console's challenge code; the root checked against a
  // device's roots). A linked folder grants nothing, but it relinks every asset under it, so
  // the handler is given the canonical folder that was checked (`folderRoot`), never the path.
  "media.folder.map": { scopes: ["library.admin"], resolve: ["folderRoot"] },
  // 6F Task 5: a pinned font file's capability URL; reach over the project (its pins are the handler's).
  "fonts.url": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // 6B-1 Task 11: a write of the branch (one `asset.reprobe` record); `deep` also runs a job.
  "asset.reprobe": {
    scopes: ["project.write"],
    resolve: BRANCH,
    writes: ["branch"],
    escalate: (p) => (p.deep === true ? (["jobs.submit"] as const) : []),
  },
  // Arch D40 (plan arch-schema9 Tasks 11 and 15): the server hashes or re-roots an asset's file
  // and commits the result as its own system author (no write guard of the caller's), on the
  // branch the caller names: checked as a target (protected branches, branch limits, a
  // session's reach), as `asset.reprobe`'s write is.
  "asset.hash": { scopes: ["project.write"], resolve: BRANCH, targets: ["branch"] },
  // 6E Task 28: a person's refresh writes the branch (one `asset.update` per asset, by the caller);
  // an agent session or an MCP principal is refused (`SESSION_REFUSED_RPCS`, the handler).
  "media.refresh": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "asset.relink": { scopes: ["project.write"], resolve: BRANCH, targets: ["branch"] },
  // Protocol 2: the probe is for `projectId`; an agent or MCP principal probes only inside its folder.
  "asset.probe": { branchDefault: "main", scopes: ["project.write"], resolve: ["project", "branch", "probePath"] },
  "eval.frame": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  "eval.audio": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  "fonts.catalog": { scopes: ["server.read"] },
  "fonts.status": { scopes: ["server.read"] },
  "fonts.fetch": { scopes: ["fonts.fetch"], resolve: PROJECT },
  "fonts.plan": { scopes: ["project.read"], resolve: BRANCH },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
