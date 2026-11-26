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
 */

/** What the ring needs of a `VideoFrame`. */
export interface RingFrame {
  close(): void;
}

export const RING_MAX = 8;

export class FrameRing<F extends RingFrame> {
  readonly max: number;
  readonly #frames = new Map<number, F>();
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

  /** Holds `frame` as original frame `index` (closing one held there already), then keeps the bound. */
  put(index: number, frame: F): void {
    const old = this.#frames.get(index);
    if (old !== undefined && old !== frame) old.close();
    this.#frames.set(index, frame);
    while (this.#frames.size > this.max) {
      const victim = this.#victim();
      this.#frames.get(victim)!.close();
      this.#frames.delete(victim);
    }
  }

  /** Closes and forgets every frame. */
  clear(): void {
    for (const f of this.#frames.values()) f.close();
    this.#frames.clear();
  }

  /** The farthest behind the playhead, else the farthest ahead of it. */
  #victim(): number {
    let behind: number | undefined;
    let ahead: number | undefined;
    for (const i of this.#frames.keys()) {
      if (i < this.#playhead) behind = behind === undefined ? i : Math.min(behind, i);
      else if (i > this.#playhead) ahead = ahead === undefined ? i : Math.max(ahead, i);
    }
    return behind ?? ahead ?? this.#playhead;
  }
}
