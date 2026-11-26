// The `media.probe` kind (readiness audit MEDIAIO-2 part 2, agreed fix of 2026-11-17): the shallow
// probe of a file whose sample tables are over the in-process limit (`fin_probe::
// IN_PROCESS_MAX_SAMPLES`, 1,048,576 a track), in `fin-workers media`, **cold**: a cold spawn runs
// one job and exits, and the worker refuses the kind when warm. `asset.probe` and `asset.reprobe`
// submit it (`media/probe-worker.ts`) when their in-process probe answers `MEDIA_LIMIT
// {inProcessLimit}`; its answer is the `Probe` the in-process probe would give.
// - **The file is granted alone** (the per-file read grant): a catalogued library file as its
//   library's input with the grant narrowed to the file (`libraryFileReads`, as `media.proxy`'s),
//   any other file as the input `asset:probe` bound to the canonical path the in-process probe
//   opened (a `legacy` location, `host.path`: never in the params), whose content the materialiser
//   checks against `params.fingerprint` before it grants it. The worker probes the one handle its
//   binding opens and refuses another fingerprint (`FILE_CHANGED`).
// - **One job per file** (`dedupe`: the fingerprint and `source`, the host's digest of the bound
//   file), at most [`PROBE_POOL`] at once (the `probe` pool), in the caller's project.
// - **Limits** (as `media.svgCheck`'s): the worker's own address-space limit on Linux (`RLIMIT_AS`,
//   4 GiB, set before it opens the file: `media_probe.rs`), the worker's sample limit (16 Mi a
//   track, `fin_probe::WORKER_MAX_SAMPLES`, every decoder's too; past it `MEDIA_LIMIT`), and the
//   host's memory rule below. One attempt.
import type { MediaProbeParams } from "@finisher/core-types";
import type { Probe } from "@finisher/contracts";
import { dirname } from "node:path";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { KindSpec, MemoryRule } from "../kinds.ts";
import { bindInputs, INPUT_FILES, libraryRequest, type MaterialiseRequest, workerLibraryFile } from "../materialiser.ts";
import { libraryFileReads } from "./media.proxy.ts";
import { mediaJournal } from "./media.journal.ts";
import type { MediaKindRegister } from "./media.look.ts";

export const MEDIA_PROBE = "media.probe";
/** The probe's time limit (s): an open at the worker's sample limit takes a few seconds. */
export const MEDIA_PROBE_TIMEOUT_S = 60;
/**
 * Memory, sized to the 16 Mi-sample cap (#224, the owner's decision of 2026-11-26): a cold worker
 * reading two tracks at it in the worst shapes (an MP4's tables, a fragmented MP4, a WebM) peaks
 * at 2,701 MiB resident on Linux (`fin-workers` `tests/media_probe_cap.rs`), so 3.5 GiB where the
 * kernel limits it (Linux cgroups). Its heap peaks at 3,264 MiB with a reallocation counted as a
 * copy (`fin_probe::WORKER_HEAP_PEAK` bounds it at 3.5 GiB), what a Windows job object's commit
 * charge sees, and a sampler may miss a brief peak: 5 GiB there and where the host only samples
 * (macOS, Linux without delegated cgroups). The worker's own address-space limit (4 GiB on Linux)
 * bounds it first. With the `probe` pool's 2 slots (`media.exportCheck` shares them) at most twice
 * that at once.
 */
export const MEDIA_PROBE_MEMORY: MemoryRule = { fixedMiB: 3584, sampledMiB: 5120, commitMiB: 5120 };
/** The `asset:` id a non-library file is bound as (`fin_media::jobs::MEDIA_PROBE_ASSET`). */
export const MEDIA_PROBE_ASSET = "probe";

/** What the submitter leaves for `prepare` (`SubmitSpec.host`): the path a non-library file was probed at. */
export interface MediaProbeHost {
  /** Canonical and absolute: the file the in-process probe opened. */
  readonly path: string;
}

export const isHost = (h: unknown): h is MediaProbeHost => typeof (h as Partial<MediaProbeHost> | null)?.path === "string";

/** The request that binds the job's one input (module docs). */
export function probeRequest(p: MediaProbeParams, host: unknown): MaterialiseRequest {
  if (p.file != null) {
    const file = p.file;
    return libraryRequest(file, (root) => libraryFileReads({ root, rel: file.rel }));
  }
  if (!isHost(host)) throw finError("JOB_FAILED", "a media.probe job carries no file to probe", { reason: "noHost" });
  return pathRequest(p.fingerprint, host.path);
}

/**
 * The request that binds the file at `path` (canonical, absolute) as the input `asset:probe`,
 * whose content the materialiser checks against `fingerprint` before it grants it (`media.probe`
 * and `media.exportCheck`).
 */
export function pathRequest(fingerprint: string, path: string): MaterialiseRequest {
  const name = `asset:${MEDIA_PROBE_ASSET}`;
  return {
    inputs: { version: 1, inputs: [{ name, kind: "file", source: { type: "asset", asset: MEDIA_PROBE_ASSET, legacy: true }, identity: { fingerprint } }] },
    // An absolute `legacy` path is found by itself; the roots only have to exist.
    roots: JSON.stringify({ project: dirname(path), libraries: {}, folders: {} }),
    legacy: { [MEDIA_PROBE_ASSET]: path },
  };
}

/** At most this many `media.probe` jobs run at once (the `probe` pool; `fin_probe::PROBE_PERMITS`). */
export const PROBE_POOL = 2;

/** `[kind, fingerprint, source, hash]`: concurrent probes of one file and content share a job. */
export const mediaProbeDedupe = (p: MediaProbeParams): string => JSON.stringify([MEDIA_PROBE, p.fingerprint, p.source, p.hash === true]);

/** `media.probe` v1. */
export function mediaProbeKind(over: { readonly timeoutS?: number; readonly memory?: MemoryRule } = {}): KindSpec<MediaProbeParams, Probe> {
  return {
    kind: MEDIA_PROBE,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    // One cpu slot and one of the two `probe` slots (`PROBE_POOL`, review S1).
    resources: ["cpu", "probe"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: over.timeoutS ?? MEDIA_PROBE_TIMEOUT_S,
    maxAttempts: 1,
    files: [...INPUT_FILES],
    memory: over.memory ?? MEDIA_PROBE_MEMORY,
    // One job per file and content (review S1): `source` is the host's digest of the bound file.
    dedupe: mediaProbeDedupe,
    // The library file's root, `expect` and `hydrate` are the host's (#327, #654).
    workerParams: (p) => (p.file == null ? p : { ...p, file: workerLibraryFile(p.file) }),
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.flatMap(Effect.try({ try: () => probeRequest(ctx.job.params, ctx.host), catch: toFinError }), (request) => Effect.asVoid(bindInputs(ctx, request))),
  };
}

/** Registers the kind: `asset.probe`'s cold probe of a file over the in-process sample limit (MEDIAIO-2 part 2; #230 plan Task 8). */
export const register: MediaKindRegister = (registry) => registry.registerKind(mediaProbeKind());
