// The project registry's reads at a branch (`projects.ts`): each resolves the requested branch
// reference (a name, an id or `name#id`) to its id first, then asks the engine at that id.
import type { AudioPlan, FontsPlan, FramePlan } from "@finisher/core-types";
import type { FinError, HistoryLogResult } from "@finisher/contracts";
import type { Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import type { MediaJobPrepared } from "./open-project.ts";
import type { ProjectRegistryShape } from "./projects.ts";

type Resolve = (projectId: string, branch: string) => Effect.Effect<string, FinError>;
type On = <A>(projectId: string, f: (engine: Engine, roots: string) => Promise<string>) => Effect.Effect<A, FinError>;

export function branchReads(
  resolveBranch: Resolve,
  on: On,
): Pick<ProjectRegistryShape, "evalFrame" | "evalAudio" | "fontsPlan" | "prepareMediaJob" | "historyLog" | "assetLog" | "onBranch"> {
  const at = <A>(projectId: string, requested: string, f: (engine: Engine, branch: string, roots: string) => Promise<string>) =>
    Effect.flatMap(resolveBranch(projectId, requested), (branch) => on<A>(projectId, (e, roots) => f(e, branch, roots)));
  return {
    evalFrame: (projectId, requested, timeline, t, rev) => at<FramePlan>(projectId, requested, (e, b) => e.evalFrame(b, timeline, t, rev)),
    evalAudio: (projectId, requested, timeline, from, to, rev) =>
      at<AudioPlan>(projectId, requested, (e, b) => e.evalAudio(b, timeline, from, to, rev)),
    // #720: with the tx's stamp, so a client ahead's ops are read as its commit will be.
    fontsPlan: (projectId, requested, ops, stamp) =>
      at<FontsPlan>(projectId, requested, (e, b) => e.fontsPlan(b, JSON.stringify(ops), stamp?.schemaVersion ?? null, stamp?.minSchemaVersion ?? null)),
    // With the registry's roots at the prepare's call (as `onBranch` hands them), which its job's materialiser binds under (#654).
    prepareMediaJob: (projectId, requested, timeline, times, inputDir, fontCache, paramsJson) =>
      at<MediaJobPrepared>(projectId, requested, async (e, b, roots) => {
        // napi's `Option<String>` takes `undefined`, not `null`: an absent `paramsJson` is left out (6F Task 19).
        const done = await e.prepareMediaJob(b, timeline, [...times], inputDir, { fontCache: fontCache ?? null, ...(paramsJson === undefined ? {} : { paramsJson }) });
        return JSON.stringify({ ...(JSON.parse(done) as object), roots });
      }),
    // Review batch L: resolved like every other branch read.
    historyLog: (projectId, requested, before, limit) => at<HistoryLogResult>(projectId, requested, (e, b) => e.log(b, before, limit)),
    // 6E Task 29: an asset's refreshes read without the rest of the log.
    assetLog: (projectId, requested, asset, before, limit) => at<HistoryLogResult>(projectId, requested, (e, b) => e.logOfAsset(b, asset, before, limit)),
    // 6B-1: any other engine read at a resolved branch (`asset.reprobe`'s probe).
    onBranch: at,
  };
}
