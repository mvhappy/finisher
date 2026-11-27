// The evaluation, `media.*` and `fonts.*` payloads of `FinRpcs` (`rpc.ts`).
import type { AudioPlan, FontCatalog, FontsPlan, FontsStatus, FramePlan } from "@finisher/core-types";
import { Schema } from "effect";
import { ChallengeField } from "./auth.ts";
import { AssetLocationSchema } from "./generated/schemas.ts";

/**
 * Plan 4C Decisions 40–43: evaluation runs on the server. `branch` defaults to `main` (an id,
 * a name or `<name>#<id>`), `timeline` to the main (first) timeline; times are rational
 * strings (`"12"`, `"1001/30000"`). Captions are measured with the server's shared measurer
 * from the project's pinned font bytes; a caption whose bytes are missing is unmeasured
 * (`layout: null`, `unmeasured`), never an error. `rev`: the branch rev the caller resolved
 * `timeline` at (`snapshot.get`'s); a named timeline missing from a head at another rev (moved
 * on, or rewound) is `CONFLICT` (`details.reason: TIMELINE_GONE`; read the project again and retry), while
 * one missing at that rev (or with no `rev`) is `NOT_FOUND`.
 */
export const EvalFramePayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  timeline: Schema.optional(Schema.String),
  rev: Schema.optional(Schema.Number),
  at: Schema.String,
});
export const EvalAudioPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  timeline: Schema.optional(Schema.String),
  rev: Schema.optional(Schema.Number),
  from: Schema.String,
  to: Schema.String,
});
/**
 * Plan 6A Task 13: frames of a timeline as PNGs, rendered by a `media.look` job on the media
 * worker. `at`: 1 to 64 rational times (`"12"`, `"1001/30000"`, canonical; past the timeline's
 * end is `INVALID_RANGE`). `branch` defaults to `main`, `timeline` to the first. `out`: an
 * absolute folder for the files (`workspace/shared/look/` of the project when absent, or the
 * server's held-frames folder while the owner's `agents.frames` withholds frames for the project,
 * #365; never inside `.finisher/`, `assets/` or the server's data, `EXPORT_DESTINATION`; an
 * agent's, while frames are withheld, `EXPORT_DESTINATION {reason: framesWithheld}`); naming it needs
 * `project.write` on top of `project.read` and `jobs.submit`; an agent or MCP principal writes
 * only inside its project's folder, a device inside the server's allowed roots (5B Decision 32). `size`: each side 1 to 8192 (the timeline's resolution when
 * absent). `wait` (default true) answers the `LookResult` (frames with their final paths, what
 * was `skipped`, the adapter) once the job finished, or its error; `wait: false` answers
 * `{job}` at once. `originals` (6B-1 Task 16): read originals only; by default a layer reads its
 * asset's `1080` proxy when the media cache holds one (each frame's `source` says which).
 */
export const MediaLookPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  timeline: Schema.optional(Schema.String),
  at: Schema.Array(Schema.String),
  out: Schema.optional(Schema.String),
  size: Schema.optional(Schema.Struct({ width: Schema.Number, height: Schema.Number })),
  wait: Schema.optional(Schema.Boolean),
  originals: Schema.optional(Schema.Boolean),
});
export { MediaLookSuccess } from "./media-results.ts";
export { MediaCapabilitiesSuccess } from "./media-results.ts";
/**
 * 6B-1 Task 13: the media cache (spec §7.2). `media.cache.status` (`server.read`) answers the
 * generated `CacheStatus` (`{bytes, entriesTotal, capBytes, pinnedTotal, byRecipe}`); `media.cache.gc`
 * (`settings.admin`, the owner's) evicts unpinned entries, least recently used first, down to
 * the cap (`media.cacheMaxGiB` in `settings.json`, default `min(50 GiB, 15 % of the volume)`)
 * or to `toGiB` when lower, and answers the generated `CacheGcResult` (`{evicted, freedBytes,
 * bytes}`). Pinned entries (a running job's, an open project's) are never evicted.
 */
