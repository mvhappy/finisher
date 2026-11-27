// The 8C analysis host calls (plan 8C Task 16, Decisions 15-17 and the 2026-11-27 design
// decisions; spec 8 §3.6), after `calls.ts` decoded them, checked the job's authority, narrowed
// its rights and checked permission and branch reach:
// - `media.pcm {asset | fingerprint, range?, rate, channels}` copies a range of the input's
//   cached `pcm16m` feed into this cold job's `in/` (fin-node's `copyPcmRange`: fin-media's one
//   checked reader, `fin_shm::write_input_from`), as `pcm-<n>.f32`: for an analyze job the newest
//   current entry of its recipe's decoder class for its recipe's input, the newest for any other
//   (`pcm16mEntryFor`). Only 16 kHz mono is served
//   (`INVALID_REQUEST {reason: feed}`); at most 30 minutes a call, and a request without `range`
//   on a longer input is `MEDIA_LIMIT {limit: rangeMs}`, never a silent cut. A feed not cached is
//   `ARTIFACT_NOT_FOUND {reason: feedMissing, retryable}` (Decision 16).
// - `analysis.get {ref, delivery, page?, expect?}`: a copy in `in/` (`artifact-<n>.json`) or
//   inline pages of the stored bytes (`PAGE_BYTES` each, page 0's `contentBlake3` sent back as
//   `expect`, a mismatch `ARTIFACT_STALE`), any kind; the bytes' BLAKE3 is checked against the
//   entry once per (job, ref) (`ANALYSIS_FAILED {stage: read}`), and the artifact is pinned for
//   the job until it ends.
// - `analysis.find {fingerprint, kind}`: `{ref?}`, the newest artifact of the kind whose recipe
//   has this host's runtime class (when it has an ONNX Runtime; any otherwise).
// **Reach** (design decision 3): by `asset`, an asset of the job's project on the job's branch
// with the fingerprint its record holds (a job without a branch: `INVALID_REQUEST {reason:
// noProject}`); by `fingerprint`, the #684 evidence (`fingerprintReach`) under the narrowed
// rights, where a job without a project or branch has only a live catalogue row in a library the
// rights reach (`AnalyzeRun.input.fingerprint` is never trusted). `analysis.get` by ref answers
// an artifact that serves the job's project or whose input passes the same evidence. Neither read
// writes a serve link: a plugin's read is not a project's adoption. A miss is
// `ARTIFACT_NOT_FOUND`, whatever the cache holds for others.
// **Limits** (design decision 5): `media.pcm` and `analysis.get` copies count toward 4 GiB of
// `in/` per job (`MEDIA_LIMIT {limit: inputBytes}`), reserved before the copy and refunded when
// it fails; inline pages do not count. Every per-job state goes at `release`.
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { type FinError, isAgentSession, type JobView } from "@finisher/contracts";
import type { AnalysisGet, AnalysisFind, EntryMeta, JobRights, MediaPcm, RuntimeClass } from "@finisher/core-types";
import { blake3Hex, copyPcmRange, type MediaCache, mediaVersions } from "@finisher/fin-node";
import { Effect } from "effect";
import type { AnalysesService, AnalysisHold } from "../../analysis/api.ts";
import type { OrtRuntime } from "../../analysis/ort.ts";
import { type FingerprintReachDeps, fingerprintReach, type ReachAsset } from "../../analysis/reach.ts";
import { attempt, finError } from "../../errors.ts";
import { projectOfJob } from "../../jobs/kinds.ts";
import { pcmExtent } from "../../media/pcm.ts";
import { isColdKind } from "./cold.ts";

/** Design decision 5 and Decision 15: per call and per job. */
export const MAX_PCM_RANGE_MS = 30 * 60 * 1000;
export const MAX_JOB_INPUT_BYTES = 4 * 2 ** 30;
/** The only feed served in 8C: `pcm16m`'s rate and layout. */
export const PCM_RATE = 16_000;
export const PCM_CHANNELS = 1;
/** An inline page's bytes before base64 (`calls.ts` `PAGE_BYTES`, `CallLimits.pageBytes`). */
const INLINE_PAGE_BYTES = 768_000;

