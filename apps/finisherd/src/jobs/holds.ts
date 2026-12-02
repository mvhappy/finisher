// Holds on queued jobs whose last attempt left an abandoned process (spec §6.2, 9b review H1):
// such a job is not run again until that process exits, and fails `RESOURCE_STUCK` past
// `ABANDONED_HOLD_MS`. Each hold is persisted with its deadline (jobs 0005, readiness audit
// CTRL-J6): a restart cannot see the old process exit, so a job the last run held stays held
// until that deadline instead of running beside it. A hold lasts through the job's pause and
// resume (Batch S review): it ends only when the process exits (`release`) or the job ends
// (`drop`); its deadline passing while the job is paused fails the job at its resume.
import { finError, toFinError } from "../errors.ts";
import { data, type Engine } from "./engine.ts";

/** How long a job waits queued for an abandoned process of its last attempt to exit (9b review H1). */
export const ABANDONED_HOLD_MS = 10 * 60_000;

export class Holds {
  readonly #e: Engine;
  /** Every hold, live or left by the last run, with its deadline (as `job_holds` has them). */
  #until = new Map<string, number>();
  /** The armed deadline timers, of held jobs that were queued since the start. */
  readonly #timers = new Map<string, () => void>();

  constructor(e: Engine) {
    this.#e = e;
  }

  /** At start, before recovery: the holds the last run left. */
  load(): void {
    this.#until = this.#e.d.store.engineState.holds();
  }

  /** After recovery: a left hold of a job that is gone or finished is dropped (a paused one waits for its resume). */
  prune(): void {
    for (const id of [...this.#until.keys()]) {
      const row = this.#e.d.store.row(id);
      if (row === undefined || row.finishedAt !== undefined) this.drop(id);
    }
  }

  /**
   * Holds queued `id` when it has a hold (live, or left by the last run) or an abandoned process
   * of its last attempt lives; whether it did. An existing hold keeps its deadline; one already
   * past fails the job at once.
   */
  holdIfNeeded(id: string): boolean {
    const e = this.#e;
    let until = this.#until.get(id);
    if (until === undefined) {
      if (!e.abandonment.holds(id)) return false;
      until = e.d.now() + ABANDONED_HOLD_MS;
      e.d.store.engineState.hold(id, until);
      this.#until.set(id, until);
    }
    if (this.#timers.has(id)) return true;
    e.d.log("warning", `job ${id}: held until an abandoned process of its last attempt exits`);
    this.#timers.set(id, e.d.timers.after(Math.max(0, until - e.d.now()), () => this.#expired(id)));
    return true;
  }

  /**
   * The deadline passed: a queued job fails `RESOURCE_STUCK`, its terminal write first (the
   * hold goes with `end`'s `drop`, so a crash between them leaves the hold, never a queued job
   * without it). A paused job keeps the hold and fails at its resume.
   */
  #expired(id: string): void {
    const e = this.#e;
    this.#timers.delete(id);
    if (e.crashed || e.closing) return;
    const row = e.d.store.row(id);
    if (row === undefined || row.finishedAt !== undefined) return this.drop(id);
    if (row.state !== "queued") return;
    const error = finError("RESOURCE_STUCK", "a process of the job's last attempt did not exit", { job: id, reason: "abandoned", waitedMs: ABANDONED_HOLD_MS });
    e.track(e.end(id, "failed", { error: data(error) }));
  }

  /** The hold on `id` ends (its process exited); false when it had none. */
  release(id: string): boolean {
    const had = this.#until.has(id);
    this.drop(id);
    return had;
  }

  /** Forgets any hold on `id`, live or left (its job ended). */
  drop(id: string): void {
    this.#timers.get(id)?.();
    this.#timers.delete(id);
    this.#until.delete(id);
    if (!this.#e.crashed) {
      try {
        this.#e.d.store.engineState.release(id);
      } catch (e) {
        this.#e.d.log("warning", `job ${id}: its hold row could not be removed (pruned at the next start): ${toFinError(e).message}`);
      }
    }
  }

  /** Close or crash: the timers stop; the holds stay persisted for the next start. */
  stop(): void {
    for (const cancel of this.#timers.values()) cancel();
    this.#timers.clear();
  }
}