export { MediaCacheStatusSuccess } from "./media-results.ts";
/** `challenge`: the console's confirmation code (the owner's change, as `settings.write`). */
export const MediaCacheGcPayload = Schema.Struct({ toGiB: Schema.optional(Schema.Number), challenge: ChallengeField });
export { MediaCacheGcSuccess } from "./media-results.ts";
/**
 * Plan 6B-1 Task 11: the decode-level probe of one `media` asset by a `media.probeDeep` job:
 * the first frame decoded with the decoder this machine picks, and in-band HDR SEI read when
 * the container has no HDR boxes. `branch` defaults to `main`. Waits for the job (up to 120 s)
 * and commits nothing.
 */
export const MediaProbeDeepPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
});
export { MediaProbeDeepSuccess } from "./media-results.ts";
/**
 * 6B-1 Task 11: `asset.reprobe` probes a `media` asset's file again and commits one
 * `asset.reprobe` op (schema 5) with what it found: `video` (display, rotation and pixel aspect
 * included) and `audio`. `deep`: run `media.probeDeep` first and refuse an asset this machine
 * cannot decode (`CODEC_UNAVAILABLE`). A write like the history writes: `txId` is the
 * idempotency key, `author` the record's, `argsHash` stored; `dryRun` probes and commits nothing.
 * `branch` is required, as on every guarded write: the protected-branches stage checks it.
 */
export const AssetReprobePayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.String,
  deep: Schema.optional(Schema.Boolean),
  txId: Schema.String,
  author: Schema.String,
  dryRun: Schema.optional(Schema.Boolean),
  argsHash: Schema.optional(Schema.String),
});
/**
 * `{asset, video?, audio?, deep?, rev?, txId?, dryRun?}`: the streams committed (fin-core's
 * `VideoInfo` and `AudioInfo`), the `media.probeDeep` answer with `deep`, and the record's `rev`
 * and `txId` (none for a dry run).
 */
export { AssetReprobeSuccess } from "./media-results.ts";
/**
 * Arch D40 (plan arch-schema9 Task 11): `asset.hash` asks the server to hash asset `asset`'s file
 * whole now (a `media.hash` job; its hash is committed as `asset.hash` by the system author).
 * `wait`: the call waits for the hash to be recorded (at most `timeoutMs`, default 60 s, at most
 * 600 s; past it `WAIT_TIMEOUT {jobs, timeoutMs}`, the job running on) and answers it, or the
 * job's or the recording's error; no `jobs.*` scope or ownership of the server's job is needed.
 */
export const AssetHashPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.String,
  wait: Schema.optional(Schema.Boolean),
  timeoutMs: Schema.optional(Schema.Number),
});
export type AssetHashRequest = typeof AssetHashPayload.Type;
/**
 * `{asset, contentHash, unchanged: true}` when the record already holds the hash; `{asset, job}`
 * without `wait` (the job hashing it); `{asset, contentHash, job?}` once the hash was recorded
 * (waited for, or from a read this server already made of the same file).
 */
export const AssetHashSuccess = Schema.Struct({
  asset: Schema.String,
  contentHash: Schema.optional(Schema.String),
  unchanged: Schema.optional(Schema.Literal(true)),
  job: Schema.optional(Schema.String),
});
export type AssetHashResult = typeof AssetHashSuccess.Type;
/**
 * Arch D40 (plan arch-schema9 Task 15): `asset.relink` converts a `legacy` asset (schema 8's
 * path) to a root by the server's rule, committing one `asset.update` by the system author.
 */
export const AssetRelinkPayload = Schema.Struct({ projectId: Schema.String, asset: Schema.String, branch: Schema.String });
/**
 * `{asset, relinked: true, location, fingerprint, rev, txId}`, or `{asset, unchanged: true}` for
 * an asset that is not `legacy` (also one another relink converted meanwhile).
 */
