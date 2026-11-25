// The analysis RPCs' payloads (plan 8C Task 17, Decisions 3, 17 and 20; read half): the RPCs,
// their rules and scopes are the analysis feature module's (`rpc/analysis.ts`, #230). Replies are
// envelopes of fin-core's generated types (`Transcript`'s parts, `Marks`, `AnalysisEntry`).
import type { AnalysisCacheStatus, MarkSet, Marks, MsSpan, Recipe, TranscriptModels, TranscriptSegment, TranscriptWord } from "@finisher/core-types";
import { Schema } from "effect";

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

/** A page of a transcript: its entry's fields, the transcript's header, the words from `cursor` with their segments and silences. */
export interface AnalysisPage {
  readonly artifact: string;
  readonly kind: string;
  readonly fingerprint: string;
  readonly contentBlake3: string;
  readonly bytes: number;
  readonly durationMs: number;
  readonly createdAt: number;
  readonly recipe: Recipe;
  readonly language: string;
  readonly models: TranscriptModels;
  readonly wordCount: number;
  readonly cursor: number;
  readonly from: { readonly words: number; readonly segments: number; readonly silences: number };
  readonly next: number | null;
  readonly words: ReadonlyArray<TranscriptWord>;
  readonly segments: ReadonlyArray<TranscriptSegment>;
  readonly silences: ReadonlyArray<MsSpan>;
}
export const AnalysisGetSuccess = Schema.Unknown;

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
export type AnalysisMarksReply = Marks & { readonly artifact: string; readonly contentBlake3: string; readonly set: MarkSet };
export const AnalysisMarksSuccess = Schema.Unknown;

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
export interface AnalysisReady {
  readonly artifact: string;
  readonly kind: string;
  readonly fingerprint: string;
  readonly assets: ReadonlyArray<string>;
  /** It serves the project: `analysis.get {ref}` answers it (else ask by asset and kind). */
  readonly served: boolean;
  readonly bytes: number;
  readonly createdAt: number;
  readonly lastUseAt: number;
}
export interface AnalysisStatusReply {
  readonly ready: ReadonlyArray<AnalysisReady>;
  readonly making: ReadonlyArray<unknown>;
  readonly cache?: AnalysisCacheStatus;
}
export const AnalysisStatusSuccess = Schema.Unknown;
