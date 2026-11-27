// The media job results as the RPCs answer them (#740 review B2; arch D39, agent spec §11.2):
// the generated types (`generated/schemas.ts`, the workers' stored names) with the answers'
// renames (#571; #771, the second sanctioned pre-release pass), which the server applies as the
// answer leaves (`apps/finisherd/src/media/wire-names.ts`; `fin`'s are `media_wire.rs`, its
// mirrors `media_wire_out.rs`). Each answer is relayed as sent (`kept`): its keys in the server's
// order, typing changes no byte; checked against its type under `FIN_STRICT_ERRORS=1` only.
import { Schema } from "effect";
import * as G from "./generated/schemas.ts";
import { JobStateSchema } from "./jobs.ts";
import { kept } from "./kept.ts";

type Fields = Schema.Struct.Fields;

/** `s`'s fields, some replaced (`over`), some renamed on the wire (`names`, stored → wire). */
function wire<F extends Fields>(s: Schema.Struct<F>, over: Fields, names: Readonly<Record<string, string>> = {}): Schema.Top {
  const typed = Schema.Struct({ ...s.fields, ...over });
  return Object.keys(names).length === 0 ? typed : (typed.pipe(Schema.encodeKeys(names as never)) as unknown as Schema.Top);
}

/** An answer as sent: typed by `s`'s wire side (its renamed keys), passed through untouched. */
const answer = (s: Schema.Top) => kept(Schema.toEncoded(s));

const opt = Schema.optionalKey;
const list = (s: Schema.Top) => Schema.Array(s);
/** A code's own facts: an object (an open key, the output conventions' `details`). */
const Details = Schema.Record(Schema.String, Schema.Unknown);
/** A warning: the one warning shape (`{code, message, details?, fix?}`, #571; no `class`, #323). */
const Warning = Schema.Struct({ code: Schema.String, message: Schema.String, details: opt(Schema.NullOr(Details)), fix: opt(Schema.String) });

/** A GPU adapter: its PCI device id as `deviceId` (`device` is a device's view elsewhere). */
export const GpuAdapterWire = wire(G.GpuAdapterSchema, {}, { device: "deviceId" });
/** A job's worker diagnostics: the frame-size bucket as `resolutionClass`. */
export const JobMediaWire = wire(G.JobMediaSchema, {}, { resolution: "resolutionClass" });

/** A look's still: its file as `path`, the plan's digest as `planDigest`. */
const LookFrameWire = wire(G.LookFrameSchema, {}, { file: "path", plan: "planDigest" });
/** `media.look`'s `LookResult` parts as the answer names them: `frames` as `stills` (#571), its parts' renames (#771). */
const lookOver = { frames: list(LookFrameWire), skipped: list(wire(G.LookSkippedSchema, { details: Details })), adapter: GpuAdapterWire, stats: wire(G.LookStatsSchema, { media: opt(JobMediaWire) }) };
/** `media.look`'s `LookResult`: `frames` as `stills` (#571), its parts' renames (#771). */
export const LookResultWire = wire(G.LookResultSchema, lookOver, { frames: "stills" });
/** The branch head a look or a listen read and draws or measures (#688: `fin` marks it as read). */
const Rev = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));
/** `media.look`'s waited answer: the `LookResult`, whose `rev` drawn (the snapshot the job's `prepare` read, #688) it always names. */
const LookAnswerWire = wire(G.LookResultSchema, { ...lookOver, rev: Rev }, { frames: "stills" });

/** One mix's statistics: `loudnessRange`, the first clipped sample's position as `firstPosition`. */
const ListenStatsWire = wire(G.ListenStatsSchema, { clipped: wire(G.ListenClippedSchema, {}, { firstAt: "firstPosition" }) }, { range: "loudnessRange" });
/** A listen's note: a `STRETCH_EXTREME`'s item speed as `itemSpeed` (`speed` is a number elsewhere). */
const ListenNoteWire = Schema.Union(
  G.ListenNoteSchema.members.map((m) => ("speed" in m.fields ? wire(m as unknown as Schema.Struct<Fields>, {}, { speed: "itemSpeed" }) : m)),
);
/** `media.listen`'s `ListenResult` (#771). */
export const ListenResultWire = wire(G.ListenResultSchema, {
  mix: ListenStatsWire,
  tracks: list(wire(G.ListenTrackSchema, { stats: ListenStatsWire })),
  notes: list(ListenNoteWire),
  stats: wire(G.ListenJobStatsSchema, { media: opt(JobMediaWire) }),
});

