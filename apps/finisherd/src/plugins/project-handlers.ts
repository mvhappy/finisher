// `plugin.project.set` and `plugin.project.list` (8I Task 11a; plugins-first-class §4.6, §4.8),
// over the enablement (`customise/offered.ts`) and the person's records (`project-store.ts`);
// `project-rpc.ts` wires them to the server's handler context.
//
// - **`set` is a person's.** The chain refuses `plugin.admin` to anyone else (human-only, confirmed
//   with the challenge code); the handler refuses a caller with no person present again
//   (`SCOPE_DENIED {reason: humanOnly}`) before it writes. The plugin must be installed
//   (`PLUGIN_NOT_INSTALLED`). The record narrows what the project is offered and, off, stops the
//   plugin's hook handlers for the project's events (`customise/hook-stops.ts`, Task 11b); pins
//   are not read or written. Audited `plugin.disable` or `plugin.enable` with the project and
//   `rpc: plugin.project.set`; an off of a plugin that declares a handler on a blocking event is
//   `plugin.project.disable {…, hooks: true}`, and needs the plugin's id typed back as `confirm`:
//   the server decides whether it guards now, so a confirmation given before an update added a
//   guard is refused (`CONFIRMATION_REQUIRED {reason: blockingHooks}`, nothing written). An
//   off then stops the plugin's processes that served the project (`hooks.stop`: its queued jobs
//   there fail `PLUGIN_NOT_ENABLED_FOR_PROJECT {by: person}`, its running ones are cancelled).
//   Once written and audited it answers success: the plugin's entry read again, or, when that
//   read fails (or the plugin was removed meanwhile), the record as written (logged).
// - **`list`** answers every installed plugin with `offered` and every term that narrowed it, in
//   the order they are checked (a kind `managed` forbids as `{by: managed, kind}`, Task 11c), the
//   person's own record, and `blockingHooks` when it declares a handler on a blocking event.
// - **The project file** is read from the folder the chain captured (`projectReach`); none
//   captured, none read (it narrows nothing then).

import type { FinError, Principal } from "@finisher/contracts";
import { Effect } from "effect";
import type { AuditInput } from "../control/audit.ts";
import { finError, toFinError } from "../errors.ts";
import type { Offer } from "../customise/enablement.ts";
import type { Enablement } from "../customise/offered.ts";
import type { PluginProjects } from "./project-store.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface ProjectHandlerDeps {
  readonly guard: Guard;
  readonly enablement: Pick<Enablement, "offer">;
  readonly people: Pick<PluginProjects, "set">;
  /** Whether a plugin is installed (any switch). */
  readonly installed: (id: string) => boolean;
  readonly principalOf: (options: object) => Principal;
  /** Whether a person is present on the call (`principal.ts` `personPresent`; fails closed). */
  readonly presentOf: (options: object) => boolean;
  /** The project's folder as the chain captured it (`RuleFacts.projectDirs`). */
  readonly authorizedDir: (options: object, projectId: string) => string | undefined;
  readonly audit: { append(input: AuditInput): void };
  /** Where a failure after the write goes (the answer is the record as written). */
  readonly log?: (message: string) => void;
  /** The plugin layer (Task 11b); absent (a server without plugin processes): no guard is known and nothing is stopped. */
  readonly hooks?: {
    /** Whether `id` declares a handler on a blocking-before event (`PluginHooks.guards`). */
    guards(id: string): boolean;
    /** Stops `id`'s processes that served `projectId` (`PluginHostHooks.stop` with the project's scope). */
    stop(id: string, projectId: string): Effect.Effect<void>;
  };
}

const entryOf = (o: Offer, guards: boolean) => ({
  id: o.id,
  offered: o.offered,
  narrowedBy: o.narrowedBy.map((n) => ({ by: n.by, ...(n.profileId === undefined ? {} : { profileId: n.profileId }), ...(n.kind === undefined ? {} : { kind: n.kind }) })),
  ...(o.person === undefined ? {} : { person: { ...o.person } }),
  ...(guards ? { blockingHooks: true as const } : {}),
});

export function projectHandlers(d: ProjectHandlerDeps) {
  /** Whether `id` guards a blocking event; one that cannot be told counts (an off is then typed back and audited as one). */
  const guards = (id: string): boolean => {
    try {
      return d.hooks?.guards(id) ?? false;
    } catch {
      return true;
    }
  };
  const entry = (o: Offer) => entryOf(o, guards(o.id));
  return {
    "plugin.project.list": ({ projectId }: { readonly projectId: string }, options: object) =>
      d.guard(
        "plugin.project.list",
        Effect.map(d.enablement.offer(projectId, { captured: d.authorizedDir(options, projectId) }), (o) => ({ projectId, plugins: o.all().map(entry) })),
      ),

    "plugin.project.set": ({ projectId, id, enabled, confirm }: { readonly projectId: string; readonly id: string; readonly enabled: boolean; readonly confirm?: string }, options: object) =>
      d.guard(
        "plugin.project.set",
        Effect.gen(function* () {
          const p = d.principalOf(options);
          if (!d.presentOf(options)) {
            return yield* Effect.fail(finError("SCOPE_DENIED", "only a person switches a plugin for a project", { tag: "plugin.project.set", scopes: ["plugin.admin"], principal: p.kind, reason: "humanOnly" }, "ask a person to switch it (`finisherd plugin project`)"));
          }
          if (!d.installed(id)) return yield* Effect.fail(finError("PLUGIN_NOT_INSTALLED", `${id} is not installed`, { id }, "install it first, or name an installed plugin"));
          const guarding = !enabled && guards(id);
          // The guard state now, not the one the caller saw: an off that lifts a guard takes the id typed back.
          if (guarding && confirm !== id) {
            return yield* Effect.fail(
              finError(
                "CONFIRMATION_REQUIRED",
                `${id} guards a blocking event: switching it off for the project stops that guard there, so it takes the plugin's id typed back`,
                { reason: "blockingHooks", tag: "plugin.project.set" },
                `confirm with the plugin's id: finisherd plugin project set ${projectId} ${id} off`,
              ),
            );
          }
          const written = yield* Effect.try({ try: () => d.people.set(projectId, id, enabled, `${p.kind}:${p.id}`), catch: toFinError });
          const kind = enabled ? "plugin.enable" : guarding ? "plugin.project.disable" : "plugin.disable";
          d.audit.append({ kind, principal: { kind: p.kind, id: p.id }, outcome: "ok", details: { rpc: "plugin.project.set", pluginId: id, projectId, ...(guarding ? { hooks: true } : {}) } });
          // Its processes that served the project stop (fc §4.6: they are keyed per project).
          if (!enabled && d.hooks !== undefined) yield* d.hooks.stop(id, projectId);
          // Written and audited: the answer is a success from here. The whole intersection when it
          // reads; else (it failed, or the plugin went meanwhile) the record as written, logged.
          const person = { enabled: written.enabled, setBy: written.by, setAt: written.at };
          const asWritten = { id, offered: enabled, narrowedBy: enabled ? [] : [{ by: "person" as const }], person, ...(guards(id) ? { blockingHooks: true as const } : {}) };
          const read = yield* Effect.result(d.enablement.offer(projectId, { captured: d.authorizedDir(options, projectId) }));
          const again = read._tag === "Success" ? read.success.get(id) : undefined;
          if (again === undefined) d.log?.(`finisherd: plugin.project.set ${id} in ${projectId} was recorded; its offer could not be read again${read._tag === "Failure" ? `: ${read.failure.message}` : ""}`);
          return { projectId, pluginProject: again === undefined ? asWritten : entry(again) };
        }),
      ),
  };
}
