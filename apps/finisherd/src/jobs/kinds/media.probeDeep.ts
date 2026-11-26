// The `media.probeDeep` kind (6B-1 plan Task 11; sub-project 6 spec §3.3, §6.3): the
// decode-level probe of one asset by `fin-workers media`, cold. The worker decodes the first
// frame with the first of its backends the report did not drop, and reads in-band HDR SEI when
// the container has none;
// the answer is a `ProbeDeepResult` and nothing is written to the project.
// - `prepare` writes `in/manifest.json` naming only the asset (`Engine.prepareAssetJob`) and
//   fails `ASSET_CHANGED` when the asset's fingerprint at the branch head is no longer the one
//   the job was submitted for; the original is granted to the worker per file (7C Task 7). The
//   decoders the capability report dropped go as `extra.avoid` (`media/avoid.ts`): the probe
//   decodes with what the other jobs use.
// - Identity (`dedupe`): the project, the asset, its fingerprint, the worker's `RENDER_VERSION`
//   and a digest of its capability report, so one asset on the same decoders is probed once at a
//   time and a new decoder set probes again. Without the host fields the job does not coalesce.
// - Memory: the batch media rule of `media/memory.ts` (Decision 18) by the source's size.
import { realpath } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ProbeDeepParams, ProbeDeepResult } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { avoidExtra } from "../../media/avoid.ts";
import { mediaBatchMemory } from "../../media/memory.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { bindInputs, INPUT_FILES } from "../materialiser.ts";
import { memoryCheck } from "../../media/table-memory.ts";

export const MEDIA_PROBE_DEEP = "media.probeDeep";

export interface ProbeDeepKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch">;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** The cached `media.capabilities` answer: what it left out goes to the worker as `extra.avoid`. */
  readonly report?: () => unknown;
}

/** What `Engine.prepareAssetJob` resolves to. */
interface AssetJobPrepared {
  readonly rev: number;
  readonly fingerprint: string;
  /** The asset's stored string when its location is `legacy` (for the materialiser). */
  readonly legacy: Readonly<Record<string, string>>;
}

const invalid = (field: string, why: string): FinError =>
  finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "submit a media.probeDeep through the media.probeDeep RPC");

/**
 * `[projectId, asset, fingerprint, renderVersion, capsDigest]`, or `undefined` (no coalescing)
 * without the host's fields. The project and asset are in the key because the result names its
 * asset and `prepare` reads that project's manifest: one file under two assets (or projects)
 * shares a fingerprint but not an answer.
 */
export function probeDeepDedupe(p: ProbeDeepParams): string | undefined {
  if (p.projectId == null || p.renderVersion == null || p.capsDigest == null) return undefined;
  return JSON.stringify([MEDIA_PROBE_DEEP, p.projectId, p.asset, p.fingerprint, p.renderVersion, p.capsDigest]);
}

/** The original's path, resolved (a missing one is left out: the worker reports it missing). */


/** `media.probeDeep` v1. */
export function mediaProbeDeepKind(deps: ProbeDeepKindDeps): KindSpec<ProbeDeepParams, ProbeDeepResult> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_PROBE_DEEP,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    requiresProject: true,
    resources: ["cpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: 120,
    stallS: 60,
    maxAttempts: 2,
    files: [{ name: "in/manifest.json", mode: "read" }, ...INPUT_FILES],
    memory: (p) => mediaBatchMemory(p.display ?? undefined),
    // A demuxer of both tracks, dropped before a frame reader opens for the first frame (`probe_deep.rs`).
    memoryCheck: memoryCheck("media.probeDeep", { frames: 1 }),
    dedupe: probeDeepDedupe,
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        // The roots the prepare resolved under, for the materialiser (#327).
        let roots: string | undefined;
        const done = yield* deps.projects.onBranch<AssetJobPrepared>(p.projectId, p.branch ?? "main", (engine, branch, r) =>
          ((roots = r), engine.prepareAssetJob(branch, p.asset, join(dirs.job, "in"))),
        );
        if (done.fingerprint !== p.fingerprint) {
          return yield* Effect.fail(
            finError(
              "ASSET_CHANGED",
              `asset ${p.asset} changed since the probe was asked for`,
              { asset: p.asset, reason: "fingerprint" },
              "probe the asset again",
            ),
          );
        }
        yield* bindInputs(ctx, { projectId: p.projectId, ...(roots === undefined ? {} : { roots }), legacy: done.legacy });
        return { extra: { rev: done.rev, ...avoidExtra(deps.report?.()) } };
      }),
  };
}

/** Registers the kind given `projects.onBranch` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const { onBranch } = deps.projects;
  const report = deps.proxy === undefined ? {} : { report: deps.proxy.report };
  if (onBranch !== undefined) registry.registerKind(mediaProbeDeepKind({ ...deps, ...report, projects: { onBranch } }));
};
