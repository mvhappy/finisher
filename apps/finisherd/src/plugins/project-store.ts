// A person's own per-project switch of a plugin (8I Task 11a, fc §4.6): the only module that
// touches `plugin_project` (plugins 0014, registered by `tables.ts`). Read by the enablement
// (`customise/offered.ts`) and the hook stops (`customise/hook-stops.ts`, Task 11b), and written by
// `plugin.project.set` (`project-handlers.ts`).
import type { ControlStore } from "../control/db.ts";

/** The person's record for `pluginId` in a project. */
export interface PersonSwitch {
  readonly pluginId: string;
  readonly enabled: boolean;
  /** `<kind>:<id>` of the person. */
  readonly by: string;
  readonly at: number;
}

interface Row {
  readonly pluginId: string;
  readonly enabled: number;
  readonly by: string;
  readonly at: number;
}

const switchOf = (r: Row): PersonSwitch => ({ pluginId: r.pluginId, enabled: r.enabled === 1, by: r.by, at: r.at });

export class PluginProjects {
  readonly #control: Pick<ControlStore, "db">;
  readonly #clock: () => number;

  constructor(control: Pick<ControlStore, "db">, clock: () => number = Date.now) {
    this.#control = control;
    this.#clock = clock;
  }

  /** Records `enabled` for `pluginId` in `projectId` by `by`, replacing an earlier record. */
  set(projectId: string, pluginId: string, enabled: boolean, by: string): PersonSwitch {
    const at = this.#clock();
    this.#control.db
      .prepare("INSERT INTO plugin_project (projectId, pluginId, enabled, by, at) VALUES (?, ?, ?, ?, ?) ON CONFLICT (projectId, pluginId) DO UPDATE SET enabled = excluded.enabled, by = excluded.by, at = excluded.at")
      .run(projectId, pluginId, enabled ? 1 : 0, by, at);
    return { pluginId, enabled, by, at };
  }

  /** The record of `pluginId` in `projectId`, if any. */
  get(projectId: string, pluginId: string): PersonSwitch | undefined {
    const r = this.#control.db.prepare("SELECT pluginId, enabled, by, at FROM plugin_project WHERE projectId = ? AND pluginId = ?").get(projectId, pluginId) as unknown as Row | undefined;
    return r === undefined ? undefined : switchOf(r);
  }

  /** Every record of `projectId`, by plugin id. */
  rows(projectId: string): PersonSwitch[] {
    const rows = this.#control.db.prepare("SELECT pluginId, enabled, by, at FROM plugin_project WHERE projectId = ? ORDER BY pluginId").all(projectId) as unknown as Row[];
    return rows.map(switchOf);
  }
}