const capRow = (s: Schema.Struct<Fields>) => wire(s, {}, { profile: "codecProfile" });
/** `media.capabilities`' answer (#571's `audioCodecs`, #771's renames), with `requalifying` (the check's job) when asked for one. */
export const MediaCapabilitiesWire = wire(
  G.MediaCapabilitiesSchema,
  {
    codecs: list(capRow(G.CodecCapsSchema)),
    audio: list(capRow(G.AudioCodecCapsSchema)),
    encoders: list(wire(G.EncoderCapsSchema, { exportQuality: opt(wire(G.ExportQualitySchema, {}, { guidance: "qualityGuidance" })) })),
    gpu: opt(Schema.NullOr(GpuAdapterWire)),
    requalifying: opt(Schema.String),
  },
  // `worker` is a sandbox profile's state elsewhere (`server.status`): #571's name, as `fin media caps`'.
  { audio: "audioCodecs", worker: "workerInfo" },
);

/** A source's HDR metadata: the mastering display's primaries as `displayPrimaries`. */
export const HdrInfoWire = wire(G.HdrInfoSchema, { mastering: opt(wire(G.MasteringDisplaySchema, {}, { primaries: "displayPrimaries" })) });
/** `media.probeDeep`'s `ProbeDeepResult`: its diagnostics and HDR metadata renamed. */
export const ProbeDeepResultWire = wire(G.ProbeDeepResultSchema, {
  media: opt(JobMediaWire),
  hdr: opt(HdrInfoWire),
  // the decoder's error as sent: its facts an object, the class the server stamps (#323 Task 3b)
  failure: opt(wire(G.ProbeFailureSchema, { details: opt(Details), class: opt(Schema.NullOr(Schema.String)) })),
});

const measured = wire(G.LoudnessMeasuredSchema, {}, { range: "loudnessRange" });
/** `media.render`'s export report: #571's `dimensions` and `templateRef`, #771's parts. */
const ExportReportWire = wire(
  G.ExportReportSchema,
  {
    template: wire(G.TemplateRefSchema, {}, { version: "templateVersion" }),
    video: wire(G.ReportVideoSchema, {}, { encoder: "encoderName", profile: "codecProfile" }),
    audio: wire(G.ReportAudioSchema, { loudness: wire(G.ReportLoudnessSchema, { before: measured, after: measured }, { before: "measuredBefore", after: "measuredAfter", target: "loudnessTarget" }) }, { encoder: "encoderName", rate: "sampleRate" }),
    digests: wire(G.ReportDigestsSchema, {}, { plan: "planDigest", mix: "mixDigest" }),
    warnings: list(Warning),
  },
  { size: "dimensions", template: "templateRef" },
);
/** A preflight: its refusals fin-core's errors, its warnings the one warning shape (no `class`, #323). */
const PreflightWire = Schema.Struct({
  refusals: list(G.CoreErrorSchema),
  warnings: list(Warning),
});
/** The template `media.render` picked when none was named (owner answer 12). */
const TemplatePick = Schema.Struct({
  template: Schema.String,
  wanted: Schema.String,
  reason: Schema.Literals(["aspect", "unsupported"]),
  aspect: Schema.Literals(["9:16", "other"]),
  why: Schema.String,
});
const picked = { picked: opt(TemplatePick) };

/** `media.look`: the `LookResult` with the `rev` drawn (`wait`), or `{job, rev}` with `wait: false`, `rev` the head read as the job was submitted (#688). */
export const MediaLookSuccess = answer(Schema.Union([LookAnswerWire, Schema.Struct({ job: Schema.String, rev: Rev })]));
/** `media.listen`: the `ListenResult` (`wait`; its own `rev`, measured), or `{job, rev}` with `wait: false`, `rev` the head read as the job was submitted (#688). */
export const MediaListenSuccess = answer(Schema.Union([ListenResultWire, Schema.Struct({ job: Schema.String, rev: Rev })]));
/** `media.capabilities`: the generated `MediaCapabilities` (v2) as answered. */
export const MediaCapabilitiesSuccess = answer(MediaCapabilitiesWire);
/** `media.probeDeep`: the generated `ProbeDeepResult` as answered. */
export const MediaProbeDeepSuccess = answer(ProbeDeepResultWire);
/**
 * `media.render`: `{preflight}` for a dry run, `{job, state}` with `wait: false`, else the job's
 * `RenderResult` (`{report, media?}`); each with `picked` when no template was named.
 */