/** What the analysis calls read in the server. */
export interface AnalysisCallDeps {
  readonly analyses: () => AnalysesService | undefined;
  readonly media: () => Pick<MediaCache, "entriesFor" | "entryDir" | "pin" | "unpin"> | undefined;
  /** The server's evidence for `fingerprintReach` (vetted probes, catalogues, live checks). */
  readonly evidence: FingerprintReachDeps;
  /** This host's ONNX Runtime (`locateOrt`), whose version is the runtime class `analysis.find` asks for. */
  readonly ort: () => OrtRuntime | FinError;
  /**
   * Whether a vetted row (evidence 1) of `projectId` holds `fingerprint`, for any of its assets:
   * a job with a project and no branch (`plugin.analyze`) reaches its project's input this way.
   */
  readonly vettedHolds?: (projectId: string, fingerprint: string) => boolean;
  /** Tests: a lower `in/` budget per job. */
  readonly inputBytes?: number;
}

/** An asset record as the analysis calls read it. */
type AssetRecord = { readonly fingerprint?: unknown } & Record<string, unknown>;

/** One call, as `calls.ts` hands it over. */
export interface AnalysisCall {
  readonly job: JobView;
  /** The job's directory for this attempt (a cold job's holds its `in/`). */
  readonly jobDir: string | undefined;
  /** The job's rights narrowed by the live invoker. */
  readonly rights: JobRights;
  /** The job's branch, as checked (absent: a job without one). */
  readonly branch: string | undefined;
  /** The assets of the project on a branch (the store read, opaque to the plugin). */
  readonly assets: (project: string, branch: string) => Effect.Effect<Readonly<Record<string, AssetRecord>>, FinError>;
  /** A host-side refusal as the plugin may see it (`calls.ts` `opaque`). */
  readonly hide: (e: FinError) => FinError;
}

const isFinError = (v: unknown): v is FinError => v !== null && typeof v === "object" && typeof (v as { code?: unknown }).code === "string" && typeof (v as { message?: unknown }).message === "string";

const notFound = (details: { fingerprint?: string; asset?: string; artifact?: string; kind?: string }): FinError =>
  finError("ARTIFACT_NOT_FOUND", "nothing in this job's reach answers that", details, "ask for an input or artifact of the job's own project, or of a library it may read");

const feedMissing = (details: { fingerprint?: string; asset?: string }): FinError =>
  finError("ARTIFACT_NOT_FOUND", "the input's 16 kHz analysis feed is not cached yet", { ...details, reason: "feedMissing", retryable: true }, "the analysis is retried once; the host makes the feed before an analysis starts");

const inputLimit = (cap: number, used: number): FinError =>
  finError("MEDIA_LIMIT", `a job may copy at most ${cap} bytes into in/`, { limit: "inputBytes", maxBytes: cap, bytes: used }, "read less at once: page the input with ranges");

/** Whether `meta` is the `pcm16m` feed this build makes (its recipe, render and audio versions). */
export function currentPcm16m(meta: EntryMeta): boolean {
  const v = mediaVersions();
  const p = meta.params as { audioVersion?: unknown; rate?: unknown; layout?: unknown } | null;
  return meta.recipe === "pcm16m" && meta.recipeVersion === v.recipes["pcm16m"] && meta.renderVersion === v.renderVersion && p?.audioVersion === v.audioVersion && p?.rate === PCM_RATE && p?.layout === "mono" && meta.files.length > 0;
}

/**
 * The `pcm16m` entry a read takes (8C 17-run, review O4): the newest current one (`createdAt`,
 * then key), of `decoderClass` when one is named; `analysis.runLibrary` names the class of the
 * one it takes in its recipe, so the job reads exactly that entry.
 */
export function pcm16mEntryFor(entries: ReadonlyArray<EntryMeta>, decoderClass?: string): EntryMeta | undefined {
  return entries
    .filter((m) => currentPcm16m(m) && (decoderClass === undefined || m.decoderClass === decoderClass))
    .sort((a, b) => b.createdAt - a.createdAt || (a.key < b.key ? -1 : 1))[0];
}

/** The decoder class an analyze job's recipe names for the feed of its input `fingerprint` (none for another input or job). */
function recipeDecoderClass(job: JobView, fingerprint: string): string | undefined {
  if (job.kind !== "plugin.analyze") return undefined;
  const input = (job.params as { recipe?: { input?: { fingerprint?: unknown; feed?: { decoderClass?: unknown } } } } | null)?.recipe?.input;
  const d = input?.feed?.decoderClass;
  return input?.fingerprint === fingerprint && typeof d === "string" ? d : undefined;
}

