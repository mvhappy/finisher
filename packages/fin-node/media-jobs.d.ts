// The media job calls of `Engine` (re-exported by `index.d.ts`, merged into the class by `engine.d.ts`): the
// inputs `finisherd`'s media kinds prepare before a worker runs, and an export's pre-submit
// facts. Types only; the calls are `Engine` methods in `engine.js`.
//
// Schema 9 (arch D40): a record names an asset's file by a root and a path below it. Each call
// that reads originals takes `roots` first, the `Roots` JSON `{project, libraries: {id: dir},
// folders: {id: dir}}` (`apps/finisherd/src/media/roots.ts` `rootsOf`), and rejects
// `INVALID_REQUEST {field: "roots"}` for one that does not parse; an asset whose root has no
// folder there is `unmapped` (its original missing, as `ORIGINALS_MISSING {reason}` refuses).

/** The optional inputs of `Engine.prepareMediaJob`. */
export interface PrepareMediaOptions {
  /** The server's font cache root, recorded in the manifest. */
  fontCache?: string | null;
  /** The job's `LookParams` as JSON: `params.json` is these with `planSamples` filled in. */
  paramsJson?: string | null;
}

/** The optional inputs of `Engine.renderFacts`: `rev`, the rev to read (the head when absent). */
export interface RenderFactsOptions {
  rev?: number | null;
}

/** The inputs of `Engine.prepareRenderJob` beside its arguments. */
export interface PrepareRenderOptions {
  /** The server's font cache root, recorded in the manifest (never a source). */
  fontCache?: string | null;
  /**
   * Required: the job's `RenderParams` as JSON, with the `factsDigest` preflight answered.
   * Its `branch`, `rev`, `timeline`, `from` and `to` must equal the call's arguments.
   * `params.json` is these with `planSamples` and `audioPlan` filled in.
   */
  paramsJson: string;
  /** The cached `media.capabilities` answer (v2) as JSON; the static tables when absent. */
  capsJson?: string | null;
  /** Whether the job holds an `hwenc` slot; absent: it does. Without one the plan keeps no hardware encoder. */
  hardware?: boolean | null;
}