export const AssetRelinkSuccess = Schema.Struct({
  asset: Schema.String,
  relinked: Schema.optional(Schema.Literal(true)),
  unchanged: Schema.optional(Schema.Literal(true)),
  location: Schema.optional(AssetLocationSchema),
  fingerprint: Schema.optional(Schema.String),
  rev: Schema.optional(Schema.Number),
  txId: Schema.optional(Schema.String),
});
export type AssetRelinkResult = typeof AssetRelinkSuccess.Type;
/**
 * 6D Task 17: `media.matte.encode` makes a `matte` asset for video asset `source`: a matte
 * producer's alpha frames (test-hooks builds: `media.testMatteProducer`; sub-project 8's plugins
 * later), encoded by `media.matteEncode` at the source's sample table and committed as one
 * `asset.add` of kind `matte` under `txId` (the idempotency key; `author` the record's).
 */
export const MediaMatteEncodePayload = Schema.Struct({
  projectId: Schema.String,
  source: Schema.String,
  branch: Schema.String,
  txId: Schema.String,
  author: Schema.String,
});
/** `{asset, path, rev, txId, frames?, width?, height?, codec?, backend?}`. */
export { MediaMatteEncodeSuccess } from "./media-results.ts";
/** fin-core's `FramePlan` / `AudioPlan` (the generated types). */
export { FramePlanSchema } from "./rpc-results.ts";
export { AudioPlanSchema } from "./rpc-results.ts";
export type FramePlanPayload = FramePlan;
export type AudioPlanPayload = AudioPlan;

/** fin-fonts' `FontCatalog`: the catalog this server fetches from. */
export { FontCatalogSchema } from "./rpc-results.ts";
export type FontCatalogPayload = FontCatalog;
/**
 * fin-fonts' `FontsStatus`: every font file's state in this server (`cached | missing |
 * queued | fetching {bytes, total} | failed {reason, retryAt}`), `autoFetch` and
 * `damaged`. A project's own font summary is in `project.status` (`fonts {missing, fetching,
 * failed}`, warnings `FONT_MISSING`, `FONT_FETCH_FAILED`, `FONTS_DAMAGED`).
 */
export { FontStatusSchema } from "./rpc-results.ts";
export type FontStatusPayload = FontsStatus;
/**
 * `fonts.fetch`: fetch now and wait (background fetching being off does not stop it).
 * `sha256`: catalog files; `entries`: catalog entry ids (each of their styles); `keys`: font
 * keys `<family>|<weight>|<normal|italic>` (the catalog's face); `pinned`: a project id
 * (what its branches pin). Fails with `FONT_FETCH_FAILED` (`details {key, entry, style,
 * sha256, reason, retryAt}`), `FONT_NOT_IN_CATALOG`, `PROJECT_NOT_FOUND`, `FONTS_DAMAGED`.
 */
export const FontsFetchPayload = Schema.Struct({
  sha256: Schema.optional(Schema.Array(Schema.String)),
  entries: Schema.optional(Schema.Array(Schema.String)),
  keys: Schema.optional(Schema.Array(Schema.String)),
  pinned: Schema.optional(Schema.String),
});
/**
 * `fonts.plan` (Decision 35): the `font.pin` ops a client prepends to its own tx of `ops`
 * before committing it; `notes` list faces or scripts the catalog cannot pin. The server
 * applies `ops` to a copy of the head (a tx that cannot apply fails here as at commit) and
 * never alters a client's tx. Planned files are fetched.
 */
export const FontsPlanPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  ops: Schema.Array(Schema.Unknown),
  /**
   * The model schema the ops are written in and its reader floor, as the tx about to be committed
   * carries them (#720): a client one additive step ahead of the server sends both, and its ops
   * are read as `tx.commit` reads the tx. Absent: the server's own schema (the form before #720).
   */
  schemaVersion: Schema.optional(Schema.Int),
  minSchemaVersion: Schema.optional(Schema.Int),
});
export { FontsPlanSchema } from "./rpc-results.ts";
export type FontsPlanResult = FontsPlan;
/**
 * 6B-1 Task 14: a proxy of a video asset (`tier` `540` by default, `codec` H.264 where a hardware
 * encoder makes it, else AV1). A cache hit answers at once; otherwise a `media.proxy` job is
 * submitted and, unless `wait: false`, waited for (up to 10 minutes). `branch` defaults to `main`.
 */
