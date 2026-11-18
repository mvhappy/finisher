// The job engine's persisted control state (readiness audit CTRL-J6; jobs 0005): a
// `pause {all}` and the holds on queued jobs whose last attempt left an abandoned process, so
// a restart neither resumes dispatch nor runs a held job beside that process.
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";

export class EngineStateStore {
  readonly #s: Record<"getFlag" | "setFlag" | "delFlag" | "holds" | "hold" | "release", StatementSync>;

  constructor(store: ControlStore) {
    const p = (sql: string): StatementSync => store.db.prepare(sql);
    this.#s = {
      getFlag: p("SELECT value FROM job_engine WHERE key = ?"),
      setFlag: p("INSERT INTO job_engine (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value"),
      delFlag: p("DELETE FROM job_engine WHERE key = ?"),
      holds: p("SELECT jobId, until FROM job_holds ORDER BY jobId"),
      hold: p("INSERT INTO job_holds (jobId, until) VALUES (?, ?) ON CONFLICT (jobId) DO UPDATE SET until = excluded.until"),
      release: p("DELETE FROM job_holds WHERE jobId = ?"),
    };
  }

  /** Whether a `pause {all}` holds dispatch. */
  pausedAll(): boolean {
    return (this.#s.getFlag.get("pausedAll") as { value: string } | undefined)?.value === "1";
  }

  setPausedAll(on: boolean): void {
    if (on) this.#s.setFlag.run("pausedAll", "1");
    else this.#s.delFlag.run("pausedAll");
  }

  /** The held jobs and when each hold gives up. */
  holds(): Map<string, number> {
    const rows = this.#s.holds.all() as unknown as Array<{ jobId: string; until: number }>;
    return new Map(rows.map((r) => [r.jobId, Number(r.until)]));
  }

  hold(job: string, until: number): void {
    this.#s.hold.run(job, until);
  }

  release(job: string): void {
    this.#s.release.run(job);
  }
}
