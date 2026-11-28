// Types of `media-export.js` (re-exported by `index.d.ts`): the export preflight and the
// first-party format templates (6E plan Task 8a, Decision 9), and the commit's checks (Task 13).
import type { CoreError, ExportReport, FormatTemplate, MediaCapabilities, PreflightFacts, PreflightReport, Rational, RenderFacts, RenderPurpose, TemplateSide } from "@finisher/core-types";

/**
 * 6E Decision 9: every refusal and warning of an export over its pre-submit facts (`renderFacts`
 * with the template, the capability answer, the destination and its free space, and the layer
 * verdicts), in the order template, range, destination, originals, changed, codecs, captions,
 * layers, each refusal listing all its assets or items. Pure; writes nothing. Throws
 * `INVALID_REQUEST` for facts that do not parse.
 */
export declare function exportPreflight(facts: PreflightFacts): PreflightReport;

/**
 * 6E Task 19 (#238): the size class each Lottie template of an export of `facts` to `template` is
 * checked at before the job is submitted (`TemplateSide[]`, in asset order): the class of the
 * largest raster any of its items can reach, from the facts' `templates` bounds (`fit × S`) with
 * the export's output applied. Pure. Throws `INVALID_REQUEST` for input that does not parse.
 */
export declare function exportTemplateSides(facts: RenderFacts, template: FormatTemplate): TemplateSide[];

/** The first-party format templates, in the order `fin render --list-templates` shows them. */
export declare function templateList(): FormatTemplate[];

/**
 * The first-party template `name`, or `null`. A content pack's template (`@<pub>/<pack>:<name>`)
 * is resolved through the registry (`content.templateByRef`), never here.
 */
export declare function templateFind(name: string): FormatTemplate | null;

/**
 * 6E Decisions 15–16: opens `path` (the job's `out/<outName>`, absolute) under fin-shm's rules
 * with `maxBytes` as the cap (`SHM_REFUSED`: a link, a hard link, over the cap), demuxes it and
 * holds it against the worker's `report`: the size, exactly one video and one audio track, the
 * codecs, the coded size, the frame count, the video's duration, the audio's rate and channels and
 * its presented samples. Rejects `PLAN_MISMATCH {reason: exportReport, what, expected, actual}`.
 * The demux expands at most 1,048,576 samples a track (the in-process probe's limit, #778): a file
 * over it is refused before its tables are expanded with `MEDIA_LIMIT {inProcessLimit: true,
 * fingerprint, size, limit, max, value}`, for a `media.exportCheck` worker to check; one over the
 * worker's limit too (10,000,000) is `PLAN_MISMATCH {what: "container", actual: "MEDIA_LIMIT"}`.
 */
export declare function checkExportOutput(path: string, report: ExportReport, maxBytes: number): Promise<void>;

/** Whether `path` is a regular file (not a link) of `bytes` bytes with BLAKE3 `blake3`: the commit's idempotence check. */
export declare function exportFileMatches(path: string, bytes: number, blake3: string, cancel?: import("./probe.js").CommitCancel | null): Promise<boolean>;

/**
 * An upper bound of the size cap (Decision 16) of an export of `[from, to)` with `template`, from
 * the params alone: the template's highest video bitrate plus its audio bitrate over the range's
 * frames at `rate` (the timeline's, `params.rate`: `⌈(to − from) × rate⌉` frames), so it holds at
 * every rate; without a rate, whole seconds plus one at 1 fps (an upper bound at 1 fps or more
 * only: `prepare` refuses params without a rate below that). The kind's hook timeout reads it
 * before `prepare` knows the timeline's size.
 */
export declare function exportCommitBound(template: FormatTemplate, from: Rational | string, to: Rational | string, rate?: Rational | string | null): number;

/** `RenderFacts::digest`: the `factsDigest` of a `media.render`'s params for facts `renderFacts` answered. */
export declare function renderFactsDigest(facts: RenderFacts): string;

/**
 * Whether the first video encoder an export of `template` under `purpose` would open (the export
 * encoder choice over `caps`, the v2 capability answer, or the static tables) runs on hardware:
 * the job takes the `hwenc` pool, else `cpu` (6E Decision 1). `false` when no encoder serves it.
 */
export declare function exportVideoHardware(template: FormatTemplate, purpose: RenderPurpose, caps?: MediaCapabilities | null): boolean;

/**
 * Whether an encoder on this machine serves an export of `template` under `purpose` (the export
 * encoder choice over `caps`, the v2 capability answer, or the static tables): `null`, else the
 * refusal (`EXPORT_TEMPLATE_UNSUPPORTED`, with `details.offer: "av1-web"` where the codec plugin
 * would serve it). Only the encoders: the size and the H.264 level need a timeline (6E Task 15).
 */
export declare function exportTemplateSupport(template: FormatTemplate, purpose: RenderPurpose, caps?: MediaCapabilities | null): CoreError | null;
