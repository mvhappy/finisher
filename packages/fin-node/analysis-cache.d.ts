// Types of `analysis-cache.js` (re-exported by `index.d.ts`): the server's analysis cache (plan
// 8C Task 14; sub-project 8 spec §8.1).
import type {
  AnalyzeResult,
  AnalysisCacheStatus,
  AnalysisCommitted,
  AnalysisEntry,
  AnalysisGcResult,
  ArtifactKind,
  Mark,
  MarkSet,
  Recipe,
  RuntimeClass,
  SchemaSubset,
  Transcript,
} from "@finisher/core-types";

export type { AnalysisCacheStatus, AnalysisCommitted, AnalysisEntry, AnalysisGcResult };

/**
 * `ar:<kind>:<hex16>` of `recipe` (fin-core's canonical JSON and BLAKE3, the one implementation;
 * Decision 1). Throws `INVALID_REQUEST` for a recipe the canonical form refuses (a float in
 * `params`, a bad model hash, an empty name) or a name that is not a kind. `kind` is a built-in's
 * bare name (`transcript`) or a pack's `@<publisher>/<name>:<kind>` (#313): the ref is then
 * `ar:@acme/vision:faces:<hex16>` (parsed from both ends; at most 190 characters).
 */
export declare function analysisArtifactRef(recipe: Recipe, kind: ArtifactKind): string;

/**
 * `tag` in the one spelling a recipe's `input.language` holds (fin-core's `canonical_language`,
 * 8C Task 17-run): RFC 5646's case convention, so `de` and `DE`, `pt-br` and `pt-BR` are one
 * recipe. Throws `INVALID_REQUEST {field: language, reason: language}` for a malformed tag.
 */
export declare function analysisLanguage(tag: string): string;

/**
 * An `analyze` job's answer as the host takes it (8C Task 15): fin-plugin-api's `AnalyzeResult`
 * (unknown fields refused) whose every artifact has a plain output name and a well-formed
 * `contentBlake3`. Throws `PLUGIN_OUTPUT_INVALID {reason: schema, rule: decode | output}`, whose
 * message and details never repeat the plugin's text.
 */
export declare function analyzeResultCheck(result: unknown): AnalyzeResult;

/** What `copyPcmRange` wrote into a job's `in/`. */
export interface CopiedPcm {
  /** Sample frames in the file. */
  readonly frames: number;
  /** The first frame's index in the whole entry. */
  readonly startSample: number;
  readonly bytes: number;
}

/**
 * The `media.pcm` host call's copy (8C Task 16, Decision 15): frames `[startFrame, startFrame +
 * frames)` of the PCM cache entry `key` in `entryDir` (the host's own path), clipped to its end,
 * written as `inDir/name` (`f32` little-endian, made new) through fin-media's one checked reader
 * (the meta recomputes `key`; every chunk its listed size and BLAKE3; no link at any segment).
 * Rejects `PLAN_MISMATCH {reason: cacheEntry}`, `SHM_REFUSED {reason}` (an existing name:
 * `exists`), `INVALID_REQUEST {field: range, reason: pastEnd}`; a refusal leaves nothing.
 */
export declare function copyPcmRange(entryDir: string, key: string, inDir: string, name: string, startFrame: number, frames: number): Promise<CopiedPcm>;

/** A page of a cached transcript (8C Task 17): the words from `cursor`, the segments that start at them, the silences up to `next`'s first word. */
export interface TranscriptPage {
  readonly artifact: string;
  readonly kind: string;
  readonly fingerprint: string;
  readonly contentBlake3: string;
  readonly bytes: number;
  readonly durationMs: number;
  readonly createdAt: number;
  /** The recipe's analyzer (`spec.analyzer`) and its version. */
  readonly analyzer: string;
  readonly analyzerVersion: string;
  readonly wordCount: number;
  /** The items (words, segments, silences in reading order) read before this page. */
  readonly cursor: number;
  /** The next page's cursor; `null` after the last item. */
  readonly nextCursor: number | null;
  /** Where this page's words, segments and silences start in the transcript's arrays. */
  readonly firstWord: number;
  readonly firstSegment: number;
  readonly firstSilence: number;
  /** The slice of the stored transcript: its language and models, and this page's items. */
  readonly transcript: Transcript;
}

