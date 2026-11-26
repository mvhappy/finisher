// The engine's handle on a running job (spec §6.2–6.3, 5C-1 plan Decisions 23, 29, 37): the
// strongest stop request wins (cancel > close > pause); a pause asked before a close is
// remembered, so the job is paused, not interrupted, when the close stops it (9b review M2).
// Every attempt and every `prepare` of the run binds to it; a request reaches each at once.

/**
 * Why a run is stopped. `close` is a graceful stop of `finisherd`: a resumable job goes back
 * to the queue without spending an attempt (as a pause, 9b review L6); only a crash, found at
 * the next start, spends one.
 */
export type StopReason = "cancel" | "pause" | "close";
const STOP_RANK: Record<StopReason, number> = { pause: 0, close: 1, cancel: 2 };

export class RunControl {
  /**
   * The run spent an attempt at its dispatch (an isolation run spends none, spec §6.5): a pause
   * or close that stops it refunds only that (readiness audit CTRL-J7).
   */
  readonly spent: boolean;
  requested: StopReason | undefined;
  /** A pause was asked (it may have been outranked by a close since). */
  pauseRequested = false;
  /** Raised to utility QoS (spec 5 §6.2, Gitea #84): the run's later spawns start there. */
  promoted = false;
  #stops = new Set<(reason: StopReason, graceMs: number) => void>();
  #promotes = new Set<() => void>();
  #grace = 0;

  constructor(spent = true) {
    this.spent = spent;
  }

  request(reason: StopReason, graceMs: number): void {
    if (reason === "pause") this.pauseRequested = true;
    if (this.requested !== undefined && STOP_RANK[this.requested] >= STOP_RANK[reason]) return;
    this.requested = reason;
    this.#grace = graceMs;
    for (const stop of [...this.#stops]) stop(reason, graceMs);
  }

  /** Calls `stop` for each request from now on, and at once for a request made before; the function returned unbinds it. */
  bind(stop: (reason: StopReason, graceMs: number) => void): () => void {
    this.#stops.add(stop);
    if (this.requested !== undefined) stop(this.requested, this.#grace);
    return () => {
      this.#stops.delete(stop);
    };
  }

  /** Raises the run to utility QoS once; each bound attempt sends its processes `promote`. */
  promote(): void {
    if (this.promoted) return;
    this.promoted = true;
    for (const f of [...this.#promotes]) f();
  }

  /** Calls `f` at the promotion (not for one made before: those spawns start at utility); the function returned unbinds it. */
  onPromote(f: () => void): () => void {
    this.#promotes.add(f);
    return () => {
      this.#promotes.delete(f);
    };
  }
}
