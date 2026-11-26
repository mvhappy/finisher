/**
 * PCM rings (6F Decisions 13 and 14): an asset's canonical 48 kHz PCM as the render worker's
 * feeder holds it for the worklet mixer, in `SharedArrayBuffer`s the worklet reads without a lock.
 *
 * A **span** ([`PcmSpan`]) is one shared buffer: a header and `channels × capacity` planar `f32`
 * frames, circular by source frame (`frame % capacity`). It holds source frames `[lo, hi)`,
 * `hi − lo ≤ capacity`. The writer only appends at `hi` (the oldest frames make room) or resets
 * to an empty span at a new `lo`; every write is bracketed by the header's **seqlock** (the
 * sequence is odd while a write is under way), so a reader copies, then checks the sequence did
 * not move, and a copy that raced a write is retried or treated as missing (an underrun, never
 * torn PCM). Readers never write.
 *
 * A **ring** ([`PcmRing`]) is an asset's spans: one per read cursor of the plan, cursors whose
 * source spans overlap sharing one (two clips of one recording 60 s apart keep two spans filled),
 * at most [`MAX_SPANS`]. The source's length (`total`, frames) is in every span's header: frames
 * before 0 and from `total` on are known silence, not underruns. `total` is unknown (`-1`) until
 * the feeder learns it (a `pcm48` entry whose last chunk was not read yet).
 *
 * [`fillWindow`] is the reader's one operation (the worklet's copy before each quantum, and the
 * mix-ahead loop's): the longest prefix of a wanted `[at, at + n)` it can serve, copied planar
 * into a slot. It allocates nothing.
 */

/** Spans per asset: the worklet mixer's span slots per source (`window.rs` `SLOTS`). */
export const MAX_SPANS = 16;
/** The mixer's rate: every ring is 48 kHz. */
export const RATE = 48_000;
/** Header words: seq, lo (2), hi (2), capacity, channels, total (2), spare. */
const HEADER_WORDS = 10;
const HEADER_BYTES = HEADER_WORDS * 4;
const SEQ = 0;
const LO = 1;
const HI = 3;
const CAP = 5;
const CH = 6;
const TOTAL = 7;
/** Copies retried when they raced a write, before the frames count as missing. */
const READ_TRIES = 3;
const TWO32 = 2 ** 32;

function load64(h: Int32Array, i: number): number {
  return Atomics.load(h, i + 1) * TWO32 + (Atomics.load(h, i) >>> 0);
}

function store64(h: Int32Array, i: number, v: number): void {
  Atomics.store(h, i, v % TWO32 | 0);
  Atomics.store(h, i + 1, Math.floor(v / TWO32));
}

/** One shared span of an asset's PCM. Construct it over a buffer another thread made, or `create` one. */
export class PcmSpan {
  readonly buffer: SharedArrayBuffer;
  readonly channels: number;
  readonly capacity: number;
  readonly #h: Int32Array;
  readonly #d: Float32Array;

  static create(channels: number, capacity: number, total = -1): PcmSpan {
    if (!(channels === 1 || channels === 2) || !Number.isInteger(capacity) || capacity < 1) throw new RangeError(`a span holds 1 or 2 channels of at least one frame, not ${channels} × ${capacity}`);
    const buffer = new SharedArrayBuffer(HEADER_BYTES + channels * capacity * 4);
    const h = new Int32Array(buffer, 0, HEADER_WORDS);
    h[CAP] = capacity;
    h[CH] = channels;
    store64(h, TOTAL, total);
    return new PcmSpan(buffer);
  }

  constructor(buffer: SharedArrayBuffer) {
    this.buffer = buffer;
    this.#h = new Int32Array(buffer, 0, HEADER_WORDS);
    this.capacity = this.#h[CAP]!;
    this.channels = this.#h[CH]!;
    this.#d = new Float32Array(buffer, HEADER_BYTES, this.channels * this.capacity);
  }

