// The crash loop (sp8 spec §3.3; sp8b plan Decision 15; 8J Task 1, Decision 1): three
// `PLUGIN_CRASHED` job ends of one plugin in one scope (`scopesOfJob`: the job's project, else
// `library:<id>` for each library it reaches, else the server's `""`) within ten minutes loop
// that scope only. Crashes in different scopes never sum.
//
// - The **server's** scope (a system job: no project, no library) is today's loop: the row's
//   `state: crashLoop` and `problem: PLUGIN_CRASH_LOOP`, every process stopped, every project
//   blocked. Its queued jobs then fail `PLUGIN_CRASH_LOOP` when they are dispatched
//   (`program.ts` `unusable`, checked at warm dispatch and at every spawn).
// - A **project's or a library's** scope is a row of `plugin_crash_loops` (`crash-loops.ts`):
//   the plugin stays `active`, only the processes that served that scope's jobs are stopped
//   (`stopScope`), and that scope's jobs fail `PLUGIN_CRASH_LOOP {plugin, projectId|libraryId}`.
//
// Each audits `plugin.crashLoop {auto: true}` (with the project or library). Only a person's
// `plugin.enable` ends a loop (with `projectId`: that project's alone).
//
// Counted: jobs that end `PLUGIN_CRASHED`. A warm process that dies while idle fails no job,
// so it is not counted (its next job spawns a fresh process). The owner's enable starts the
// count again (`clear`), also after a disable without a loop; a disable keeps `problem` on a
// crash-looped plugin, since only the owner's enable clears it (Decision 15).
import type { JobView } from "@finisher/contracts";
import type { Audit } from "../../control/audit.ts";
import { SERVER_SCOPE, scopeDetails, scopesOfJob } from "../../jobs/job-scope.ts";
import type { PluginTables } from "../tables.ts";
import { splitVia } from "./program.ts";

export const CRASH_LOOP_CRASHES = 3;
export const CRASH_LOOP_WINDOW_MS = 10 * 60_000;

export interface CrashLoopDeps {
  readonly tables: PluginTables;
  readonly clock: () => number;
  readonly audit?: Audit;
  /** Stops every process of the plugin (the server's scope looped). */
  readonly stop: (id: string) => void;
  /** Stops the plugin's processes that served `scope`'s jobs, and fails its jobs there. */
  readonly stopScope: (id: string, scope: string) => void;
}

/** `onDone` for the job engine: counts the plugin family's `PLUGIN_CRASHED` ends per `(plugin, scope)`. */
export function makeCrashLoop(d: CrashLoopDeps): { onDone(job: JobView): void; clear(id: string, scope?: string): void } {
  const crashes = new Map<string, number[]>();
  const keyOf = (id: string, scope: string): string => `${id}\0${scope}`;
  const count = (id: string, scope: string): void => {
    const key = keyOf(id, scope);
    const now = d.clock();
    const recent = [...(crashes.get(key) ?? []).filter((t) => now - t < CRASH_LOOP_WINDOW_MS), now];
    if (recent.length < CRASH_LOOP_CRASHES) {
      crashes.set(key, recent);
      return;
    }
    crashes.delete(key);
    const row = d.tables.installedOne(id);
    if (row === undefined || row.state !== "active") return;
    if (scope === SERVER_SCOPE) {
      d.tables.store.tx(() => {
        d.tables.setState(id, row.enabled, "crashLoop", now);
        d.tables.setProblem(id, "PLUGIN_CRASH_LOOP");
      });
    } else if (!d.tables.crashLoops.add(id, scope, now)) return;
    d.audit?.append({
      kind: "plugin.crashLoop",
      principal: { kind: "system", id: "plugins" },
      outcome: "ok",
      code: "PLUGIN_CRASH_LOOP",
      // `auto`: the host stopped it, no person (spec §11; sp8b Task 15).
      details: { pluginId: id, version: row.version, count: CRASH_LOOP_CRASHES, code: "PLUGIN_CRASH_LOOP", auto: true, ...scopeDetails(scope) },
    });
    if (scope === SERVER_SCOPE) d.stop(id);
    else d.stopScope(id, scope);
  };
  return {
    clear: (id, scope) => {
      if (scope !== undefined) return void crashes.delete(keyOf(id, scope));
      for (const k of [...crashes.keys()]) if (k.startsWith(`${id}\0`)) crashes.delete(k);
    },
    onDone(job) {
      if (job.family !== "plugin" || job.error?.code !== "PLUGIN_CRASHED" || job.via === undefined) return;
      let id: string;
      try {
        id = splitVia(job.via.plugin).id;
      } catch {
        return;
      }
      // A job reaching several libraries counts in each (`scopesOfJob`).
      for (const scope of scopesOfJob(job)) count(id, scope);
    },
  };
}
