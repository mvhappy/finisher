// What stops a plugin's hook handlers (8I Task 11b; plugins-first-class §4.6 part 2, §4.2): the
// terms of enablement that may lift a guard, and nothing else. Read by the plugin layer at every
// handler's run (`plugins/host/hooks.ts` `useStops`), installed by `wiring.ts`.
//
// - **`managed`** (`managed-settings.json`'s `customise.forbid.plugins`, or the `hooks` kind in its
//   `forbid.kinds`, Task 11c: every plugin's): everywhere, a project's events and the server's
//   alike, blocking guards included (owner-confirmed 2026-12-02). Only a file that reads: an unreadable
//   `managed` hides every non-bundled plugin's offer (`sources.ts`), but a file anyone could
//   corrupt never lifts a guard.
// - **A person's own off for the event's project** (`plugin.project.set`, `plugin_project`): that
//   project's events only.
//
// A profile and a trusted project file narrow what is offered and never stop a hook (§4.6). The
// server's own switch is the plugin layer's (`held`), not a stop.
import type { Effect } from "effect";
import type { HookStop } from "../plugins/host/hooks.ts";
import type { PluginHostHooks } from "../plugins/host/processes.ts";
import type { PersonSwitch } from "../plugins/project-store.ts";
import { kindForbidden, namesPlugin } from "./enablement.ts";
import { notEnabled } from "./offered.ts";
import type { ManagedDoc } from "./types.ts";

/**
 * Stops the processes that served `projectId` for plugin `id` (a person's per-project off,
 * `plugin.project.set`): a project's crash-loop scope is its id (`jobs/job-scope.ts`), so only
 * that project's warm workers retire; its in-flight jobs end with the person's refusal.
 */
export const projectStop =
  (host: Pick<PluginHostHooks, "stop">) =>
  (id: string, projectId: string): Effect.Effect<void> =>
    host.stop(id, { scope: projectId, fail: notEnabled(projectId, { id, offered: false, narrowedBy: [{ by: "person" }] }) });

export interface HookStopDeps {
  /** `managed` as it reads now (`LayerSources.managedNow`). */
  readonly managed: () => ManagedDoc;
  /** The person's record of `pluginId` in `projectId`, if any. */
  readonly person: (projectId: string, pluginId: string) => PersonSwitch | undefined;
}

export function hookStops(d: HookStopDeps): HookStop {
  return (pluginId, projectId) => {
    const managed = d.managed();
    if (managed.unreadable !== true && (managed.forbid?.plugins ?? []).some((e) => namesPlugin(e, pluginId))) return "managed-settings.json forbids the plugin";
    if (kindForbidden({ managed }, "hooks")) return "managed-settings.json forbids the hooks kind";
    if (projectId !== undefined && d.person(projectId, pluginId)?.enabled === false) return "a person switched the plugin off for this project";
    return undefined;
  };
}
