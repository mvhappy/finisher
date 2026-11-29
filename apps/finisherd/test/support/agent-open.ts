// Opening an agent session as the `local` starter (7A Task 7), with the root branch created
// through the project registry as the runtime does (`registryBranchOps`, the starter's actor).
// Not over RPC: the branch's author is the session's, and the chain refuses a reserved author
// from a person's principal (arch D44, #309). No vitest here: the agent session host
// (`agent-session-host.ts`, which `fin`'s Rust tests run) uses it too.
import type { Mode } from "@finisher/contracts";
import type { BranchView } from "@finisher/core-types";
import { Effect } from "effect";
import type { AgentCore } from "../../src/agent/core.ts";
import { type BranchRegistry, openSession, registryBranchOps, type SessionBranchOps } from "../../src/agent/credentials.ts";
import type { RuntimeDeps } from "../../src/agent/runtime-deps.ts";
import { BUNDLED_ROLES } from "../../src/agent/roles.ts";
import type { AgentRuntimeParts } from "../../src/agent/wiring.ts";
import { actorFor } from "../../src/diagnostics.ts";
import { toFinError } from "../../src/errors.ts";
import { LOCAL } from "../../src/principal.ts";
import type { NdjsonClient } from "./ndjson-client.ts";

const REGISTRIES = new WeakMap<AgentCore, BranchRegistry>();

/** Makes `core`'s session roots go through the project registry its runtime was built over. */
export function useRegistry(core: AgentCore, agents: AgentRuntimeParts): void {
  REGISTRIES.set(core, (agents.runtime as unknown as { readonly deps: RuntimeDeps }).deps.registry);
}

/**
 * `SessionBranchOps` over RPC, as `c` (the starter); a session's root branch through the
 * registry `core`'s host registered ([`useRegistry`]), as `local`.
 */
export function rpcBranchOps(c: NdjsonClient, core?: AgentCore): SessionBranchOps {
  const call = <A>(tag: string, payload: unknown) =>
    Effect.flatMap(Effect.promise(() => c.call(tag, payload)), (e) => (e.ok ? Effect.succeed(e.value as A) : Effect.fail(toFinError(Object.assign(new Error(e.error.message), { ...e.error, finNode: true })))));
  const branches = (projectId: string) => Effect.map(call<{ branches: BranchView[] }>("branch.list", { projectId, all: true }), (r) => r.branches);
  return {
    branches,
    resolveBranch: (projectId, ref) =>
      Effect.flatMap(branches(projectId), (bs) => {
        const b = bs.find((x) => x.id === ref || x.name === ref || x.display === ref);
        return b === undefined ? Effect.fail(toFinError(Object.assign(new Error("no branch"), { code: "BRANCH_NOT_FOUND", finNode: true }))) : Effect.succeed(b.id);
      }),
    createBranch: (projectId, req) => {
      const registry = core === undefined ? undefined : REGISTRIES.get(core);
      if (registry !== undefined) return registryBranchOps(registry, actorFor(LOCAL, {})).createBranch(projectId, req);
      return Effect.map(call<{ branchInfo: BranchView }>("branch.create", { projectId, ...req }), (r) => r.branchInfo);
    },
    archiveBranch: (projectId, req) => call("branch.set", { projectId, ...req, archived: true }),
  };
}

export interface OpenOptions {
  readonly mode?: Mode;
  readonly role?: string;
  readonly base?: string;
  readonly root?: string;
  /** A child's: its parent session (arch D42: a parent that writes `root` lets it join), the top of its tree and its depth. */
  readonly parent?: string;
  readonly rootSession?: string;
  readonly depth?: number;
  /** The scripted `fake` harness (a test-hooks build with `FIN_TEST_HOOKS=1`) instead of the built-in one. */
  readonly harness?: "builtin" | "fake";
}

/** Opens a session on `projectId` as `local` (Decision 15 steps 2–5), recording its bundled role's id and hash as the planner would. */
export async function open(core: AgentCore, starter: NdjsonClient, projectId: string, o: OpenOptions = {}) {
  const role = BUNDLED_ROLES.get(o.role ?? "editor");
  return Effect.runPromise(
    openSession(
      { creds: core.credentials, store: core.store, ops: rpcBranchOps(starter, core), ids: core.ids },
      {
        projectId,
        ...(o.harness === "fake"
          ? { harness: "fake" as const, provider: "local" as const, model: "fake", weights: "unknown" as const }
          : { harness: "builtin" as const, provider: "openrouter" as const, model: "anthropic/claude-sonnet-5.5", weights: "closed" as const }),
        role: o.role ?? "editor",
        ...(role === undefined ? {} : { roleRecord: { id: role.id, sha256: role.sha256, critic: role.critic === true } }),
        mode: o.mode ?? "draft",
        budget: {},
        createdBy: { principal: { kind: "local", id: "local" } },
        ...(o.base === undefined ? {} : { base: o.base }),
        ...(o.root === undefined ? {} : { root: o.root }),
        ...(o.parent === undefined ? {} : { parent: o.parent, rootSession: o.rootSession ?? o.parent, depth: o.depth ?? 1 }),
      },
      LOCAL,
    ),
  );
}

