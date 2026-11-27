// The `media.listen` kind (6C plan Task 21, Decisions 20 and 21; sub-project 6 spec §8.7): loudness,
// peaks, clipping and silences of a range of a timeline, per track and for the mix, measured by
// `fin-workers media`, cold.
// - Priority `normal`, pool `cpu`, memory `batch`'s `min(6 GiB, 25 %)`. Identity (`dedupe`): the
//   project, branch, the branch's generation (the submitter's host state, #688), rev, timeline
//   and range.
// - `prepare` makes the job's `in/` and asks the project's engine to write `snapshot.json`,
//   `manifest.json` and `params.json` there (`Engine.prepareListenJob`: the plan hash of every
//   10 s window of the range, handed to the worker as `extra.planSamples`), then lists the
//   `pcm48` entries the media cache holds for the manifest's assets (`MediaCache.attachPcm`),
//   pinned for the job's life (`job:<id>`, released when it ends: `media/wiring.ts`). A cache that
//   is down lists none: the worker decodes the originals.
// - The worker writes nothing; `onSucceeded` answers its `ListenResult`.
import { realpath } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ListenParams, ListenResult } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { BATCH_MEMORY } from "../../media/memory.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { generationKey, preparedRev } from "../../media/head-host.ts";
import { mediaJournal } from "./media.journal.ts";
import { bindInputs, INPUT_FILES } from "../materialiser.ts";
import { memoryCheck } from "../../media/table-memory.ts";
import { listenTables } from "../../media/prepared-tables.ts";

export const MEDIA_LISTEN = "media.listen";

/** The longest a listen may take: a long timeline decoded from originals on a slow machine. */
export const LISTEN_TIMEOUT_S = 3600;

export interface ListenKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch">;
  /** The media cache (`undefined` when it did not open: nothing is listed). */
  readonly cache: () => MediaCache | undefined;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
}

/**
 * `(project, branch, generation, rev, timeline, from, to)`: equal listens of one head coalesce.
 * The generation is the branch's when the handler read `rev` (its host state, `generationKey`):
 * the same rev after a rewind is another head (#688).
 */
export function listenDedupe(p: ListenParams, host?: unknown): string | undefined {
  if (p.projectId == null || p.branch == null || p.rev == null) return undefined;
  return JSON.stringify([MEDIA_LISTEN, p.projectId, p.branch, generationKey(host), p.rev, p.timeline, p.from, p.to]);
}

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "submit a media.listen through fin listen");



/** `media.listen` v1. */
export function mediaListenKind(deps: ListenKindDeps): KindSpec<ListenParams, ListenResult> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_LISTEN,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: LISTEN_TIMEOUT_S,
    stallS: 600,
    maxAttempts: 2,
    memory: BATCH_MEMORY,
    // Checked after `prepare`: each decoded source's audio readers, its pools in the whole mix and
    // in each outer track's pass (`media/prepared-tables.ts`).
    memoryCheck: memoryCheck("media.listen", { audio: 1 }),
    files: [
      { name: "in/snapshot.json", mode: "read" },
      { name: "in/manifest.json", mode: "read" },
      ...INPUT_FILES,
    ],
    dedupe: listenDedupe,
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        if (p.branch == null) return yield* Effect.fail(invalid("branch", "required"));
        const projectId = p.projectId;
        const dirs = jobDirs(root, ctx.job.id);
        const inDir = join(dirs.job, "in");
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        const { planSamples: _, ...request } = p;
        // The roots the prepare resolved under, for the materialiser (#327).
        let roots: string | undefined;
        const done = yield* deps.projects.onBranch<{ rev: number; planSamples: ReadonlyArray<{ at: string; blake3: string }>; legacy: Readonly<Record<string, string>> }>(projectId, p.branch, (engine, branch, r) =>
          ((roots = r), engine.prepareListenJob(branch, p.timeline, String(p.from), String(p.to), inDir, JSON.stringify(request), p.rev ?? null)),
        );
        const cache = deps.cache();
        if (cache !== undefined) yield* Effect.tryPromise({ try: () => cache.attachPcm(inDir, `job:${ctx.job.id}`, [projectId]), catch: toFinError });
        yield* bindInputs(ctx, { projectId, ...(roots === undefined ? {} : { roots }), legacy: done.legacy, ...(cache?.root === undefined ? {} : { cacheRoot: cache.root }) });
        // The sources it decodes (not those its pcm48 entries give), for the memory preflight
        // after `prepare` (#224).
        const tables = yield* Effect.tryPromise({ try: () => listenTables(inDir, p.timeline, String(p.from), String(p.to)), catch: toFinError });
        return { extra: { planSamples: done.planSamples, rev: done.rev, ...tables } };
      }),
    // The rev measured: the snapshot `prepare` wrote, never the worker's word (#688).
    onSucceeded: (ctx) => Effect.try({ try: () => ({ ...ctx.result, rev: preparedRev(ctx.extra) }), catch: toFinError }),
  };
}

/** Registers the kind given `projects.onBranch` and `proxy` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const { onBranch } = deps.projects;
  if (onBranch !== undefined && deps.proxy !== undefined) registry.registerKind(mediaListenKind({ ...deps, cache: deps.proxy.cache, projects: { onBranch } }));
};
