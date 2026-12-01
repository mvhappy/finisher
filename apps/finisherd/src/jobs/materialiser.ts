// The job-input materialiser seam (#327, arch D38; plan 2026-11-23-arch-job-inputs.md Task 5):
// the one object that stands between a job and where its inputs come from. A media job's
// documents name inputs (`in/inputs.json`, `fin_media::jobs::JobInputs`), never places; the
// materialiser makes them present where the job's worker runs and writes the binding there
// (`in/inputs.local.json`, the one file of a job directory that may hold a host path).
//
// - **`materialise`** runs in a kind's `prepare` (`PrepareCtx.materialise`), after the kind wrote
//   its documents. Its `reads` are the sandbox read grants; the engine keeps them with the job,
//   host-only (`withInputReads`: never in `start.job.extra`), so a retry that reuses a prepared
//   directory reuses its binding and its grants, and a new directory is bound afresh.
// - **`collect`** brings `out/` back to the host before `onSucceeded` (local: nothing to do);
//   **`release`** drops what `materialise` made once the job's directory goes (local: nothing
//   beyond the job directory). Both are idempotent.
// - **`LocalJobInputMaterialiser`** binds through `fin-node`'s `materialiseMediaInputs`: originals
//   and font files under the project's roots (6A's grant and refusal rules), media-cache entries
//   under the cache's root, the server's font cache, library files under their library's root.
//   It moves nothing off the machine, so it never asks for an input's content hash; **a remote
//   materialiser must** (D40: `identity.contentHash` is required before an asset, a font or a
//   library file leaves the machine, `ASSET_HASH_MISSING`), and the cell binds its own.
import { readFile } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError, MappedFile } from "@finisher/contracts";
import type { Bound, BoundFile, InputBinding, JobInput, JobInputs } from "@finisher/core-types";
import { type MediaCache, materialiseMediaInputs } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { ORIGINAL_FS, type OriginalFs } from "../media/original-fs.ts";
import type { Roots } from "../media/roots.ts";

/** Where a job's worker runs: the open core places every job here. */
export type Placement = "local";

export interface MaterialiseJob {
  readonly id: string;
  readonly kind: string;
  readonly family: string;
  /** The job's `in/` directory on this host. */
  readonly inDir: string;
  readonly placement: Placement;
}

/** A library file's catalogue facts, for its `library:<id>` input. */
export interface LibraryFileFacts {
  /** The library's canonical root (host-only in the job's params); absent: `libraryRoot`'s. */
  readonly root?: string;
  /** `fin-library`'s `Expect` of the file the job names. */
  readonly expect: unknown;
  readonly hydrate: boolean;
  /** The grants under the library's root (default: the root itself). */
  readonly reads?: (root: string) => Promise<ReadonlyArray<string>>;
}

/** A library file as `media.proxy` and `media.pcm` params name it (`ProxyLibraryFile`). */
export interface LibraryFileParam {
  readonly library: string;
  readonly input?: string;
  readonly root?: string | null;
  readonly rel: unknown;
  /** Required at submit (`validateJobParams`); host only, as `root` and `hydrate`. */
  readonly expect?: unknown;
  readonly hydrate?: boolean;
}

/**
 * A library file param as the worker gets it: its library and `rel`, never the catalogue's
 * facts. `root`, `expect` and `hydrate` are host-only (#327, #654): the materialiser binds them
 * (`in/inputs.local.json`) and the worker reads the binding's (`fin-workers` `media/bound.rs`).
 */
export function workerLibraryFile<F extends LibraryFileParam>(file: F): Omit<F, "root" | "expect" | "hydrate"> {
  const { root: _root, expect: _expect, hydrate: _hydrate, ...rest } = file;
  return rest;
}

/** The request of a job about one library file: its input listed, its catalogue facts. */
export function libraryRequest(file: LibraryFileParam, reads?: (root: string) => Promise<ReadonlyArray<string>>): MaterialiseRequest {
  // A row queued before #327 names no input: its library's root is the one it means.
  const input: JobInput = { name: file.input ?? `library:${file.library}`, kind: "dir", source: { type: "library", library: file.library, rel: file.rel } };
  const facts: LibraryFileFacts = { expect: file.expect, hydrate: file.hydrate === true, ...(file.root == null ? {} : { root: file.root }), ...(reads === undefined ? {} : { reads }) };
  return { inputs: { version: 1, inputs: [input] }, libraries: { [file.library]: facts } };
}