  /** The first frame held (as of the last completed write). */
  get lo(): number {
    return load64(this.#h, LO);
  }

  /** One past the last frame held. */
  get hi(): number {
    return load64(this.#h, HI);
  }

  /** The source's length in frames, `-1` while unknown. */
  get total(): number {
    const lo = Atomics.load(this.#h, TOTAL);
    const hi = Atomics.load(this.#h, TOTAL + 1);
    return hi < 0 ? -1 : hi * TWO32 + (lo >>> 0);
  }

  /** Writer: the source's length, once known. */
  setTotal(total: number): void {
    store64(this.#h, TOTAL, total);
  }

  /** Writer: forgets every frame; the span is empty at `at`. */
  reset(at: number): void {
    Atomics.add(this.#h, SEQ, 1);
    store64(this.#h, LO, at);
    store64(this.#h, HI, at);
    Atomics.add(this.#h, SEQ, 1);
  }

  /**
   * Writer: appends `n` frames at `hi` from `planes` (one array per channel, read from `offset`).
   * Past the capacity the oldest frames are dropped; more than the capacity keeps the last ones.
   */
  append(planes: readonly Float32Array[], n: number, offset = 0): void {
    if (planes.length !== this.channels) throw new RangeError(`a ${this.channels}-channel span was given ${planes.length} planes`);
    if (n <= 0) return;
    const cap = this.capacity;
    const lo = this.lo;
    const hi = this.hi;
    const skip = Math.max(0, n - cap);
    Atomics.add(this.#h, SEQ, 1);
    for (let c = 0; c < this.channels; c++) {
      const src = planes[c]!;
      const base = c * cap;
      let f = hi + skip;
      let i = offset + skip;
      const end = offset + n;
      while (i < end) {
        const at = f % cap;
        const k = Math.min(end - i, cap - at);
        this.#d.set(src.subarray(i, i + k), base + at);
        i += k;
        f += k;
      }
    }
    const next = hi + n;
    store64(this.#h, LO, Math.max(lo, next - cap));
    store64(this.#h, HI, next);
    Atomics.add(this.#h, SEQ, 1);
  }

  /**
   * Reader: copies the frames from `at` up to `limit` that this span holds into `dst` (planar,
   * channel `c` at `c × stride + offset`), as one consistent read. The frames copied (0 when it
   * does not hold `at` or kept racing a write).
   */
  copyRun(at: number, limit: number, dst: Float32Array, stride: number, offset: number): number {
    const cap = this.capacity;
    for (let tries = 0; tries < READ_TRIES; tries++) {
      const s1 = Atomics.load(this.#h, SEQ);
      if ((s1 & 1) !== 0) continue;
      const lo = load64(this.#h, LO);
      const hi = load64(this.#h, HI);
      if (at < lo || at >= hi) {
        if (Atomics.load(this.#h, SEQ) === s1) return 0;
        continue;
      }
      const n = Math.min(hi, limit) - at;
      for (let c = 0; c < this.channels; c++) {
        let f = at;
        let o = c * stride + offset;
        const end = at + n;
        while (f < end) {
          const i = f % cap;
          const k = Math.min(end - f, cap - i);
          dst.set(this.#d.subarray(c * cap + i, c * cap + i + k), o);
          f += k;
          o += k;
        }
      }
      if (Atomics.load(this.#h, SEQ) === s1) return n;
    }
    return 0;
  }
}

/** An asset's spans as the reader sees them. */
export interface RingView {
  readonly channels: number;
  readonly spans: readonly PcmSpan[];
}

/**
 * Reader: the longest prefix of source frames `[at, at + n)` that `ring` can serve, written
 * planar into `dst` from `base` (channel `c` at `base + c × n`): ring frames where a span holds
 * them, zeros before frame 0 and from the source's end on. Answers the prefix's length (`n` when
 * all of it).
 */
export function fillWindow(ring: RingView, at: number, n: number, dst: Float32Array, base = 0): number {
  const end = at + n;
  const ch = ring.channels;
  const total = ring.spans.length > 0 ? ring.spans[0]!.total : -1;
  let p = at;
  while (p < end) {
    if (p < 0 || (total >= 0 && p >= total)) {
      const stop = p < 0 ? Math.min(end, 0) : end;
      for (let c = 0; c < ch; c++) dst.fill(0, base + c * n + (p - at), base + c * n + (stop - at));
      p = stop;
      continue;
    }
    const limit = total >= 0 ? Math.min(end, total) : end;
    let k = 0;
    const spans = ring.spans;
    for (let i = 0; i < spans.length && k === 0; i++) k = spans[i]!.copyRun(p, limit, dst, n, base + p - at);
    if (k === 0) break;
    p += k;
  }
  return p - at;
}

/** A wanted source interval `[lo, hi)` of one ring. */
export interface Interval {
  lo: number;
  hi: number;
}

/**
 * The writer's ring of one asset: its spans, created as the cursors ask and reused. `onSpans`
 * hears every change of the span list (new buffers to post to the worklet).
 */
export class PcmRing {
  readonly asset: string;
  readonly channels: number;
  readonly minCapacity: number;
  #spans: PcmSpan[] = [];
  #total = -1;

  constructor(asset: string, channels: number, minCapacity = 12 * RATE) {
    this.asset = asset;
    this.channels = channels;
    this.minCapacity = minCapacity;
  }

  get spans(): readonly PcmSpan[] {
    return this.#spans;
  }

  get total(): number {
    return this.#total;
  }

  setTotal(total: number): void {
    this.#total = total;
    for (const s of this.#spans) s.setTotal(total);
  }

  /**
   * Gives each wanted interval (disjoint, at most [`MAX_SPANS`]) a span: the one already holding
   * frames of it, else a free one (reset), else a new one; a span too small for its interval is
   * replaced by a bigger one. Spans no interval took are reset empty and kept for reuse. Answers
   * the span per interval and whether the list of buffers changed.
   */
  layout(wanted: readonly Interval[]): { spans: PcmSpan[]; changed: boolean } {
    if (wanted.length > MAX_SPANS) throw new RangeError(`${wanted.length} spans asked of one asset, at most ${MAX_SPANS}`);
    const free = new Set(this.#spans);
    const out: (PcmSpan | undefined)[] = wanted.map((w) => {
      for (const s of free) {
        if (s.capacity >= w.hi - w.lo && s.hi > s.lo && s.lo < w.hi && w.lo < s.hi) {
          free.delete(s);
          return s;
        }
      }
      return undefined;
    });
    let changed = false;
    for (let i = 0; i < wanted.length; i++) {
      if (out[i] !== undefined) continue;
      const w = wanted[i]!;
      let pick: PcmSpan | undefined;
      for (const s of free) {
        if (s.capacity >= w.hi - w.lo) {
          pick = s;
          break;
        }
      }
      if (pick === undefined) {
        // The smallest too-small free span goes; the new one takes its place in the list.
        const small = [...free].sort((a, b) => a.capacity - b.capacity)[0];
        if (small !== undefined) {
          free.delete(small);
          this.#spans.splice(this.#spans.indexOf(small), 1);
        }
        pick = PcmSpan.create(this.channels, Math.max(this.minCapacity, Math.ceil((w.hi - w.lo) / RATE) * RATE), this.#total);
        this.#spans.push(pick);
        changed = true;
      } else free.delete(pick);
      pick.reset(w.lo);
      out[i] = pick;
    }
    for (const s of free) if (s.hi > s.lo) s.reset(s.lo);
    return { spans: out as PcmSpan[], changed };
  }
}
