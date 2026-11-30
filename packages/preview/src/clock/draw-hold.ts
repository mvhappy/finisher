/**
 * The player's side of the canvas hold (spec 6 §30.7): when to send a playing draw so the
 * worker's canvas commit, not the request, lands after `Tick.holdUntilMs`.
 *
 * The worker draws in parallel with the wait, so the send is moved ahead of the hold by the
 * fastest recent draw (send to reply, the last `WINDOW`): the commit still comes after the
 * hold, and the reply comes at about max(hold, send + draw), not hold + draw. A hold that
 * added its whole length to every draw would push a draw of 9 ms or more past the next rAF at
 * 60 Hz, which then finds it still in flight and drops a frame of 60 fps content. The fastest
 * draw, not a typical one: a draw faster than the estimate would commit before the hold.
 */

/** The recent playing draws the estimate takes its minimum of. */
const WINDOW = 8;

export class DrawHold {
  readonly #ms: number[] = [];

  /** A playing draw's time from its send to its reply, ms. */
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
