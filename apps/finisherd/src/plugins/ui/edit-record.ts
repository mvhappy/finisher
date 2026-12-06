// The surfaces-edit records (plan 8K Task 10, Decision 8; first-class spec §5.4): a person's "let
// this plugin's surfaces edit this project", one control.db row per plugin and project
// (`plugin_ui_edit`, plugins 0015). Present, a `writes: true` command a person starts from one of
// the plugin's surfaces in that project runs without the host's confirmation; an
// agent-originated write (a reveal's, a card's on an agent's result) never reads it. Set and
// cleared by `plugin.ui.edit.set` (people only, audited as `plugin.uiEdit`), listed by
// `plugin.ui.edit.list`; an uninstall deletes the plugin's rows (`tables.ts` `deletePlugin`).
import type { UiEditRecord } from "@finisher/core-types";
import type { ControlStore } from "../../control/db.ts";

export function makeUiEdits(store: ControlStore) {
  const p = (sql: string) => store.db.prepare(sql);
  const s = {
    set: p("INSERT INTO plugin_ui_edit (plugin, project, setBy, setAt) VALUES (?, ?, ?, ?) ON CONFLICT (plugin, project) DO UPDATE SET setBy = excluded.setBy, setAt = excluded.setAt"),
    clear: p("DELETE FROM plugin_ui_edit WHERE plugin = ? AND project = ?"),
    one: p("SELECT 1 AS x FROM plugin_ui_edit WHERE plugin = ? AND project = ?"),
    list: p("SELECT plugin, setBy, setAt FROM plugin_ui_edit WHERE project = ? ORDER BY plugin"),
  };
  return {
    /** Sets (`allow`) or clears `plugin`'s record in `project`; whether anything changed. */
    set(plugin: string, project: string, allow: boolean, by: string, at: number): boolean {
      if (!allow) return Number(s.clear.run(plugin, project).changes) > 0;
      s.set.run(plugin, project, by, at);
      return true;
    },
    allowed: (plugin: string, project: string): boolean => s.one.get(plugin, project) !== undefined,
    list: (project: string): UiEditRecord[] =>
      (s.list.all(project) as Array<{ plugin: string; setBy: string; setAt: number | bigint }>).map((r) => ({ plugin: r.plugin, setBy: r.setBy, setAt: Number(r.setAt) })),
  };
}

export type UiEdits = ReturnType<typeof makeUiEdits>;