/**
 * What the kind hands the materialiser beside the documents it wrote: host-only facts no job
 * document carries.
 */
export interface MaterialiseRequest {
  /** The project whose roots asset and font inputs lead under. */
  readonly projectId?: string;
  /** Its `Roots` JSON, as `onBranch` hands it to the prepare; absent: `rootsOf(projectId)`. */
  readonly roots?: string;
  /** A `legacy` asset's stored string, by asset id (the prepare's answer). */
  readonly legacy?: Readonly<Record<string, string>>;
  /** The input list, when the kind wrote none (`in/inputs.json` is written from it). */
  readonly inputs?: JobInputs;
  /** Inputs to add to the list the kind's prepare wrote (a waveform's `pcm48` entry). */
  readonly add?: ReadonlyArray<JobInput>;
  /** The server's font cache (`fonts`), when the job reads it; unbound otherwise. */
  readonly fontCache?: string;
  /** The media cache's root (`MediaCache.root`), when the job lists cache entries. */
  readonly cacheRoot?: string;
  /** Library files, by library id. */
  readonly libraries?: Readonly<Record<string, LibraryFileFacts>>;
}

/** An input bound absent, and why (`null`: not found). */
export interface AbsentInput {
  readonly input: string;
  readonly reason: string | null;
}

export interface Materialised {
  /** The sandbox read grants (canonical, host-only, never sent to a worker). */
  readonly reads: ReadonlyArray<string>;
  readonly absent: ReadonlyArray<AbsentInput>;
}

export interface JobInputMaterialiser {
  /** Makes the job's inputs present where its worker runs and writes the binding there. */
  materialise(job: MaterialiseJob, request: MaterialiseRequest): Effect.Effect<Materialised, FinError>;
  /** Brings `out/` back to the host before `onSucceeded` (local: nothing to do). */
  collect(job: MaterialiseJob): Effect.Effect<void, FinError>;
  /** Drops what `materialise` made for the job (local: nothing beyond the job directory). */
  release(jobId: string): Effect.Effect<void, FinError>;
}

export interface LocalMaterialiserDeps {
  /** The project's roots (`projects.rootsOf`). */
  readonly rootsOf?: (projectId: string) => Roots | undefined;
  /** A library's canonical root by id. */
  readonly libraryRoot?: (id: string) => string | undefined;
  /** The media cache, whose entries `cache:<key>` inputs name. */
  readonly cache?: () => MediaCache | undefined;
  /** The binding call (tests substitute it). */
  readonly bind?: (inDir: string, request: string) => Promise<string>;
  /** Canonicalises the grants (a path that is gone is dropped: the worker reports it). */
  readonly canonical?: (paths: ReadonlyArray<string>) => Promise<string[]>;
  /** The limiter the binding runs under (#218; tests: their own); default the process's. */
  readonly originals?: OriginalFs;
}

/** The local materialiser: inputs are bound where they are on this host (module docs). */
export function localJobInputMaterialiser(deps: LocalMaterialiserDeps): JobInputMaterialiser {
  const bind = deps.bind ?? materialiseMediaInputs;
  const canonical = deps.canonical ?? canonicalPaths;
  return {
    materialise: (job, request) =>
      Effect.tryPromise({
        try: async () => {
          const roots = request.roots !== undefined ? (JSON.parse(request.roots) as Roots) : request.projectId === undefined ? undefined : deps.rootsOf?.(request.projectId);
          const libraries = Object.fromEntries(
            Object.entries(request.libraries ?? {}).flatMap(([id, f]) => {
              const root = f.root ?? deps.libraryRoot?.(id);
              return root === undefined ? [] : [[id, { root, expect: f.expect, hydrate: f.hydrate }]];
            }),
          );
          const cacheRoot = request.cacheRoot ?? deps.cache?.()?.root;
          const body = {
            ...(request.inputs === undefined ? {} : { inputs: request.inputs }),
            ...(request.add === undefined ? {} : { add: request.add }),
            ...(roots === undefined ? {} : { roots }),
            ...(request.legacy === undefined ? {} : { legacy: request.legacy }),
            ...(request.fontCache === undefined ? {} : { fontCache: request.fontCache }),
            ...(cacheRoot === undefined ? {} : { cacheRoot }),
            libraries,
          };
          // The binding stats and opens the originals on the libuv pool: one place under the limiter for originals (#218).
          const bound = await (deps.originals ?? ORIGINAL_FS).call(`the inputs of job ${job.id}`, () => bind(job.inDir, JSON.stringify(body)), { kind: "batch", mark: false });
          const answer = JSON.parse(bound) as { reads: string[]; absent: AbsentInput[] };
          // A library whose grant is narrower than its root (a proxy's file alone).
          let reads = answer.reads;
          for (const [id, f] of Object.entries(request.libraries ?? {})) {
            const root = libraries[id]?.root;
            if (f.reads === undefined || root === undefined) continue;
            const narrow = await f.reads(root);
            reads = [...reads.filter((r) => r !== root), ...narrow];
          }
          return { reads: await canonical(reads), absent: answer.absent };
        },
        catch: toFinError,
      }),
    collect: () => Effect.void,
    release: () => Effect.void,
  };
}