export function makeAnalysisCalls() {
  /** `in/` bytes reserved per job. */
  const used = new Map<string, number>();
  /** The next file number per job. */
  const counters = new Map<string, number>();
  /** `<ref>\0<contentBlake3>` whose stored bytes a job checked. */
  const checked = new Map<string, Set<string>>();
  /** Artifacts a job read, pinned once each until it ends. */
  const holds = new Map<string, Map<string, AnalysisHold>>();
  /**
   * The input each job submitted by `job.submit` or `analysis.run` was checked against, by job
   * id: what a branchless job reaches besides (project-wide) its project's vetted rows; never
   * kept across a restart (its reads are then a miss), never another job's.
   */
  const inputs = new Map<string, string>();
  /** A number per `media.pcm` copy: each pins its entry under its own holder. */
  let copies = 0;

  const inDirOf = (c: AnalysisCall, method: string): Effect.Effect<string, FinError> =>
    isColdKind(c.job.kind) && c.jobDir !== undefined
      ? Effect.succeed(join(c.jobDir, "in"))
      : Effect.fail(finError("INVALID_REQUEST", `${method} delivers a file into in/, which only a cold job has`, { method, reason: "notCold" }, "ask for inline delivery from a warm job"));

  /** Reserves `bytes` of the job's `in/` budget; the refund. */
  const reserve = (job: string, bytes: number, cap: number): Effect.Effect<() => void, FinError> =>
    Effect.suspend(() => {
      const now = used.get(job) ?? 0;
      if (now + bytes > cap) return Effect.fail(inputLimit(cap, now));
      used.set(job, now + bytes);
      return Effect.succeed(() => used.set(job, Math.max(0, (used.get(job) ?? 0) - bytes)));
    });

  /** Writes the next free `<prefix>-<n><ext>` of `inDir` with `write` (an existing name is skipped). */
  const nextFile = <A>(job: string, prefix: string, ext: string, write: (name: string) => Promise<A>): Effect.Effect<{ name: string; value: A }, FinError> =>
    attempt(async () => {
      for (let tries = 0; ; tries++) {
        const n = counters.get(job) ?? 0;
        counters.set(job, n + 1);
        const name = `${prefix}-${n}${ext}`;
        try {
          return { name, value: await write(name) };
        } catch (e) {
          const err = e as { code?: string; details?: { reason?: unknown } };
          const exists = err.code === "EEXIST" || (err.code === "SHM_REFUSED" && err.details?.reason === "exists");
          if (!exists || tries >= 64) throw e;
        }
      }
    });

  /**
   * The scopes and libraries the evidence is asked under: `library.read` only with library
   * reach, and a catalogue row only of the libraries the rights name (all: every one).
   */
  const askOf = (rights: JobRights) => ({
    principal: { scopes: rights.scopes.filter((s) => s !== "library.read" || rights.libraries === "all" || rights.libraries.length > 0) as never },
    ...(rights.libraries === "all" ? {} : { libraries: [...rights.libraries] }),
  });

  /** Whether the server holds evidence that the job's project holds asset `asset`'s file (`record`, `fingerprint`). */
  const assetReached = (deps: AnalysisCallDeps, c: AnalysisCall, project: string, asset: string, record: AssetRecord, fingerprint: string): Effect.Effect<boolean, FinError> =>
    Effect.map(fingerprintReach(deps.evidence, { ...askOf(c.rights), projectId: project, assets: [{ asset, record, fingerprint }], live: true }), (got) => got.has(fingerprint));

  /**
   * Whether the job reaches `fingerprint` across projects (module docs): its project's assets on
   * its branch with that fingerprint, or, without a project and branch, a catalogue row alone.
   */
  const reached = (deps: AnalysisCallDeps, c: AnalysisCall, fingerprint: string, live = true): Effect.Effect<boolean, FinError> =>
    Effect.gen(function* () {
      const project = projectOfJob(c.job);
      let assets: ReachAsset[] = [];
      if (project !== undefined && c.branch !== undefined) {
        const all = yield* c.assets(project, c.branch);
        assets = Object.entries(all).flatMap(([asset, record]) => (record.fingerprint === fingerprint ? [{ asset, record, fingerprint }] : []));
      }
      const own = assets.length > 0;
      if (!own && project !== undefined && c.branch === undefined) {
        // A job with a project and no branch (`plugin.analyze`): the input it was admitted on,
        // which its submitter checked (`job.submit`, `analysis.run` after its own evidence, the
        // live check included, which the job cannot repeat; 17-run, owner decision 2026-11-27).
        // Project-wide rights also reach the project's vetted row of the fingerprint (#684
        // evidence 1 is keyed by project and asset, not by branch); branch-limited or agent
        // rights only the admitted input (re-check of 7212696e7): a vetted row of another
        // branch is no reach.
        if (inputs.get(c.job.id) === fingerprint) return true;
        const limited = c.rights.branch != null || isAgentSession(c.rights.principal);
        if (!limited && deps.vettedHolds?.(project, fingerprint) === true) return true;
      }
      // No asset of the project holds it: only a library row can (no vetted probe, no file).
      const ask = { ...askOf(c.rights), projectId: project ?? "", assets: own ? assets : [{ asset: "", record: null, fingerprint }], live: live && own };
      return (yield* fingerprintReach(own ? deps.evidence : { catalogued: deps.evidence.catalogued }, ask)).has(fingerprint);
    });

  const cacheOf = (deps: AnalysisCallDeps): Effect.Effect<AnalysesService, FinError> => {
    const a = deps.analyses();
    return a === undefined ? Effect.fail(finError("CACHE_IO", "the analysis cache is not open", { reason: "io", cache: "analysis" })) : Effect.succeed(a);
  };

  const mediaPcm = (deps: AnalysisCallDeps, c: AnalysisCall, p: MediaPcm): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      if (p.rate !== PCM_RATE || p.channels !== PCM_CHANNELS) {
        return yield* Effect.fail(finError("INVALID_REQUEST", `only ${PCM_RATE} Hz mono is served`, { method: "media.pcm", field: "rate", reason: "feed", rate: p.rate, channels: p.channels }, `ask for rate ${PCM_RATE} and channels ${PCM_CHANNELS}`));
      }
      const range = p.range;
      if (range !== undefined && range.toMs - range.fromMs > MAX_PCM_RANGE_MS) {
        return yield* Effect.fail(finError("MEDIA_LIMIT", `one media.pcm call copies at most ${MAX_PCM_RANGE_MS} ms`, { limit: "rangeMs", max: MAX_PCM_RANGE_MS }, "page the input with ranges of at most 30 minutes"));
      }
      const inDir = yield* inDirOf(c, "media.pcm");
      let fingerprint: string;
      const named = p.asset !== undefined ? { asset: p.asset } : { fingerprint: p.fingerprint ?? "" };
      if (p.asset !== undefined) {
        const project = projectOfJob(c.job);
        if (project === undefined || c.branch === undefined) {
          return yield* Effect.fail(finError("INVALID_REQUEST", "an asset is read on the job's branch, and this job has none", { method: "media.pcm", reason: "noProject" }, "name the input by its fingerprint"));
        }
        const all = yield* c.assets(project, c.branch);
        const a = Object.hasOwn(all, p.asset) ? all[p.asset] : undefined;
        if (a === undefined || typeof a.fingerprint !== "string") return yield* Effect.fail(notFound(named));
        // The record's fingerprint is the client's word: the server's own evidence decides (#684 review).
        if (!(yield* assetReached(deps, c, project, p.asset, a, a.fingerprint))) return yield* Effect.fail(notFound(named));
        fingerprint = a.fingerprint;
      } else {
        fingerprint = p.fingerprint ?? "";
        if (!(yield* reached(deps, c, fingerprint))) return yield* Effect.fail(notFound(named));
      }
      const media = deps.media();
      if (media === undefined) return yield* Effect.fail(feedMissing(named));
      const entries = yield* Effect.mapError(attempt(() => media.entriesFor({ fingerprint })), c.hide);
      // An analysis reads its recipe's input from the entry of the recipe's decoder class (review
      // O4); any other input, or another job, the newest (re-check 2: a second input's class is
      // not the recipe's to name).
      const meta = pcm16mEntryFor(entries, recipeDecoderClass(c.job, fingerprint));
      const extent = meta === undefined ? undefined : pcmExtent(meta);
      const dir = meta === undefined ? null : media.entryDir(meta.key);
      if (meta === undefined || extent === undefined || dir === null) return yield* Effect.fail(feedMissing(named));
      const perMs = PCM_RATE / 1000;
      if (range === undefined && extent.frames > MAX_PCM_RANGE_MS * perMs) {
        return yield* Effect.fail(finError("MEDIA_LIMIT", "the input is longer than one media.pcm call copies: name a range", { limit: "rangeMs", max: MAX_PCM_RANGE_MS, value: Math.floor(extent.frames / perMs) }, "page the input with ranges of at most 30 minutes"));
      }
      const start = range === undefined ? 0 : range.fromMs * perMs;
      if (start >= extent.frames) {
        return yield* Effect.fail(finError("INVALID_REQUEST", "the range starts past the input's end", { method: "media.pcm", field: "range", reason: "pastEnd", inputMs: Math.floor(extent.frames / perMs) }));
      }
      const frames = Math.min(range === undefined ? extent.frames : range.toMs * perMs - start, extent.frames - start);
      const refund = yield* reserve(c.job.id, frames * 4 * PCM_CHANNELS, deps.inputBytes ?? MAX_JOB_INPUT_BYTES);
      // Its own holder: a copy that ends never drops another copy's pin.
      const holder = `job:${c.job.id}-c${++copies}`;
      const copied = yield* Effect.ensuring(
        Effect.gen(function* () {
          yield* Effect.mapError(attempt(() => media.pin(meta.key, holder)), c.hide);
          return yield* Effect.mapError(
            nextFile(c.job.id, "pcm", ".f32", (name) => copyPcmRange(dir, meta.key, inDir, name, start, frames)),
            c.hide,
          );
        }),
        Effect.promise(() => media.unpin(meta.key, holder).catch(() => false)),
      ).pipe(Effect.tapError(() => Effect.sync(refund)));
      return { file: copied.name, rate: PCM_RATE, channels: PCM_CHANNELS, frames: copied.value.frames, startSample: copied.value.startSample };
    });

  /** The entry `ref` names that the job reaches (module docs), pinned for the job. */
  const entryOf = (deps: AnalysisCallDeps, c: AnalysisCall, ref: string) =>
    Effect.gen(function* () {
      const analyses = yield* cacheOf(deps);
      const project = projectOfJob(c.job);
      let entry = project === undefined ? undefined : yield* analyses.get(ref, project);
      if (entry === undefined) {
        const any = yield* analyses.get(ref);
        if (any !== undefined && (yield* reached(deps, c, any.fingerprint))) entry = any;
      }
      if (entry === undefined) return yield* Effect.fail(notFound({ artifact: ref }));
      const held = holds.get(c.job.id) ?? new Map<string, AnalysisHold>();
      holds.set(c.job.id, held);
      if (!held.has(entry.artifact)) held.set(entry.artifact, yield* analyses.pin(`job:${c.job.id}`, [entry.artifact]));
      return { analyses, entry };
    });

  /** The stored bytes of `entry`, their BLAKE3 checked once per (job, ref). */
  const bytesOf = (c: AnalysisCall, analyses: AnalysesService, entry: { artifact: string; bytes: number; contentBlake3: string }) =>
    Effect.gen(function* () {
      const failed = finError("ANALYSIS_FAILED", "the stored artifact is not the one the cache lists", { stage: "read", artifact: entry.artifact }, "analyze the input again");
      const file = analyses.cache?.fileOf(entry.artifact) ?? null;
      if (file === null) return yield* Effect.fail(failed);
      const bytes = yield* Effect.mapError(attempt(() => readFile(file)), () => failed);
      const seen = checked.get(c.job.id) ?? new Set<string>();
      const id = `${entry.artifact}\u0000${entry.contentBlake3}`;
      if (bytes.length !== entry.bytes || (!seen.has(id) && blake3Hex(bytes) !== entry.contentBlake3)) return yield* Effect.fail(failed);
      seen.add(id);
      checked.set(c.job.id, seen);
      return bytes;
    });

  const analysisGet = (deps: AnalysisCallDeps, c: AnalysisCall, p: AnalysisGet): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      if (p.expect !== undefined && !/^[0-9a-f]{64}$/.test(p.expect)) return yield* Effect.fail(finError("INVALID_REQUEST", "expect is a contentBlake3 (64 lower-case hex digits)", { method: "analysis.get", field: "expect" }));
      if (p.delivery === "file") {
        const inDir = yield* inDirOf(c, "analysis.get");
        const { analyses, entry } = yield* entryOf(deps, c, p.ref);
        const refund = yield* reserve(c.job.id, entry.bytes, deps.inputBytes ?? MAX_JOB_INPUT_BYTES);
        const written = yield* Effect.gen(function* () {
          const bytes = yield* bytesOf(c, analyses, entry);
          return yield* Effect.mapError(
            nextFile(c.job.id, "artifact", ".json", (name) => writeFile(join(inDir, name), bytes, { flag: "wx", mode: 0o600 })),
            c.hide,
          );
        }).pipe(Effect.tapError(() => Effect.sync(refund)));
        return { file: written.name, bytes: entry.bytes, contentBlake3: entry.contentBlake3 };
      }
      const page = p.page ?? 0;
      if (page > 0 && p.expect === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", "a page after the first sends page 0's contentBlake3 as expect", { method: "analysis.get", field: "expect", reason: "pinned" }));
      const { analyses, entry } = yield* entryOf(deps, c, p.ref);
      if (p.expect !== undefined && p.expect !== entry.contentBlake3) {
        return yield* Effect.fail(finError("ARTIFACT_STALE", "the artifact is not the one its first page came from", { artifact: entry.artifact, reason: "content", expected: p.expect, actual: entry.contentBlake3 }, "read it again from page 0"));
      }
      const pages = Math.max(1, Math.ceil(entry.bytes / INLINE_PAGE_BYTES));
      if (page >= pages) return yield* Effect.fail(finError("INVALID_REQUEST", `page ${page} is past the artifact's ${pages} pages`, { method: "analysis.get", page, pages }));
      const bytes = yield* bytesOf(c, analyses, entry);
      const data = bytes.subarray(page * INLINE_PAGE_BYTES, (page + 1) * INLINE_PAGE_BYTES).toString("base64");
      return { page, pages, bytes: entry.bytes, contentBlake3: entry.contentBlake3, data };
    });

  const analysisFind = (deps: AnalysisCallDeps, c: AnalysisCall, p: AnalysisFind): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      const analyses = yield* cacheOf(deps);
      const ort = deps.ort();
      // Without an ONNX Runtime this host has no runtime class: any artifact's answers.
      const runtime: RuntimeClass | undefined = isFinError(ort) ? undefined : { ort: ort.version, provider: "cpu" };
      const project = projectOfJob(c.job);
      const own = project === undefined ? undefined : yield* analyses.find(p.fingerprint, p.kind, { ...(runtime === undefined ? {} : { runtime }), projectId: project });
      // The evidence is asked whatever the cache holds (the file is read only while nothing serves the project).
      const hit = (yield* reached(deps, c, p.fingerprint, own === undefined)) ? yield* analyses.find(p.fingerprint, p.kind, runtime === undefined ? {} : { runtime }) : own;
      return hit === undefined ? {} : { ref: hit.artifact };
    });

  return {
    act(deps: AnalysisCallDeps | undefined, c: AnalysisCall, method: "media.pcm" | "analysis.get" | "analysis.find", params: unknown): Effect.Effect<unknown, FinError> {
      if (deps === undefined) return Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not serve analysis calls", { method }));
      switch (method) {
        case "media.pcm":
          return mediaPcm(deps, c, params as MediaPcm);
        case "analysis.get":
          return analysisGet(deps, c, params as AnalysisGet);
        case "analysis.find":
          return analysisFind(deps, c, params as AnalysisFind);
      }
    },
    /** `job` ended: its budget, file numbers, checks and pins go. */
    release(job: string): void {
      used.delete(job);
      counters.delete(job);
      checked.delete(job);
      inputs.delete(job);
      for (const h of holds.get(job)?.values() ?? []) h.release();
      holds.delete(job);
    },
    /** Whether the job reaches `fingerprint` (`job.submit`'s check of a run's input, #684 review B1). */
    reaches: (deps: AnalysisCallDeps | undefined, c: AnalysisCall, fingerprint: string): Effect.Effect<boolean, FinError> => (deps === undefined ? Effect.succeed(false) : reached(deps, c, fingerprint)),
    /** `job` was submitted on `fingerprint`, which its submitter reached (`job.submit`, `analysis.run`). */
    admit: (job: string, fingerprint: string): void => void inputs.set(job, fingerprint),
    /** How many artifacts `job` holds pinned (tests). */
    holdsOf: (job: string): number => holds.get(job)?.size ?? 0,
    /** The `in/` bytes `job` holds reserved (tests). */
    usedBytes: (job: string): number => used.get(job) ?? 0,
  };
}

export type AnalysisCalls = ReturnType<typeof makeAnalysisCalls>;