/** The media job calls `Engine` has (6A, 6B-1, 6C, 6D, 6E). */
export interface EngineMediaJobs {
  /**
   * Prepares a `media.look` job's inputs (plan 6A Task 12): evaluates the plan of `timeline` on
   * `branch`'s head at every time of `at` (rational seconds), and writes `snapshot.json`
   * (`JobSnapshot`), `manifest.json` (`RenderManifest`: the assets the plans reference, once
   * each, with the facts the worker's opener checks, or `original: null` for a file that is
   * missing; the font cache root `options.fontCache` and the project's font asset files) and,
   * given `options.paramsJson` (the job's `LookParams`), `params.json` (the same with `planSamples` filled)
   * into `inputDir` (the job's `in/` directory, which must exist). Resolves to
   * `{ rev, planSamples: [{ at, blake3 }] }` as JSON: the rev snapshotted and the BLAKE3 of the
   * plan's compact JSON (what `evalFrame` returns) at each time. Rejects as `evalFrame` does
   * (`INVALID_RANGE` past the timeline's end, `NOT_FOUND` for an unknown timeline).
   */
  prepareMediaJob(
    roots: string,
    branch: string,
    timeline: string,
    at: string[],
    inputDir: string,
    options?: PrepareMediaOptions | null,
  ): Promise<string>;
  /**
   * Prepares a job about one asset (plan 6B-1 Task 11: `media.probeDeep`): writes
   * `manifest.json` (`RenderManifest` naming only `asset` of `branch`'s head, `original: null`
   * when its file is missing) into `inputDir` (the job's existing `in/`). Resolves to
   * `{ rev, fingerprint, sources }` as JSON: the rev read, the asset's fingerprint there and the
   * original's path (none when missing). Rejects `ASSET_NOT_FOUND`, and `ASSET_TYPE_UNSUPPORTED`
   * for an asset that is not `media`.
   */
  prepareAssetJob(roots: string, branch: string, asset: string, inputDir: string): Promise<string>;
  /** 6D Task 17 (`matte_job.rs`): a video asset's matte shape, `{rev, fingerprint, frames, width, height}` JSON. */
  matteSource(roots: string, branch: string, source: string): Promise<string>;
  /** A `media.matteEncode`'s `in/`: `table.bin` and the staged chunks, checked; `{rev, fingerprint, frames, chunks}` JSON. */
  prepareMatteJob(roots: string, branch: string, paramsJson: string, stagedDir: string, inputDir: string): Promise<string>;
  /**
   * Prepares a `media.listen` (6C Task 21): writes `snapshot.json`, `manifest.json` (the assets
   * the audio plan of `[from, to)` references) and, with `paramsJson` (the job's `ListenParams`),
   * `params.json` with the plan samples filled into `inputDir` (the job's existing `in/`).
   * Resolves to `{ rev, planSamples, sources }` as JSON: one sample per 10 s window of the range.
   * `INVALID_RANGE` past the timeline's end or over a day; `rev` is the one the caller read.
   */
  prepareListenJob(roots: string, branch: string, timeline: string, from: string, to: string, inputDir: string, paramsJson?: string | null, rev?: number | null): Promise<string>;
  /**
   * Resolves to the `RenderFacts` JSON (6E Task 7a) of `[from, to)` (rational seconds; `[0, end)`
   * by default) of `timeline` on `branch`, at the head or `options.rev`: the range, what it
   * reaches, each original's state and fast fingerprint, the media originals' codecs. Writes
   * nothing. Rejects `NOT_FOUND`, `INVALID_RANGE`, `INVALID_TIME`, `REV_UNAVAILABLE`.
   */
  renderFacts(roots: string, branch: string, timeline: string, from?: string | null, to?: string | null, options?: RenderFactsOptions | null): Promise<string>;
  /**
   * Prepares a `media.render` job's inputs (6E Task 7b) at the rev preflight checked: reads
   * `branch` at `rev` (`REV_UNAVAILABLE` when the store cannot reconstruct it), reads the
   * render facts of `[from, to)` of `timeline` there again, runs the export preflight over them
   * (the template and purpose from the params, `options.capsJson` or the static tables; the
   * destination is the commit's to check) and compares them with `params.factsDigest`. Then
   * writes `snapshot.json`, `manifest.json` (every asset the range reaches, originals only,
   * never a proxy; the font files of the range's faces) and `params.json` (the params with
   * `planSamples` at `RenderRange::sample_frames` and `audioPlan` filled) into `inputDir` (the
   * job's existing `in/`). Resolves to `{ rev, planSamples, audioPlan, sources, sizeCap }` as JSON (`sizeCap`: the commit's cap, Decision 16).
   * `options.paramsJson` is required, and `branch`, `rev`, `timeline`, `from` and `to` must
   * equal its fields (`JOB_PARAMS_INVALID {field}`, before the store is read). Rejects the
   * preflight's first refusal by its code, `PLAN_MISMATCH {reason: "hash"}` for facts that moved
   * otherwise; a refused prepare writes nothing.
   */
  prepareRenderJob(roots: string, branch: string, rev: number, timeline: string, from: string, to: string, inputDir: string, options: PrepareRenderOptions): Promise<string>;
  /**
   * Sets where the project's font assets' locations lead (the `Roots` JSON, as above) and reads
   * what every branch pins again with them. Until it is called the project folder alone is
   * mapped. Call it after open and whenever a library or linked folder is added, mapped or
   * removed. Resolves to `null` JSON; rejects `INVALID_REQUEST {field: "roots"}`.
   */
  setRoots(roots: string): Promise<string>;
}
