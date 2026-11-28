// Per-project crash loops (8J Task 1, Decision 1; fc §6.5, owner answer 15): the loops of a
// project's or a library's scope (`jobs/job-scope.ts`), one row of `plugin_crash_loops` each
// (plugins migration 0009), kept across a restart. The server-wide loop is not here: it is the
// plugin row's `state: crashLoop`. A person's `plugin.enable {id, projectId}` ends one
// project's (`clear(id, scope)`), a plain enable every one (`clear(id)`); `plugin.remove` and
// a developer plugin's removal drop the plugin's (`dropPlugin`); an update keeps them.
import type { StatementSync } from "node:sqlite";
import type { CrashLoopProblem } from "@finisher/contracts";
import type { ControlStore } from "../control/db.ts";
import { scopeDetails } from "../jobs/job-scope.ts";

export interface CrashLoopRow {
  readonly scope: string;
  readonly since: number;
}

export class CrashLoops {
  readonly #s: Record<"one" | "of" | "add" | "clearOne" | "clearAll", StatementSync>;

  constructor(store: ControlStore) {
    const p = (sql: string): StatementSync => store.db.prepare(sql);
    this.#s = {
      one: p("SELECT 1 AS x FROM plugin_crash_loops WHERE pluginId = ? AND scope = ?"),
      of: p("SELECT scope, since FROM plugin_crash_loops WHERE pluginId = ? ORDER BY scope"),
      add: p("INSERT OR IGNORE INTO plugin_crash_loops (pluginId, scope, since) VALUES (?, ?, ?)"),
      clearOne: p("DELETE FROM plugin_crash_loops WHERE pluginId = ? AND scope = ?"),
      clearAll: p("DELETE FROM plugin_crash_loops WHERE pluginId = ?"),
    };
  }

  /** Whether `id` is in a crash loop in `scope` (never true for the server's `""`: that is the row's state). */
  looped(id: string, scope: string): boolean {
    return scope !== "" && this.#s.one.get(id, scope) !== undefined;
  }

  /** `id`'s looped scopes, by scope. */
  of(id: string): readonly CrashLoopRow[] {
    return this.#s.of.all(id) as unknown as CrashLoopRow[];
  }

  /** `id`'s loops as `plugin.list` and `plugin.info` show them: `{code, projectId | libraryId, startedAt}`. */
  problemsOf(id: string): readonly CrashLoopProblem[] {
    return this.of(id).map((r) => ({ code: "PLUGIN_CRASH_LOOP", ...scopeDetails(r.scope), startedAt: Number(r.since) }));
  }

  /** Records `scope`'s loop; `false` when it already was one. */
  add(id: string, scope: string, since: number): boolean {
    if (scope === "") throw new Error("the server-wide crash loop is the plugin row's state");
    return Number(this.#s.add.run(id, scope, since).changes) > 0;
  }

  /** Ends `scope`'s loop, or every one of `id` without `scope`. */
  clear(id: string, scope?: string): void {
    if (scope === undefined) this.#s.clearAll.run(id);
    else this.#s.clearOne.run(id, scope);
  }

  /** The plugin is gone: its rows go with it. */
  dropPlugin(id: string): void {
    this.#s.clearAll.run(id);
  }
}
