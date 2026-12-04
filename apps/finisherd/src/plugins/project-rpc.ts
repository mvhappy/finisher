// The per-project enablement handler module (8I Task 11a): `plugin.project.set` and
// `plugin.project.list` (`project-handlers.ts`) over the enablement `customise/wiring.ts` builds
// (`CustomiseTag`). A server that does not wire customisation (a test server) answers each call
// `INTERNAL {reason: customiseNotWired}`.
import { Effect } from "effect";
import { chainOf } from "../chain/chain.ts";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import { personPresent } from "../principal.ts";
import { projectHandlers } from "./project-handlers.ts";

const notWired = (tag: string) => () => Effect.fail(finError("INTERNAL", `${tag}: per-project enablement is not available on this server`, { reason: "customiseNotWired" }));

export const rpcHandlers = (ctx: HandlerCtx) => {
  const c = ctx.customise;
  if (c === undefined) return { "plugin.project.set": notWired("plugin.project.set"), "plugin.project.list": notWired("plugin.project.list") };
  // Whether a person is present: the chain's origin, as its human-only rules ask (#242); none is not present.
  const presentOf = (options: object) => {
    const chain = chainOf(options);
    return chain?.origin !== undefined && personPresent(ctx.principalOf(options), chain.origin);
  };
  return projectHandlers({
    guard: ctx.guard,
    enablement: c.enablement,
    people: c.people,
    installed: (id) => ctx.plugins.tables.installedFull(id) !== undefined,
    principalOf: ctx.principalOf,
    presentOf,
    // The project's folder as the chain captured it (`projectReach`): the project file is read there.
    authorizedDir: (options, projectId) => chainOf(options)?.facts.projectDirs?.[projectId],
    audit: ctx.audit,
    log: (m) => void process.stderr.write(`${m}\n`),
    ...(c.pluginHooks === undefined ? {} : { hooks: c.pluginHooks }),
  });
};