/** The job `row` of `kind` in `dirs` as a materialiser sees it. */
export function materialiseJobOf(row: { readonly id: string }, kind: { readonly kind: string; readonly family: string }, dirs: { readonly job: string }): MaterialiseJob {
  return { id: row.id, kind: kind.kind, family: kind.family, inDir: join(dirs.job, "in"), placement: "local" };
}

/**
 * A prepare's `materialise` over `m` for the job `row` of `kind` in `dirs`, and the grants it
 * answered (`undefined`: it was not called).
 */
export function materialiseFor(
  m: JobInputMaterialiser | undefined,
  row: { readonly id: string },
  kind: { readonly kind: string; readonly family: string },
  dirs: { readonly job: string },
): { materialise: (request: MaterialiseRequest) => Effect.Effect<Materialised, FinError>; reads: () => ReadonlyArray<string> | undefined } {
  let reads: string[] | undefined;
  const job = materialiseJobOf(row, kind, dirs);
  return {
    materialise: (request) =>
      m === undefined
        ? Effect.fail(finError("JOB_FAILED", `the ${kind.family} family binds no inputs`, { reason: "noMaterialiser" }))
        : Effect.map(m.materialise(job, request), (r) => {
            reads = [...new Set([...(reads ?? []), ...r.reads])].sort();
            return r;
          }),
    reads: () => reads,
  };
}

/**
 * Each path resolved (a missing one is left out: the worker reports it), sorted, once each. The
 * grants are originals (`media.thumbs`' and every media job's): each `realpath` runs under the
 * shared limiter (#218), so a path on a stalled mount fails the prepare `MEDIA_BUSY` (retryable)
 * instead of holding a pool thread with no deadline.
 */
export async function canonicalPaths(paths: ReadonlyArray<string>, originals: OriginalFs = ORIGINAL_FS): Promise<string[]> {
  // One at a time (a job never puts all its grants on one mount at once).
  const out = new Set<string>();
  for (const p of paths) {
    if (!isAbsolute(p)) continue;
    const real = await originals.realpath(p).catch((e: unknown) => {
      // Missing or unreadable: not granted. A stalled or busy mount is the job's failure.
      if (toFinError(e).code === "MEDIA_BUSY") throw e;
      return undefined;
    });
    if (real !== undefined) out.add(real);
  }
  return [...out].sort();
}

/** The mapped files every materialising kind grants its worker: the input list and its binding. */
export const INPUT_FILES: ReadonlyArray<MappedFile> = [
  { name: "in/inputs.json", mode: "read" },
  { name: "in/inputs.local.json", mode: "read" },
];

/** `MaterialiseRequest.roots` of a project's `Roots` (`undefined`: none known). */
export function rootsJsonOf(roots: Roots | undefined): string | undefined {
  return roots === undefined ? undefined : JSON.stringify(roots);
}

/** `ctx.materialise(request)`, or `JOB_FAILED` where the engine offers none. */
export function bindInputs(ctx: { readonly materialise?: (r: MaterialiseRequest) => Effect.Effect<Materialised, FinError> }, request: MaterialiseRequest): Effect.Effect<Materialised, FinError> {
  return ctx.materialise === undefined ? Effect.fail(finError("JOB_FAILED", "the job's inputs cannot be bound here", { reason: "noMaterialiser" })) : ctx.materialise(request);
}

