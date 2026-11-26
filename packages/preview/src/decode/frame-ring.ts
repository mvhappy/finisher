/**
 * The frame ring (6F Decision 10): one decoder's decoded frames, kept by **original frame
 * index**. A proxy holds exactly one frame per original frame, in order (spec §7.1), so the
 * decode-order index of a proxy sample is the original frame it shows; the pool stamps each
 * chunk with that index as its timestamp and the decoder hands it back on the frame.
 *
 * At most [`RING_MAX`] frames are held per decoder: a hardware decoder stalls when its frames
 * are not `close()`d. When a frame comes in over the bound, the one farthest **behind** the
 * playhead is closed first; with none behind, the one farthest ahead (never the playhead's own
 * while another is left).
 *
 * A frame handed out (a reader's last good frame, a frame on its way to a reader) is **pinned**:
 * it stays in the ring, counted in the bound, and is never evicted until unpinned. No copy of a
 * frame exists outside the ring while its decoder is open, so the bound is the decoder's real
 * count. `clear` closes the unpinned frames and hands the pinned ones to the caller.
 */

/** What the ring needs of a `VideoFrame`. */
export interface RingFrame {
  close(): void;
}

export const RING_MAX = 8;

export class FrameRing<F extends RingFrame> {
  readonly max: number;
  readonly #frames = new Map<number, F>();
  readonly #pins = new Map<number, number>();
  #playhead = 0;

  constructor(max = RING_MAX) {
    if (!Number.isInteger(max) || max < 1) throw new RangeError(`a frame ring holds at least one frame, not ${max}`);
    this.max = max;
  }

  get size(): number {
    return this.#frames.size;
  }

  get playhead(): number {
    return this.#playhead;
  }

  /** The original frame index the player shows now: what "behind" and "ahead" are measured from. */
  setPlayhead(index: number): void {
    this.#playhead = index;
  }

  has(index: number): boolean {
    return this.#frames.has(index);
  }

  get(index: number): F | undefined {
    return this.#frames.get(index);
  }

  /** The indices held, ascending. */
  indices(): number[] {
    return [...this.#frames.keys()].sort((a, b) => a - b);
  }

  /**
   * Holds `frame` as original frame `index`, pinned `pins` times, then keeps the bound. A frame
   * already held there is replaced (and closed) unless it is pinned: then `frame` is closed and
   * the held one kept (and pinned `pins` more times). Answers the frame held.
   */
  put(index: number, frame: F, pins = 0): F {
    const old = this.#frames.get(index);
    let held = frame;
    if (old !== undefined && old !== frame) {
      if (this.isPinned(index)) {
        frame.close();
        held = old;
      } else old.close();
    }
    this.#frames.set(index, held);
    for (let i = 0; i < pins; i++) this.pin(index);
    this.#trim();
    return held;
  }

  /** Keeps frame `index` (held) until a matching `unpin`. */
  pin(index: number): void {
    if (!this.#frames.has(index)) throw new RangeError(`frame ${index} is not held`);
    this.#pins.set(index, (this.#pins.get(index) ?? 0) + 1);
  }

  unpin(index: number): void {
    const n = this.#pins.get(index);
    if (n === undefined) return;
    if (n > 1) this.#pins.set(index, n - 1);
    else this.#pins.delete(index);
    this.#trim();
  }

  isPinned(index: number): boolean {
    return this.#pins.has(index);
  }

  /** Closes and forgets every unpinned frame; the pinned ones are forgotten unclosed and returned with their pin counts (now the caller's). */
  clear(): Array<{ frame: F; pins: number }> {
    const kept: Array<{ frame: F; pins: number }> = [];
    for (const [i, f] of this.#frames) {
      const pins = this.#pins.get(i);
      if (pins !== undefined) kept.push({ frame: f, pins });
      else f.close();
    }
    this.#frames.clear();
    this.#pins.clear();
    return kept;
  }

  #trim(): void {
    while (this.#frames.size > this.max) {
      const victim = this.#victim();
      if (victim === undefined) return; // all pinned: the bound holds again once one is unpinned
      this.#frames.get(victim)!.close();
      this.#frames.delete(victim);
    }
  }

  /** The farthest behind the playhead, else the farthest ahead of it, else the playhead's own; never a pinned one. */
  #victim(): number | undefined {
    let behind: number | undefined;
    let ahead: number | undefined;
    let at: number | undefined;
    for (const i of this.#frames.keys()) {
      if (this.#pins.has(i)) continue;
      if (i < this.#playhead) behind = behind === undefined ? i : Math.min(behind, i);
      else if (i > this.#playhead) ahead = ahead === undefined ? i : Math.max(ahead, i);
      else at = i;
    }
    return behind ?? ahead ?? at;
  }
}
