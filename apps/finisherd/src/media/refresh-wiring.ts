// What the automatic refresh (6E Task 27, `refresh.ts`) asks of the rest of the server, built in
// `server.ts` once the agent sessions and the reviews exist and bound into the media wiring
// (`bindRefresh`); until then nothing refreshes on its own.
// - **Where an agent can write** (condition 2): every known project's `workspace/` (each
//   session's and `shared/`), the server's session folders (`<server-data>/agents`, their `tmp/`
//   and `provider/` among them) and what each CLI's process may write (`resolveCliHome`: its home,
//   `$CLAUDE_CONFIG_DIR` or `$CODEX_HOME`, `~/.claude.json`, its state folders and the Anthropic
//   store): the agent profile's write grants (`crates/fin-sandbox/src/profile/agent.rs`), read
//   at each check, each canonical when it exists and as spelled otherwise.
// - **A live agent session's subtree**: a branch any live session of the project reaches
//   (`BranchReach.inSubtree` from each live root); without the session tree, every branch is
//   taken as one (fail closed).
// - **Protected branches**: the project's review policy (5E).
import { join, resolve } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { resolveCliHome } from "../agent/cli-home-core.ts";
import { cliHomeParent } from "../agent/cli-home-choice.ts";
import { BranchReach, type BranchLineage, type SessionSource } from "../agent/reach.ts";
import { canonicalKnown } from "../chain/canonical.ts";
import type { ChainProjects } from "../chain/resolve.ts";
import type { AutoRefreshDeps } from "./refresh.ts";

/** The server's side of the automatic refresh, bound by `server.ts`. */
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
  /** The CLI homes' write places (`cliWritePlaces`; tests stub it). */
  readonly cliPlaces?: () => Promise<ReadonlyArray<string>>;
}

/** The places an agent can write, as spelled, besides the CLI homes (module docs). */
export function agentWritePlaces(serverData: string, projectDirs: ReadonlyArray<string>): string[] {
  return [...projectDirs.map((d) => join(d, "workspace")), join(serverData, "agents")].map((p) => resolve(p));
}

/**
 * What each CLI's process may write (review B2): its home's roots and its grant (`resolveCliHome`:
 * the state folders and the Anthropic store too), as the sandbox profile grants them.
 */
export async function cliWritePlaces(platform: NodeJS.Platform = process.platform, env: NodeJS.ProcessEnv = process.env, serverData?: string): Promise<string[]> {
  // The chosen home (#874: `agents.<cli>.home`, the login shell's variable) when the server data is known.
  const homes = await Promise.all(CLI_HARNESSES.map(async (h) => resolveCliHome(h, platform, serverData === undefined ? env : await cliHomeParent(h, serverData, platform, env))));
  return homes.flatMap((h) => (h === undefined ? [] : [...h.roots, ...h.grant]));
}

const CLI_HARNESSES = ["claudeCode", "codex"] as const;

export function refreshPolicy(s: RefreshPolicySources): RefreshPolicy {
  const reach = new BranchReach(s.sessions, s.lineage, s.projects);
  const cli = s.cliPlaces ?? (() => cliWritePlaces(process.platform, process.env, s.serverData));
  return {
    projects: s.projects,
    protectedBranches: s.protectedBranches,
    writeRoots: async () => {
      // A CLI home that cannot be resolved (a relative `$CLAUDE_CONFIG_DIR`) fails the check: held.
      const places = [...agentWritePlaces(s.serverData, s.projectDirs()), ...(await cli())];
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