export const MediaProxyPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
  tier: Schema.optional(Schema.Literals(["540", "1080"])),
  codec: Schema.optional(Schema.Literals(["h264", "av1"])),
  wait: Schema.optional(Schema.Boolean),
});
/** `{asset, tier, codec, key, state: ready | making, cached?, job?, result?}` (`result` is the generated `ProxyResult`). */
export { MediaProxySuccess } from "./media-results.ts";
/** 6B-1 Task 14: each tier's proxy of an asset: `ready`, `making` (with its job), `failed` or `none`. */
export const MediaProxyStatusPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
});
/** The generated `ProxyStatus`: `{asset, fingerprint, tiers: [{tier, state, key?, codec?, job?, code?}]}`. */
export { MediaProxyStatusSuccess } from "./media-results.ts";

/**
 * 6B-1 Task 15: thumbnails of a video asset at source times (`at`: rational seconds, at most 64,
 * each `maxSide` px at most, 256 by default) or its filmstrip (`strip`: a sprite per 10 s and a
 * tile per second `tileHeight` px tall, 90 by default), as one media cache entry. Exactly one of
 * `at` and `strip`. A cache hit answers at once; otherwise a `media.thumbs` job is submitted and,
 * unless `wait: false`, waited for (up to 10 minutes). `branch` defaults to `main`.
 * `at` times are canonical rationals (`1/2`, `3`: not `2/4`, `+1` or `3/1`); another spelling
 * is `INVALID_REQUEST {field: at}`.
 */
export const MediaThumbsPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
  at: Schema.optional(Schema.Array(Schema.String)),
  strip: Schema.optional(Schema.Boolean),
  maxSide: Schema.optional(Schema.Number),
  tileHeight: Schema.optional(Schema.Number),
  wait: Schema.optional(Schema.Boolean),
});
/** `{asset, mode: thumbs | strip, key, state: ready | making, cached?, job?, files?}`: `files` are the entry's (`media.url` makes a URL of one). */
export { MediaThumbsSuccess } from "./media-results.ts";

/**
 * 6B-1 Task 17: `media.url {key, file}` mints a capability URL for one file of a media cache
 * entry (spec 6 §7.3, plan Decisions 13 and 14). It needs `project.read` and reach over one of
 * the projects the entry serves (`"*"` reaches all); a key the caller cannot reach, a key that
 * is not there and a file the entry's `meta.json` does not list are all `NOT_FOUND`. `url` is
 * origin-relative, `/media/cap/<token>/<file>`: fetch it with `GET` or `HEAD` (single `bytes=`
 * ranges) on the HTTP origin the connection reached the server on; it works for that file only,
 * until `expiresAt` (ms since the epoch, at most 10 minutes) or until the principal is revoked.
 */
export const MediaUrlPayload = Schema.Union([
  Schema.Struct({ key: Schema.String, file: Schema.String }),
  /**
   * 6F Decision 17: the bytes of a graphic asset (`image`, `svg`, `lottieTemplate`, `lut`,
   * `matte`) of at most 64 MiB, fingerprint-checked and staged. The rule resolves `projectId`,
   * so a project out of the caller's reach is the chain's `PROJECT_NOT_FOUND`, as one that does
   * not exist. Within reach, a video or audio original (proxies only), a font and an asset that
   * is not there are one `NOT_FOUND`; a file that is not the one the model fingerprinted
   * (missing, not a regular file, changed) is one `ASSET_CHANGED {asset}`, whatever the reason;
   * the model's own file past the cap is `ASSET_TOO_LARGE {asset, max}`; a read that does not end
   * in time is `SERVER_TIMEOUT` (try again). The URL's file is the bytes' SHA-256; they are
   * served as `application/octet-stream`.
   */
  Schema.Struct({ projectId: Schema.String, asset: Schema.String, branch: Schema.optional(Schema.String) }),
]);
export const MediaUrlSuccess = Schema.Struct({ url: Schema.String, expiresAt: Schema.Number });

