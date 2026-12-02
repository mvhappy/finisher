// What the plugin host's calls read in the server (sp8b Task 7), built from its pieces once
// they exist: the live invokers (credentials and devices, Task 6's `liveInvokers`), branch
// reach over 7A-2's session tree (`agentSubtree`) and the project registry's snapshots; the
// analysis calls' cache, media cache and reach evidence and `job.submit`'s engine (8C Task 16).
import { Effect } from "effect";
import { BranchReach, type BranchLineage } from "../../agent/reach.ts";
import type { AgentStore } from "../../agent/store.ts";
import type { Credentials } from "../../auth/credentials.ts";
import type { DeviceStore } from "../../auth/devices.ts";
import type { MediaCache } from "@finisher/fin-node";
import type { AnalysesService } from "../../analysis/api.ts";
import { locateOrt } from "../../analysis/ort.ts";
import { cataloguedIn, liveMatchIn } from "../../analysis/reach.ts";
import type { JobEngine } from "../../jobs/api.ts";
import type { InstalledAnalyzer } from "../../jobs/kinds/analyze.ts";
import type { LibraryService } from "../../library/service.ts";
import type { VettedOriginals } from "../../media/vetted.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import type { PluginRecord } from "../../agent/rules-plugin-holds.ts";
import type { CallDeps } from "./calls.ts";
import { agentSubtree } from "./reach.ts";
import { liveInvokers } from "./rights.ts";

export interface ServeSources {
  readonly credentials: Pick<Credentials, "lookup">;
  readonly devices: Pick<DeviceStore, "get" | "principalOf">;
  readonly sessions: AgentStore;
  readonly lineage: BranchLineage;
  readonly projects: ProjectRegistryShape;
  /** The analysis calls' and `job.submit`'s sources (8C Task 16); without them those calls are unavailable. */
  readonly analysis?: AnalysisSources;
}

export interface AnalysisSources {
  readonly engine: Pick<JobEngine, "submit">;
  readonly analyses: () => AnalysesService | undefined;
  readonly media: () => MediaCache | undefined;
  /** The libraries' catalogues (`fingerprintReach`'s evidence 2), where the server has them. */
  readonly library?: Pick<LibraryService, "registry" | "deps"> | undefined;
  /** The vetted-originals record (evidence 1), where media runs. */
  readonly vetted?: Pick<VettedOriginals, "get" | "holds"> | undefined;
  /** The analyzer ids of an installed plugin version's manifest. */
  readonly analyzersOf: (via: string) => ReadonlyArray<InstalledAnalyzer>;
  /** A class's authority generation now. */
  readonly generation: (cls: string) => number;
  /** The model choice (8C Task 29; `job.submit` refuses an unchosen model). */
  readonly chosen?: (plugin: string, sha256: string) => boolean;
  /** The plugins' egress records, for a hook's submit (`job-submit.ts` `hookDecision`). */
  readonly records?: (id: string) => PluginRecord | undefined;
}

export function pluginCallDeps(s: ServeSources): CallDeps {
  const p = s.projects;
  // This host's ONNX Runtime, located once per server run (its runtime class does not change while it runs).
  let ort: ReturnType<typeof locateOrt> | undefined;
  const chainProjects = {
    isOpen: p.isOpen,
    dirOf: p.dirOf,
    indexedDirOf: p.indexedDirOf,
    resolveBranch: p.resolveBranch,
    branches: (projectId: string) => Effect.map(p.branches(projectId, true), (r) => r.branches),
  };
  return {
    live: liveInvokers({
      credential: (ref) => s.credentials.lookup(ref)?.principal,
      device: (id) => {
        const d = s.devices.get(id);
        return d === undefined || d.revokedAt !== undefined ? undefined : s.devices.principalOf(d);
      },
    }),
    reach: { subtree: agentSubtree(s.sessions, new BranchReach(s.sessions, s.lineage, chainProjects)) },
    snapshot: (projectId, branch) => p.snapshot(projectId, branch),
    ...(s.analysis === undefined
      ? {}
      : {
          analysis: {
            analyses: s.analysis.analyses,
            media: s.analysis.media,
            evidence: { vetted: s.analysis.vetted, catalogued: s.analysis.library === undefined ? undefined : cataloguedIn(s.analysis.library), liveMatch: liveMatchIn(p) },
            ort: () => (ort ??= locateOrt()),
            ...(s.analysis.vetted === undefined ? {} : { vettedHolds: (project: string, fingerprint: string) => s.analysis!.vetted!.holds(project, fingerprint) }),
          },
          jobs: { submit: (owner, spec) => s.analysis!.engine.submit(owner, spec), analyzersOf: s.analysis.analyzersOf, generation: s.analysis.generation, ...(s.analysis.chosen === undefined ? {} : { chosen: s.analysis.chosen }), ...(s.analysis.records === undefined ? {} : { records: s.analysis.records }) },
        }),
  };
}
