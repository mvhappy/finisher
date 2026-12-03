// `agent.savedPrompt.list|run` (sub-project 7B Task 10, spec §6.4). Running one is a person's:
// the chain's kinds (`SESSION_DRIVERS`) refuse an agent principal with `SCOPE_DENIED` before this
// runs, and `fin` has no command for it. A run expands the prompt (`SAVED_PROMPT_UNKNOWN`,
// `AGENT_ARGS`) and starts a session of the prompt's role and mode as the caller, as
// `agent.session.start` would, with the expansion as its first prompt and `trigger: savedPrompt`.
import type { AgentSavedPromptRunPayload, FinError, Principal } from "@finisher/contracts";
import { Effect } from "effect";
import { chainOf } from "../chain/chain.ts";
import { actorFor, type CallMeta } from "../diagnostics.ts";
import { toFinError } from "../errors.ts";
import type { HookConfig } from "../hooks/config.ts";
import type { Runtime } from "./runtime.ts";
import { isAgentCaller } from "../plugins/host/command-data.ts";
import type { Viewer } from "./definitions/prompts.ts";
import { expand, SavedPrompts } from "./saved-prompts.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
type Options = { readonly headers: unknown; readonly client: { readonly id: number } };

export interface SavedPromptRpcDeps {
  readonly guard: Guard;
  readonly prompts: SavedPrompts;
  readonly runtime: Runtime;
  readonly principalOf: (options: object) => Principal;
  /** Adds `PROJECT_HOOKS_UNTRUSTED` to the start's warnings, as `agent.session.start` does (7F). */
  readonly hooks?: HookConfig;
}

/** An agent caller: an agent or MCP principal, or a call from an agent's process (`viewsFor`'s test, `isAgentCaller`). */
const viewerOf = (options: object): Viewer => ({ agent: isAgentCaller(options) });

export function savedPromptHandlers(deps: SavedPromptRpcDeps) {
  const { guard, prompts, runtime } = deps;
  return {
    "agent.savedPrompt.list": ({ projectId }: { projectId?: string }, options: Options) =>
      guard("agent.savedPrompt.list", Effect.try({ try: () => prompts.list(projectId, viewerOf(options)), catch: toFinError })),
    "agent.savedPrompt.run": (
      req: typeof AgentSavedPromptRunPayload.Type,
      options: Options,
    ) =>
      guard("agent.savedPrompt.run", Effect.suspend(() => {
        const p = deps.principalOf(options);
        const c = chainOf(options);
        const meta: CallMeta = { ...actorFor(p, options.headers), ...(c === undefined ? {} : { guard: c.guard }) };
        return Effect.flatMap(
          Effect.try({
            try: () => {
              const viewer = viewerOf(options);
              const { prompt, record } = prompts.findRecord(req.projectId, req.name, viewer);
              return { prompt, record, role: prompts.roleRefOf(prompt, viewer), text: expand(prompt, req.params ?? {}) };
            },
            catch: toFinError,
          }),
          ({ prompt, record, role, text }) => {
            const started = runtime.start(
              {
                projectId: req.projectId,
                role,
                mode: prompt.mode,
                prompt: text,
                title: req.title ?? prompt.title,
                ...(prompt.budget === undefined ? {} : { budget: prompt.budget }),
                ...(req.harness === undefined ? {} : { harness: req.harness }),
                ...(req.provider === undefined ? {} : { provider: req.provider }),
                ...(req.model === undefined ? {} : { model: req.model }),
              },
              p,
              meta,
              undefined,
              "savedPrompt",
              undefined,
              // The start resolves the role in the caller's view, as the prompt was found (fc §2.3).
              isAgentCaller(options),
              record,
            );
            return deps.hooks === undefined ? started : deps.hooks.withWarnings(req.projectId, started);
          },
        );
      })),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { agentRuntime, registry } = ctx;
  return savedPromptHandlers({ guard: ctx.guard, runtime: agentRuntime.runtime, principalOf: ctx.principalOf, hooks: agentRuntime.hooks, prompts: new SavedPrompts({ serverData: agentRuntime.rules.serverData, roles: agentRuntime.roles, packs: agentRuntime.packContent, roleOf: (pack, name, viewer) => agentRuntime.roleCatalogue.promptRoleOf(pack, name, viewer), dirOf: (id) => registry.dirOf(id) ?? registry.indexedDirOf(id), trustOf: (id) => agentRuntime.ruleStore.trustOf(id) }) });
};
