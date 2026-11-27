// The analysis RPCs' payloads (plan 8C Task 17, Decisions 3, 11, 17, 19 and 20): the RPCs,
// their rules and scopes are the analysis feature module's (`rpc/analysis.ts`, #230). Replies are
// envelopes of fin-core's generated types (`Transcript`'s parts, `Marks`, `AnalysisEntry`).
import { Schema } from "effect";
import type { Transcript } from "@finisher/core-types";
import { MarkSchema, MarkSetSchema, stored } from "./generated/schemas.ts";

/** A page of `analysis.get` holds at least this many bytes of JSON when the artifact has more… */
export const ANALYSIS_PAGE_MIN_BYTES = 64 * 1024;
/** …and at most this many (Decision 17's `CallLimits.pageBytes`): a reply fits the 1 MiB line. */
export const ANALYSIS_PAGE_MAX_BYTES = 768_000;
/** `analysis.marks` answers at most this many marks (Decision 20). */
export const ANALYSIS_MARKS_MAX = 2000;

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));

/**
 * `analysis.get {projectId, ref}` or `{projectId, asset, kind, branch?}` (`project.read`): a
 * cached artifact, raw, for builders (display scrubbing is `fin transcript`'s). By ref, only an
 * artifact that serves the project; by asset, the newest artifact of `kind` made from the
 * asset's fingerprint (on `branch`, default `main`), which then serves the project. A page holds
 * the transcript's items in reading order (each word, the segments starting at it, the silences
 * up to the next word), at least one, its JSON at most `maxBytes` (default and most 768,000,
 * least 64 KiB): from `cursor` (items already read, default 0) to the reply's `next` (`null`
 * after the last); `from` says where its words, segments and silences start, and the pages
 * joined are the artifact. Each page carries `contentBlake3`; a later page's request sends the first's as
 * `expect`, and a changed artifact is `ARTIFACT_STALE {reason: content}`. In 8C only transcripts
 * are read (another kind is `INVALID_REQUEST {field: kind}`).
 */
export const AnalysisGetPayload = Schema.Struct({
  projectId: Schema.String,
  ref: Schema.optional(Schema.String),
  asset: Schema.optional(Schema.String),
  kind: Schema.optional(Schema.String),
  branch: Schema.optional(Schema.String),
  cursor: Schema.optional(Count),
  maxBytes: Schema.optional(Count.check(Schema.isBetween({ minimum: ANALYSIS_PAGE_MIN_BYTES, maximum: ANALYSIS_PAGE_MAX_BYTES }))),
  expect: Schema.optional(Schema.String),
});
export type AnalysisGetRequest = typeof AnalysisGetPayload.Type;

const Int = Schema.Number.check(Schema.isInt());

/**
 * A page of a transcript: its entry's fields, the analyzer that made it, and `transcript`, the
 * slice of the stored transcript this page holds (its `language` and `models`, and its items
 * from `cursor`: words, the segments starting at them, the silences up to the next word).
 * `firstWord`, `firstSegment` and `firstSilence` say where they start in the transcript's arrays;
 * `nextCursor` is the next page's cursor, `null` after the last.
 */
export const AnalysisGetSuccess = Schema.Struct({
  artifact: Schema.String,
  kind: Schema.String,
  fingerprint: Schema.String,
  contentBlake3: Schema.String,
  bytes: Count,
  durationMs: Count,
  createdAt: Int,
  analyzer: Schema.String,
  analyzerVersion: Schema.String,
  wordCount: Count,
  cursor: Count,
  nextCursor: Schema.NullOr(Count),
  firstWord: Count,
  firstSegment: Count,
  firstSilence: Count,
  transcript: stored<Transcript>("Transcript"),
});
export type AnalysisPage = typeof AnalysisGetSuccess.Type;

/**
 * `analysis.marks {projectId, ref, set, fromMs, toMs, maxMarks}` (`project.read`; Decision 3):
 * fin-core's marks of a transcript that serves the project in `[fromMs, toMs)`, every k-th kept
 * when more than `maxMarks` (1 to 2000) are in the window. Sets: `words`, `segments`, `silences`,
 * `fillers` (8D's names are reserved: `INVALID_REQUEST {field: set, reason: reserved}`).
 */
export const AnalysisMarksPayload = Schema.Struct({
  projectId: Schema.String,
  ref: Schema.String,
  set: Schema.String,
  fromMs: Count,
  toMs: Count,
  maxMarks: Count.check(Schema.isBetween({ minimum: 1, maximum: ANALYSIS_MARKS_MAX })),
});
export type AnalysisMarksRequest = typeof AnalysisMarksPayload.Type;
/**
 * fin-core's `Marks` of the window, with the transcript's ref and content hash: `total` marks
 * are in it, every `every`-th is kept (fin-core's `step`).
 */
export const AnalysisMarksSuccess = Schema.Struct({
  artifact: Schema.String,
  contentBlake3: Schema.String,
  set: MarkSetSchema,
  fromMs: Count,
  toMs: Count,
  total: Count,
  every: Count,
  marks: Schema.Array(MarkSchema),
});
export type AnalysisMarksReply = typeof AnalysisMarksSuccess.Type;

/**
 * `analysis.status {projectId?, branch?}`: with a project (`project.read`), what it can get
 * (`ready`: the newest artifact of each kind made from its assets' fingerprints on `branch`,
 * default `main`, gettable by asset and kind, and every artifact serving it, `served`, gettable
 * by ref; each with the assets it is of), and the analyses in progress (`making`; empty until
 * 8C Task 17's run half). Without one (`library.read`, every project in reach): the cache's
 * totals. It reads: nothing is touched or served.
 */