/** A job's binding as the host reads it back (`in/inputs.local.json`, after `materialise`). */
export interface BindingView {
  /** The file input `name` here, when bound present. */
  file(name: string): BoundFile | undefined;
  /** The directory input `name` here, when bound present. */
  dir(name: string): string | undefined;
}

/**
 * The binding the materialiser wrote into `inDir` (the host's own checks of a look's SVGs and
 * templates read their originals through it); none bound when it is not there.
 */
export async function readBinding(inDir: string): Promise<BindingView> {
  const b = await readFile(join(inDir, "inputs.local.json"), "utf8").then(
    (t) => (JSON.parse(t) as InputBinding).inputs ?? {},
    () => ({}) as Record<string, Bound>,
  );
  return {
    file: (name) => {
      const v = b[name];
      return v?.type === "present" ? v : undefined;
    },
    dir: (name) => {
      const v = b[name];
      return v?.type === "presentDir" ? v.dir : undefined;
    },
  };
}

/**
 * Drops what the materialiser of `kind`'s family made for job `id` once its directory is gone
 * (the job's end, or a restart's sweep). Never throws: a failure is logged.
 */
export async function releaseInputs(
  kinds: { kind(name: string): { readonly family: string } | undefined; family(name: string): { readonly materialiser?: JobInputMaterialiser } | undefined },
  kind: string | undefined,
  id: string,
  log: (level: "debug" | "warning" | "error", message: string) => void,
): Promise<void> {
  const m = kind === undefined ? undefined : kinds.family(kinds.kind(kind)?.family ?? "")?.materialiser;
  if (m === undefined) return;
  try {
    await Effect.runPromise(m.release(id));
  } catch (e) {
    log("warning", `job ${id}: its inputs could not be released: ${toFinError(e).message}`);
  }
}

/** The key the engine keeps a job's grants under, in its persisted `extra` (host-only). */
export const INPUT_READS = "$inputReads";

/** `extra` with the materialiser's grants kept beside it. */
export function withInputReads(extra: unknown, reads: ReadonlyArray<string>): unknown {
  const base = extra !== null && typeof extra === "object" && !Array.isArray(extra) ? (extra as Record<string, unknown>) : extra === undefined ? {} : { value: extra };
  return { ...base, [INPUT_READS]: [...reads] };
}

/**
 * The read grants of a job: the materialiser's, else (a job prepared before #327, its row
 * restarted) the `reads` its kind once put in `extra`.
 */
export function inputReadsOf(extra: unknown): ReadonlyArray<string> {
  if (extra === null || typeof extra !== "object") return [];
  const e = extra as Record<string, unknown>;
  const reads = Array.isArray(e[INPUT_READS]) ? e[INPUT_READS] : e.reads;
  return Array.isArray(reads) ? reads.filter((r): r is string => typeof r === "string") : [];
}

/**
 * `extra` as a worker gets it in `start.job.extra`: no grant, no host path (#327). Every key
 * starting with `$` is the host's own (`$inputReads`, a cold plugin job's `$coldRoots`).
 */
export function workerExtra(extra: unknown): unknown {
  if (extra === null || typeof extra !== "object" || Array.isArray(extra)) return extra;
  const { reads: _legacy, ...rest } = extra as Record<string, unknown>;
  return Object.fromEntries(Object.entries(rest).filter(([k]) => !k.startsWith("$")));
}

/**
 * The `extra` key by which a kind's `prepare` shortens this job's time limit below the kind's
 * `timeoutS` (8L Task 4: a file command's own `timeoutS`); host-only, as every `$` key.
 */
export const JOB_TIMEOUT_EXTRA = "$timeoutS";

/** The time limit of a job whose kind is `timeoutS` and whose prepared `extra` may shorten it (`JOB_TIMEOUT_EXTRA`), in seconds. */
export function jobTimeoutS(timeoutS: number, extra: unknown): number {
  const own = extra !== null && typeof extra === "object" ? (extra as Record<string, unknown>)[JOB_TIMEOUT_EXTRA] : undefined;
  // Whole seconds only: the host's watch is whole milliseconds of a `u32` (#937).
  return typeof own === "number" && Number.isInteger(own) && own > 0 && own < timeoutS ? own : timeoutS;
}