/**
 * 6F Task 19 (Decision 22; spec §12): frames of `timeline` at `at` (1 to 8 rational times within
 * the timeline) drawn by the server through the look pipeline (proxies first), each a lossless WebP
 * whose longest side is `maxSide` (1 to 960, 640 by default; never enlarged) in its own media cache
 * entry. `layers`: draw only these items, on transparent black with straight alpha (the Lottie
 * rasters of the preview); every layer when absent. Only top-level items (an item inside a nested
 * timeline is drawn by selecting its group item); each id is 1 to 128 bytes. A video layer's
 * straight-alpha raster clips where its source is out of gamut (RGB above 1.0). `branch` defaults
 * to `main`. Cached frames answer at once; the others are drawn by a `media.previewFrames` job
 * (after the capability answer that pins the GPU adapter) and waited for. Needs `project.read`.
 */
export const MediaPreviewFramesPayload = Schema.Struct({
  projectId: Schema.String,
  timeline: Schema.String,
  branch: Schema.optional(Schema.String),
  at: Schema.Array(Schema.String),
  maxSide: Schema.optional(Schema.Number),
  layers: Schema.optional(Schema.Array(Schema.String)),
});
/**
 * `{timeline, rev, frames: [{at, key, file, width, height, plan, cached, bytes?, renderMicros?}],
 * job?, skipped?}`: `media.url {key, file}` fetches a frame; a frame the job drew carries its WebP
 * `bytes` and its `renderMicros`. A branch that moves twice while frames are drawn is
 * `PLAN_MISMATCH {retryable: true}`: ask again.
 */
export { MediaPreviewFramesSuccess } from "./media-results.ts";
/**
 * 6F Task 5 (Decision 18): `fonts.url {projectId, sha256, branch?}` mints a capability URL (as
 * `media.url`'s, answering `MediaUrlSuccess`) for a font file the project pins on `branch`
 * (default `main`): from the server's font cache, or for a face pinned from a font asset, the
 * asset's own file (as the native measurer reads it). The rule resolves `projectId` (reach); a
 * file the project does not pin and a `sha256` that names no file are one `NOT_FOUND`. A pinned
 * file that cannot be served is `FONT_MISSING {key, sha256, reason}` with fin-node's reasons: a
 * catalog pin the server has not fetched is `notFetched`, one held with other bytes `hashMismatch`
 * (fetch it with `fonts.fetch`); an asset pin whose file is gone is `notFound`, one whose file
 * holds other bytes `hashMismatch` (relink or re-add the asset). The URL's file is the SHA-256;
 * the bytes are served as `application/octet-stream`, and the client checks them against it.
 */
export const FontsUrlPayload = Schema.Struct({ projectId: Schema.String, sha256: Schema.String, branch: Schema.optional(Schema.String) });