/** `transcriptMarks`'s answer: fin-core's `Marks` (`step` as `every`) with the ref and content hash. */
export interface TranscriptMarks {
  readonly artifact: string;
  readonly contentBlake3: string;
  readonly set: MarkSet;
  readonly fromMs: number;
  readonly toMs: number;
  readonly total: number;
  readonly every: number;
  readonly marks: Mark[];
}

/** What the adoption at open did. */
export interface AnalysisCacheOpenReport {
  /** Artifacts without a row whose meta parsed, recipe recomputed their id and hash matched. */
  readonly adopted: number;
  /** Artifacts that did not (an artifact and its meta count once), and stray names, deleted. */
  readonly deleted: number;
  /** Rows whose files were gone. */
  readonly dropped: number;
  /** The index did not open (another schema version, damaged) and was made anew. */
  readonly indexReplaced: boolean;
  /** What could not be done and was left (a staging file that would not go). */
  readonly warnings: string[];
}

/** One artifact to commit from an exited job's `out/` (Decision 14). */
export interface AnalysisCommitArgs {
  /** The job's `out/` (absolute; the host's own path). */
  readonly outDir: string;
  /** The plain name the plugin's `AnalyzeResult` declares (`[a-z0-9][a-z0-9._-]{0,63}`). */
  readonly file: string;
  readonly bytes: number;
  readonly contentBlake3: string;
  /** The host's id of `recipe` (computed before the job ran). */
  readonly artifact: string;
  readonly recipe: Recipe;
  /** The input's duration the content is validated against. */
  readonly durationMs: number;
  /** The projects the artifact serves (none for a library stage). */
  readonly projects?: ReadonlyArray<string>;
  /**
   * The producing analyzer's `artifactSchema` (8B's subset; #451): required for a pack's kind
   * and refused for a built-in (`INVALID_REQUEST {reason: artifactSchema}`, before the file is
   * read); fin-node compiles it per commit.
   */
  readonly schema?: SchemaSubset;
}

/**
 * `<server-data>/cache/analysis/`: `<kind>/<hex16>.json` (the artifact's bytes) beside the host's
 * `<hex16>.meta.json`, indexed in `index.db` (SQLite, WAL) by fin-node only; plugins never see a
 * cache path. `<kind>/` is a built-in's name (`transcript/`) or, for a pack's kind
 * `@<publisher>/<name>:<kind>`, `@<publisher>/<name>/<kind>/` (no `:` in a path segment; #313), `<kind>` with each uppercase
 * letter written `_` and its lowercase (`fAces` → `f_aces/`; #460).
 * A pack kind's commit checks that the copy is a JSON object (at most 64 MiB, `rule: object`) and
 * matches the `schema` passed with it (`rule: artifactSchema`, with `problems: [{path, reason}]`,
 * at most 16, and `truncated`); its entries are listed, counted in `status().byKind` under the
 * full name, served by ref and evicted whether or not the pack is installed, and an entry adopted
 * at open is not validated. Every call runs in order on the cache's own thread. Errors:
 * `PLUGIN_OUTPUT_INVALID {reason: link | notRegular | linked | size | truncated | schema, rule?,
 * problems?, truncated?, cached?, cause?}` (a commit's refusal of the plugin's output, never retried; `notRegular` also covers an
 * output the host cannot open or read, any I/O failure on the plugin's own file, `EACCES` and
 * `EMFILE` included, with the OS error as `cause`: attributed to the plugin and never retried;
 * neither the details nor the message name a host path), `CACHE_IO {reason: io | index}` (the host's staging, rename or index),
 * `INVALID_REQUEST` (the host's own mistake: a recipe that does not make its ref, an `outDir`
 * that is not absolute, a malformed holder or project id, a pack kind's commit without a `schema`,
 * a built-in's with one, or a `schema` outside the subset).
 */
