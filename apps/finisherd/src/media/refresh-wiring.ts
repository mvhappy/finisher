// What the automatic refresh (6E Task 27, `refresh.ts`) asks of the rest of the server, built in
// `main.ts` once the agent sessions and the reviews exist and bound into the media wiring
// (`bindRefresh`); until then nothing refreshes on its own.
// - **Where an agent can write** (condition 2): every known project's `workspace/` (each
//   session's and `shared/`), the server's session folders (`<server-data>/agents`, their `tmp/`
//   and `provider/` among them) and the CLI sign-in stores (`~/.claude`, `~/.claude.json`,
//   `~/.codex`, `$CLAUDE_CONFIG_DIR`, `$CODEX_HOME`): the agent profile's write grants
//   (`crates/fin-sandbox/src/profile/agent.rs`), read at each check, each canonical when it
//   exists and as spelled otherwise.
// - **A live agent session's subtree**: a branch any live session of the project reaches
//   (`BranchReach.inSubtree` from each live root); without the session tree, every branch is
//   taken as one (fail closed).
// - **Protected branches**: the project's review policy (5E).
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { BranchReach, type BranchLineage, type SessionSource } from "../agent/reach.ts";
import { canonicalKnown } from "../chain/canonical.ts";
import type { ChainProjects } from "../chain/resolve.ts";
import type { AutoRefreshDeps } from "./refresh.ts";

/** The server's side of the automatic refresh, bound by `main.ts`. */
export interface RefreshPolicy extends Pick<AutoRefreshDeps, "protectedBranches" | "inSession" | "writeRoots"> {
  /** For the probe's library reach (`probeFor`). */
  readonly projects: ChainProjects;
}

export interface RefreshPolicySources {
  readonly serverData: string;
  /** Every project folder this server knows (`ProjectRegistry.knownDirs`). */
  readonly projectDirs: () => ReadonlyArray<string>;
  readonly sessions: SessionSource;
  readonly lineage: BranchLineage;
  readonly projects: ChainProjects;
  readonly protectedBranches: (projectId: string) => ReadonlyArray<string>;
  readonly home?: string;
  readonly env?: NodeJS.ProcessEnv;
}

/** The places an agent can write, as spelled (module docs). */
export function agentWritePlaces(serverData: string, projectDirs: ReadonlyArray<string>, home: string, env: NodeJS.ProcessEnv): string[] {
  const homes = [join(home, ".claude"), join(home, ".claude.json"), join(home, ".codex"), env.CLAUDE_CONFIG_DIR, env.CODEX_HOME].filter((p): p is string => typeof p === "string" && p.length > 0);
  return [...projectDirs.map((d) => join(d, "workspace")), join(serverData, "agents"), ...homes].map((p) => resolve(p));
}

export function refreshPolicy(s: RefreshPolicySources): RefreshPolicy {
  const reach = new BranchReach(s.sessions, s.lineage, s.projects);
  const home = s.home ?? homedir();
  const env = s.env ?? process.env;
  return {
    projects: s.projects,
    protectedBranches: s.protectedBranches,
    writeRoots: async () => {
      const places = agentWritePlaces(s.serverData, s.projectDirs(), home, env);
      // Both spellings: a file is compared by its canonical path, a place may sit behind a link.
      const real = await Promise.all(places.map((p) => Effect.runPromise(canonicalKnown(p))));
      return [...new Set([...places, ...real.filter((p): p is string => p !== undefined)])];
    },
    inSession: (projectId, branch) =>
      Effect.gen(function* () {
        const tree = s.sessions.tree;
        if (tree === undefined) return true;
        for (const root of tree.liveRoots(projectId)) {
          const session = s.sessions.get(root.id);
          if (session === undefined) continue;
          const r = yield* Effect.result(reach.inSubtree(session, branch, "media.refresh"));
          if (r._tag === "Success") return true;
          if ((r.failure as FinError).code !== "BRANCH_NOT_ALLOWED") return yield* Effect.fail(r.failure);
        }
        return false;
      }),
  };
}