export const MediaRenderSuccess = answer(
  Schema.Union([
    Schema.Struct({ preflight: PreflightWire, ...picked }),
    Schema.Struct({ job: Schema.String, state: JobStateSchema, ...picked }),
    wire(G.RenderResultSchema, { report: ExportReportWire, media: opt(JobMediaWire), ...picked }),
  ]),
);

// The cache-backed media answers (#740 review B2): `state` says whether the entry is `ready` or
// still `making`; `job` is the job that makes it (`null`: none ran), `result` the entry's.
const CacheState = Schema.Literals(["ready", "making"]);
const Job = Schema.NullOr(Schema.String);

/** `media.frames` (`{key, state, cached?, job?, result?}`, `FramesResult`): untyped, pinned (`result.gpu.device` and `toneMapped` clash with other outputs' keys; #740 review B2). */
export const MediaFramesSuccess = Schema.Unknown;
/** `media.pcm`: the generated `PcmResult` once made; `frames` and `chunks` on every ready answer, a cache hit's too (6F Task 14). */
export const MediaPcmSuccess = answer(
  Schema.Struct({ asset: Schema.String, recipe: Schema.String, key: Schema.String, state: CacheState, cached: Schema.Boolean, job: Job, result: opt(G.PcmResultSchema), frames: opt(Schema.Number), chunks: opt(Schema.Number) }),
);
/** `media.waveform`: the generated `WaveResult` once made, its level count as `levelsTotal` (`levels` is the asked list). */
export const MediaWaveformSuccess = answer(
  Schema.Struct({ asset: Schema.String, key: Schema.String, levels: list(Schema.Number), state: CacheState, cached: Schema.Boolean, job: Job, result: opt(wire(G.WaveResultSchema, {}, { levels: "levelsTotal" })) }),
);
/** `media.proxy`: the generated `ProxyResult` once made, its decoder as `decoderName` and its frame size as `dimensions` (#571). */
export const MediaProxySuccess = answer(
  Schema.Struct({
    asset: Schema.String,
    tier: Schema.String,
    codec: Schema.String,
    key: Schema.String,
    state: CacheState,
    cached: Schema.Boolean,
    job: Job,
    result: opt(wire(G.ProxyResultSchema, {}, { decoder: "decoderName", size: "dimensions" })),
  }),
);
/** `media.proxy.status`: the generated `ProxyStatus`. */
export const MediaProxyStatusSuccess = answer(G.ProxyStatusSchema);
/** `media.thumbs`: the entry's files (`media.url` makes a URL of one) once made. */
export const MediaThumbsSuccess = answer(
  Schema.Struct({
    asset: Schema.String,
    mode: Schema.Literals(["thumbs", "strip"]),
    key: Schema.String,
    state: CacheState,
    cached: Schema.Boolean,
    job: Job,
    result: opt(Schema.Struct({ files: list(Schema.Struct({ name: Schema.String, bytes: Schema.Number })) })),
  }),
);
/** `media.cache.status` and `media.cache.gc`: the generated `CacheStatus` and `CacheGcResult`. */
export const MediaCacheStatusSuccess = answer(G.CacheStatusSchema);
export const MediaCacheGcSuccess = answer(G.CacheGcResultSchema);
/**
 * `media.matte.encode`: the generated `MatteEncodeResult` with the matte's `asset`, `path`, `rev`
 * and `txId`; a replay from the log answers those four only (its `asset` may be `null`).
 */
export const MediaMatteEncodeSuccess = answer(
  Schema.Struct({
    ...Object.fromEntries(Object.entries(G.MatteEncodeResultSchema.fields).map(([k, v]) => [k, opt(v)])),
    asset: Schema.NullOr(Schema.String),
    path: Schema.String,
    rev: Schema.Number,
    txId: Schema.String,
  }),
);
/**
 * `asset.reprobe`: the streams committed (fin-core's `VideoInfo`, stored; `AudioInfo`), the
 * `media.probeDeep` answer with `deep`, and `rev` and `txId`, `unchanged` or `dryRun`.
 */
export const AssetReprobeSuccess = answer(
  Schema.Struct({
    asset: Schema.String,
    video: opt(G.stored("VideoInfo")),
    audio: opt(G.AudioInfoSchema),
    deep: opt(ProbeDeepResultWire),
    dryRun: opt(Schema.Boolean),
    unchanged: opt(Schema.Boolean),
    rev: opt(Schema.Number),
    txId: opt(Schema.String),
  }),
);
/** `media.previewFrames`: untyped, pinned (its frames' `file` and `plan`, and `frames` itself, clash with other outputs' keys, as `look`'s did before #771; #740 review B2). */
export const MediaPreviewFramesSuccess = Schema.Unknown;