export declare class AnalysisCache {
  private constructor();
  /** Opens (creating) the cache with a cap of `capBytes` (absent: 2 GiB) and adopts what a crash left. */
  static open(serverData: string, capBytes?: number): Promise<AnalysisCache>;
  openReport(): AnalysisCacheOpenReport;
  /** Closes the cache once every call before it is done; every later call rejects `CACHE_IO {reason: io}`. */
  close(): Promise<void>;
  /** The host's path of the artifact file (whether or not it exists); `null` for a malformed ref. */
  fileOf(ref: string): string | null;
  /**
   * The checked commit (call it once the job's process has exited): plain name, `fin-shm`'s
   * checks, exactly the declared size, a positional-read copy, its BLAKE3, the copy parsed and
   * validated, then renamed into place and indexed; evicts down to the cap. The same ref again is
   * checked the same way and answers the existing entry (`existed: true`), adding the projects,
   * unless the cached copy of a pack kind fails the `schema` passed: the commit is then refused
   * (`PLUGIN_OUTPUT_INVALID {reason: schema, rule: artifactSchema, cached: true, problems,
   * truncated}`) with nothing changed (#451).
   */
  commit(args: AnalysisCommitArgs): Promise<AnalysisCommitted>;
  /** The entry, its last use set to now; `null` when there is none or, with `projectId`, when it does not serve it. */
  get(ref: string, projectId?: string): Promise<AnalysisEntry | null>;
  /** The newest entry of `kind` for `fingerprint` (of `runtime`'s class; serving `projectId`). */
  find(
    fingerprint: string,
    kind: ArtifactKind,
    options?: { readonly runtime?: RuntimeClass; readonly projectId?: string },
  ): Promise<AnalysisEntry | null>;
  /** Records that `ref` serves `projectId` (reach); false when there is no such entry. */
  serve(projectId: string, ref: string): Promise<boolean>;
  projectsOf(ref: string): Promise<string[]>;
  /** Pins `ref` for `holder` (`job:<id>`, `project:<id>`, `refresh:<branch>:<txId>`); false when there is no such entry. */
  pin(ref: string, holder: string): Promise<boolean>;
  /**
   * Pins every entry made from the content `fingerprint` for `holder` (`refresh:<branch>:<txId>`: an
   * automatic refresh's old content while it can be undone, 6E Task 29); how many it newly pinned.
   */
  pinFingerprint(fingerprint: string, holder: string): Promise<number>;
  unpin(ref: string, holder: string): Promise<boolean>;
  /** Removes every pin of `holder`; how many. */
  release(holder: string): Promise<number>;
  pinsOf(ref: string): Promise<string[]>;
  status(): Promise<AnalysisCacheStatus>;
  /**
   * The page of transcript `ref` from item `cursor` whose JSON is at most `maxBytes` (64 KiB to
   * 768,000, checked first; at least one item), after `expect` (the first page's `contentBlake3`) is checked
   * (`ARTIFACT_STALE {reason: content}`). The read neither touches nor reaches: find the entry
   * first (`get`, `find`). The bytes are checked against their hash and the transcript is
   * validated (`ANALYSIS_FAILED {stage: read, rule, at?}`: adopted artifacts are not validated
   * at open); a ref with no entry or file is `ARTIFACT_NOT_FOUND`, another kind `INVALID_REQUEST`.
   */
  transcriptPage(ref: string, cursor: number, maxBytes: number, expect?: string): Promise<TranscriptPage>;
  /** fin-core's `marks` of transcript `ref` (`maxMarks` 1 to 2000), with its `artifact` and `contentBlake3`. */
  transcriptMarks(ref: string, set: string, fromMs: number, toMs: number, maxMarks: number): Promise<TranscriptMarks>;
  /**
   * The newest entry of each kind made from any of `fingerprints` and every entry serving
   * `projectId` (`served`), untouched: by fingerprint, kind, newest first.
   */
  listing(fingerprints: ReadonlyArray<string>, projectId?: string): Promise<Array<AnalysisEntry & { served: boolean }>>;
  /** Evicts unpinned entries, least recently used first, down to `targetBytes` (at most the cap). */
  gc(targetBytes?: number): Promise<AnalysisGcResult>;
  /** Sets the cap (absent: 2 GiB) and evicts down to it. */
  setCap(capBytes?: number): Promise<AnalysisGcResult>;
}