export const AnalysisStatusPayload = Schema.Struct({
  projectId: Schema.optional(Schema.String),
  branch: Schema.optional(Schema.String),
});
export type AnalysisStatusRequest = typeof AnalysisStatusPayload.Type;
export const AnalysisReadySchema = Schema.Struct({
  artifact: Schema.String,
  kind: Schema.String,
  fingerprint: Schema.String,
  assets: Schema.Array(Schema.String),
  /** It serves the project: `analysis.get {ref}` answers it (else ask by asset and kind). */
  served: Schema.Boolean,
  bytes: Count,
  createdAt: Int,
  lastUseAt: Int,
});
export type AnalysisReady = typeof AnalysisReadySchema.Type;
/** The analysis cache's totals (fin-node's status): its artifacts, their bytes and the cap, those pinned, by kind. */
export const AnalysisCacheTotals = Schema.Struct({
  artifacts: Count,
  bytes: Count,
  capBytes: Count,
  pinnedArtifacts: Count,
  byKind: Schema.Record(Schema.String, Count),
});
/**
 * An analysis this server is making for the project (17-run): `feed` while the input's `pcm16m`
 * feed is made, then the state of its `plugin.analyze` job; the analyzer by its qualified id.
 */
export const AnalysisMakingSchema = Schema.Struct({
  artifact: Schema.String,
  kind: Schema.String,
  analyzer: Schema.String,
  fingerprint: Schema.String,
  assets: Schema.Array(Schema.String),
  state: Schema.Literals(["feed", "queued", "running", "paused"]),
  job: Schema.NullOr(Schema.String),
  startedAt: Int,
});
export type AnalysisMaking = typeof AnalysisMakingSchema.Type;
export const AnalysisStatusSuccess = Schema.Struct({
  ready: Schema.Array(AnalysisReadySchema),
  making: Schema.Array(AnalysisMakingSchema),
  cache: Schema.optionalKey(AnalysisCacheTotals),
});
export type AnalysisStatusReply = typeof AnalysisStatusSuccess.Type;

/** The params a request sends an analyzer: merged over its defaults and checked by its schema. */
const Params = Schema.Record(Schema.String, Schema.Unknown);

/**
 * `analysis.run {projectId, branch?, asset | clip, kind, language?, analyzer?, params?, wait?}`
 * (`project.read` + `jobs.submit`; 17-run): the artifact of `kind` of the asset (a clip's) on
 * `branch` (default `main`), made by the analyzer the request names (a qualified id
 * `<plugin>:<analyzer>`, or a bundled analyzer's local id), else the bundled one, with `params`
 * over its defaults and the language the request names (BCP 47), else the project's content
 * language, else detected. A cached artifact answers at once; otherwise the input's `pcm16m`
 * feed is made, then a `plugin.analyze` job (deduped by the artifact id), waited for unless
 * `wait: false`.
 */
export const AnalysisRunPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  asset: Schema.optional(Schema.String),
  clip: Schema.optional(Schema.String),
  kind: Schema.String,
  language: Schema.optional(Schema.String),
  analyzer: Schema.optional(Schema.String),
  params: Schema.optional(Params),
  wait: Schema.optional(Schema.Boolean),
});
export type AnalysisRunRequestWire = typeof AnalysisRunPayload.Type;

/** A model fetched before the analysis runs (Decision 11): its size, licence and attribution. */
export const AnalysisRunModelSchema = Schema.Struct({
  id: Schema.String,
  bytes: Count,
  licence: Schema.String,
  attribution: Schema.optionalKey(Schema.String),
});

const RunReplyFields = {
  /** `ready`: cached (`analysis.get` answers it); `making`: a job (or the models, or the feed) is on its way. */
  state: Schema.Literals(["ready", "making"]),
  kind: Schema.String,
  /** The analyzer's qualified id (fc §4.1). */
  analyzer: Schema.String,
  analyzerVersion: Schema.String,
  fingerprint: Schema.String,
  /** The forced language (canonical BCP 47); absent: the analyzer detects it. */
  language: Schema.optionalKey(Schema.String),
  /** It was cached before this call. */
  cached: Schema.Boolean,
  /** The `plugin.analyze` job making it; `null` when none is (a hit, models first, the feed first). */
  job: Schema.NullOr(Schema.String),
  /** The models fetched first (Decision 11); nothing else starts until they are ready: ask again. */
  models: Schema.optionalKey(Schema.Array(AnalysisRunModelSchema)),
};

export const AnalysisRunSuccess = Schema.Struct({ ...RunReplyFields, artifact: Schema.String, asset: Schema.String });
export type AnalysisRunReplyWire = typeof AnalysisRunSuccess.Type;

/**
 * `analysis.runLibrary {library, fingerprint, kind, language?, analyzer?, params?, wait?}`
 * (`library.read` + `jobs.submit`; 17-run): `analysis.run` for a library file the caller
 * reaches by its catalogue row, serving no project; the library's `pcm16m` stage makes its feed
 * first. With `wait: false` and the feed still to make, `artifact` is absent.
 */
export const AnalysisRunLibraryPayload = Schema.Struct({
  library: Schema.String,
  fingerprint: Schema.String,
  kind: Schema.String,
  language: Schema.optional(Schema.String),
  analyzer: Schema.optional(Schema.String),
  params: Schema.optional(Params),
  wait: Schema.optional(Schema.Boolean),
});
export type AnalysisRunLibraryRequestWire = typeof AnalysisRunLibraryPayload.Type;
export const AnalysisRunLibrarySuccess = Schema.Struct({ ...RunReplyFields, artifact: Schema.optionalKey(Schema.String), library: Schema.String });
export type AnalysisRunLibraryReplyWire = typeof AnalysisRunLibrarySuccess.Type;
