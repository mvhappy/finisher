/**
 * The player's side of the canvas hold (spec 6 §30.7): when to send a playing draw so the
 * worker's canvas commit, not the request, lands after `Tick.holdUntilMs`.
 *
 * The worker draws in parallel with the wait, so the send is moved ahead of the hold by the
 * worker's fastest recent draw (`Drawn.workMs`, the last `WINDOW` playing draws): the commit,
 * which comes with the task that posts the reply or later, still lands after the hold, and the
 * reply comes at about max(hold, send + draw), not hold + draw. A hold that added its whole
 * length to every draw would push a draw of 9 ms or more past the next rAF at 60 Hz, which then
 * finds it still in flight and drops a frame of 60 fps content.
 *
 * The worker's time, not send to reply on the main thread: that includes the reply's way back
 * and its pickup, which a busy main thread stretches, and would send draws early. The fastest,
 * not a typical one, over a long window (about a second of 30 fps): a provider whose draws are
 * bimodal (a cached server frame in about 1 ms among 10 ms misses) keeps its fast case in it.
 * The residual: a draw faster than every one of the last `WINDOW` commits early by the
 * difference. Not seen on the idle harness (spec 6 §30.7); not a guarantee.
 */

/** The recent playing draws the estimate takes its minimum of. */
export const WINDOW = 32;

export class DrawHold {
  readonly #ms: number[] = [];

  /** A playing draw's time in the worker, ms (`Drawn.workMs`). */
  drew(ms: number): void {
    this.#ms.push(Math.max(0, ms));
    if (this.#ms.length > WINDOW) this.#ms.shift();
  }

  /** How long to wait at `nowMs` before sending a draw held until `untilMs`, whole ms (0: send now). */
  waitMs(untilMs: number, nowMs: number): number {
    const fastest = this.#ms.length === 0 ? 0 : Math.min(...this.#ms);
    // `setTimeout` truncates a fraction: rounding up never sends early.
    return Math.max(0, Math.ceil(untilMs - fastest - nowMs));
  }
}