/**
 * 6F Task 10 (Decision 16): the `media.svgCheck` verdict of an SVG asset's **current bytes**, for
 * a client that rasterises SVG itself. `blake3` is the BLAKE3 of the asset's file as the server
 * reads it now. The client draws only bytes whose BLAKE3 is a pass's, after sanitising them again.
 * - `pass`: a passing check of the asset's current bytes, by their BLAKE3 (`raster`: the raster
 *   it drew; a client's raster is at most this on each axis). Other bytes behind a fingerprint a
 *   check passed are not passed: they answer `checking` while their own check runs;
 * - `fail` with `code`: a failed check of these bytes (`SVG_UNSAFE`, `SVG_INVALID`; a failure is
 *   only ever the bytes' own), or `ASSET_CHANGED` when the file's fingerprint moved, a check's
 *   pass is of other bytes (the file changed while it was staged) or the file was no longer a
 *   regular one when its bytes were to be staged: probe the asset again (a
 *   check's failure of other bytes answers `checking`: these bytes' own check starts);
 * - `checking`: no verdict of these bytes yet; a check of the current file was started (the
 *   server's own job): ask again;
 * - a check that ended without a verdict is the error `SVG_UNCHECKED {fingerprint, reason, cause?,
 *   retryable: true, retryAfterMs}` (reason `workerUnavailable`, `timeout`, `interrupted`,
 *   `cancelled`, `failed` or `backedOff`) until `retryAfterMs` passes; then asking starts a check
 *   again. A file that cannot be read is `ORIGINALS_MISSING {asset, reason: notFound|io|timeout}`,
 *   one past 256 MiB `MEDIA_LIMIT {limit: svgBytes}`; a link, a FIFO or a device is never opened
 *   (`io`). `branch` defaults to `main`.
 */
export const MediaSvgVerdictPayload = Schema.Struct({ projectId: Schema.String, asset: Schema.String, branch: Schema.optional(Schema.String) });
export const MediaSvgVerdictSuccess = Schema.Struct({
  state: Schema.Literals(["pass", "fail", "checking"]),
  blake3: Schema.String,
  raster: Schema.optional(Schema.Struct({ width: Schema.Number, height: Schema.Number })),
  code: Schema.optional(Schema.String),
});

/** A sized template check's classes (fin-media's `TEMPLATE_SIZE_CLASSES`; the base check's 256 is no class): the one TS copy, finisherd's `template-size-check.ts` reads it. */
export const TEMPLATE_SIZE_CLASSES = [1024, 2048, 4096, 8192] as const;

/**
 * 6F Task 17: the look's listing of a Lottie template asset, for a client that draws Lottie itself
 * (the preview's Lottie worker): the kept pass of the bytes `media.templateCheck` last passed for
 * the asset's fingerprint (`blake3`, the largest size class it covers, `side`, and its smallest
 * kept refusal, `sizeRefusal`), as a look lists it in `in/template-checks.json`; `fail` with the base
 * check's kept refusal (`code`); else `checking`, after starting the look's own background check
 * of the asset's file (of the class `side` when given and the pass does not cover it). The client
 * loads only bytes whose BLAKE3 is the pass's, and only rasters of a class it covers.
 */
export const MediaTemplateVerdictPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
  // A sized check's class (the base check's 256 needs none).
  side: Schema.optional(Schema.Literals(TEMPLATE_SIZE_CLASSES)),
});
export const MediaTemplateVerdictSuccess = Schema.Struct({
  state: Schema.Literals(["pass", "fail", "checking"]),
  blake3: Schema.optional(Schema.String),
  side: Schema.optional(Schema.Number),
  sizeRefusal: Schema.optional(Schema.Struct({ side: Schema.Number, reason: Schema.String })),
  code: Schema.optional(Schema.String),
});

/**
 * `media.folder.map` (arch D40, plan arch-schema9 Task 7): maps a linked folder, by the id the
 * records name it with, to a folder on this server, or moves a known one there (every asset
 * under it follows). The id is a ULID in either case, kept lower-case; the root an existing
 * folder, stored canonical. A linked folder is not scanned or indexed and grants nothing.
 * `library.admin` (human-only), the root checked as `library.add`'s.
 */
export const MediaFolderMapPayload = Schema.Struct({
  id: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(64)),
  root: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(4096)),
  challenge: ChallengeField,
});
export type MediaFolderMapRequest = typeof MediaFolderMapPayload.Type;
/** The mapped folder; its path is `rootPath` on the wire (#571: `root` is an asset location's root object). */
export const MediaFolderMapSuccess = Schema.Struct({ folder: Schema.Struct({ id: Schema.String, root: Schema.String }).pipe(Schema.encodeKeys({ root: "rootPath" })) });
export type MediaFolderMapResult = typeof MediaFolderMapSuccess.Type;
