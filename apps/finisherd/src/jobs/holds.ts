// Holds on queued jobs whose last attempt left an abandoned process (spec §6.2, 9b review H1):
// such a job is not run again until that process exits, and fails `RESOURCE_STUCK` past
// `ABANDONED_HOLD_MS`. Each hold is persisted with its deadline (jobs 0005, readiness audit
// CTRL-J6): a restart cannot see the old process exit, so a job the last run held stays held
// until that deadline instead of running beside it.
import { finError } from "../errors.ts";
import { data, type Engine } from "./engine.ts";

/** How long a job waits queued for an abandoned process of its last attempt to exit (9b review H1). */
export const ABANDONED_HOLD_MS = 10 * 60_000;

export class Holds {
  readonly #e: Engine;
  /** The live holds' timers. */
  readonly #timers = new Map<string, () => void>();
  /** The holds the last run left, by job: each resumes at the job's next `enqueue`. */
  #restored = new Map<string, number>();

  constructor(e: Engine) {
    this.#e = e;
  }

  /** At start, before recovery: the holds the last run left. */
  load(): void {
    this.#restored = this.#e.d.store.engineState.holds();
  }

  /** After recovery: a left hold of a job that is gone or finished is dropped (a paused one waits for its resume). */
  prune(): void {
    for (const id of [...this.#restored.keys()]) {
      const row = this.#e.d.store.row(id);
      if (row === undefined || row.finishedAt !== undefined) this.drop(id);
    }
  }

  /** Holds queued `id` when an abandoned process of its last attempt lives or the last run held it; whether it did. */
  holdIfNeeded(id: string): boolean {
    const e = this.#e;
    const until = e.abandonment.holds(id) ? e.d.now() + ABANDONED_HOLD_MS : this.#restored.get(id);
    if (until === undefined) return false;
    this.#restored.delete(id);
    this.#timers.get(id)?.();
    e.d.log("warning", `job ${id}: held until an abandoned process of its last attempt exits`);
    e.d.store.engineState.hold(id, until);
    const cancel = e.d.timers.after(Math.max(0, until - e.d.now()), () => {
      if (e.crashed) return;
      this.#timers.delete(id);
      e.d.store.engineState.release(id);
      if (e.d.store.row(id)?.state !== "queued") return;
      const error = finError("RESOURCE_STUCK", "a process of the job's last attempt did not exit", { job: id, reason: "abandoned", waitedMs: ABANDONED_HOLD_MS });
      e.track(e.end(id, "failed", { error: data(error) }));
    });
    this.#timers.set(id, cancel);
    return true;
  }

  /** The hold on `id` ends (its process exited); false when it had none. */
  release(id: string): boolean {
    const had = this.#timers.has(id);
    this.drop(id);
    return had;
  }

  /** Forgets any hold on `id`, live or left (its job ended). */
  drop(id: string): void {
    this.#timers.get(id)?.();
    this.#timers.delete(id);
    this.#restored.delete(id);
    if (!this.#e.crashed) this.#e.d.store.engineState.release(id);
  }
}
