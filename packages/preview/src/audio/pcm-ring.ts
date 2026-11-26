/**
 * PCM rings (6F Decisions 13 and 14): an asset's canonical 48 kHz PCM as the render worker's
 * feeder holds it for the worklet mixer, in `SharedArrayBuffer`s the worklet reads without a lock.
 *
 * A **span** ([`PcmSpan`]) is one shared buffer: a header and `channels × capacity` planar `f32`
 * frames, circular by source frame (`frame % capacity`). It holds source frames `[lo, hi)`,
 * `hi − lo ≤ capacity`. Frame numbers are unsigned 32-bit words (a source is at most 24 h, under
 * 2³² frames at 48 kHz), so each is one atomic word and never read torn.
 *
 * **Appends never stop a reader.** The writer appends at `hi`: it first moves `lo` past the
 * frames it is about to overwrite, then writes, then moves `hi`. A reader takes `[lo, hi)`,
 * copies frames inside it, then reads `lo` again: frames at or above that `lo` were not
 * overwritten while it copied, so a copy of frames the writer is not touching always succeeds,
 * however long the writer's block. **A reset** (the span starts again at another frame) bumps the
 * header's sequence word around its change, and a reader whose copy saw the sequence move throws
 * the copy away (retried, else missing: an underrun, never torn PCM). The source's length is
 * written under the same sequence. Readers never write.
 *
 * A **ring** ([`PcmRing`]) is an asset's spans: one per merged read span of the plan's cursors
 * (two clips of one recording 60 s apart keep two spans filled), at most [`MAX_SPANS`]. The
 * source's length (`total`, frames) is in every span's header: frames before 0 and from `total`
 * on are known silence, not underruns. `total` is unknown (`-1`) until the feeder learns it.
 *
 * [`fillWindow`] is the reader's one operation (the worklet's copy before each quantum, and the
 * mix-ahead loop's): the longest prefix of a wanted `[at, at + n)` it can serve, copied planar
 * into a slot. It allocates nothing (index loops, no views).
 */

/** Spans per asset: the worklet mixer's span slots per source (`window.rs` `SLOTS`). */
export const MAX_SPANS = 16;
/** The mixer's rate: every ring is 48 kHz. */
export const RATE = 48_000;
/** Header words: seq, lo, hi, capacity, channels, total + 1 (0: unknown), 2 spare. */
const HEADER_WORDS = 8;
const HEADER_BYTES = HEADER_WORDS * 4;
const SEQ = 0;
const LO = 1;
const HI = 2;
const CAP = 3;
const CH = 4;
const TOTAL = 5;
/** Copies retried when a reset raced them, before the frames count as missing. */
const READ_TRIES = 3;

const u32 = (h: Int32Array, i: number): number => Atomics.load(h, i) >>> 0;
const put = (h: Int32Array, i: number, v: number): void => void Atomics.store(h, i, v | 0);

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
    h[TOTAL] = total < 0 ? 0 : (total + 1) | 0;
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
    return u32(this.#h, LO);
  }

  /** One past the last frame held. */
  get hi(): number {
    return u32(this.#h, HI);
  }

  /** The source's length in frames, `-1` while unknown. */
  get total(): number {
    return u32(this.#h, TOTAL) - 1;
  }

  /** Writer: the source's length, once known. */
  setTotal(total: number): void {
    Atomics.add(this.#h, SEQ, 1);
    put(this.#h, TOTAL, total < 0 ? 0 : total + 1);
    Atomics.add(this.#h, SEQ, 1);
  }

  /** Writer: forgets every frame; the span is empty at `at`. */
  reset(at: number): void {
    Atomics.add(this.#h, SEQ, 1);
    put(this.#h, LO, at);
    put(this.#h, HI, at);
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
    const hi = this.hi;
    const skip = Math.max(0, n - cap);
    const next = hi + n;
    // The frames about to be overwritten leave the span first: a reader that copied them sees it.
    // Accepted risk: ECMAScript orders these plain `Float32Array` writes after the SeqCst store
    // of `lo` only for readers that synchronise with it, and a reader's plain copy is not ordered
    // before its own SeqCst re-read of `lo` either, so in theory a copy could see a new sample and
    // the old `lo`. The frames overwritten sit a span's capacity behind the head (the window keeps
    // about 1 s behind the playhead plus the margin, so ≈ 4 s or more from anything read), and
    // engines do not reorder across these atomics in practice; the seqlock this replaced had
    // the same gap.
    if (next - cap > this.lo) put(this.#h, LO, next - cap);
    for (let c = 0; c < this.channels; c++) {
      const src = planes[c]!;
      const base = c * cap;
      let f = hi + skip;
      for (let i = offset + skip, end = offset + n; i < end; i++, f++) this.#d[base + (f % cap)] = src[i]!;
    }
    put(this.#h, HI, next);
  }

  /**
   * Reader: copies the frames from `at` up to `limit` that this span holds into `dst` (planar,
   * channel `c` at `c × stride + offset`). The frames copied (0 when it does not hold `at`, or a
   * reset kept racing the copy).
   */
  copyRun(at: number, limit: number, dst: Float32Array, stride: number, offset: number): number {
    const cap = this.capacity;
    const d = this.#d;
    for (let tries = 0; tries < READ_TRIES; tries++) {
      const s1 = Atomics.load(this.#h, SEQ);
      if ((s1 & 1) !== 0) continue;
      const lo = u32(this.#h, LO);
      const hi = u32(this.#h, HI);
      if (at < lo || at >= hi) {
        if (Atomics.load(this.#h, SEQ) === s1) return 0;
        continue;
      }
      const n = Math.min(hi, limit) - at;
      for (let c = 0; c < this.channels; c++) {
        const src = c * cap;
        const out = c * stride + offset;
        for (let k = 0; k < n; k++) dst[out + k] = d[src + ((at + k) % cap)]!;
      }
      // Overwritten meanwhile: an append moved `lo` past `at`; a reset moved the sequence.
      if (Atomics.load(this.#h, SEQ) === s1 && at >= u32(this.#h, LO)) return n;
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
 * The writer's ring of one asset: its spans, created as the cursors ask and reused.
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

  /** A new span for `frames` (whole seconds, at least `minCapacity`; half again for growth). */
  #create(frames: number): PcmSpan {
    const cap = Math.max(this.minCapacity, Math.ceil((frames * 1.5) / RATE) * RATE);
    return PcmSpan.create(this.channels, cap, this.#total);
  }

  /**
   * Gives each wanted interval (disjoint, at most [`MAX_SPANS`]) a span: the one already holding
   * frames of it (when too small, a bigger one **with those frames copied in** takes its place,
   * so what plays keeps playing), else a free one big enough (reset), else a new one. Spans no
   * interval took are reset empty and kept for reuse. Answers the span per interval and whether
   * the list of buffers changed.
   */
  layout(wanted: readonly Interval[]): { spans: PcmSpan[]; changed: boolean } {
    if (wanted.length > MAX_SPANS) throw new RangeError(`${wanted.length} spans asked of one asset, at most ${MAX_SPANS}`);
    const free = new Set(this.#spans);
    let changed = false;
    const out: (PcmSpan | undefined)[] = wanted.map((w) => {
      for (const s of free) {
        if (!(s.hi > s.lo && s.lo < w.hi && w.lo < s.hi)) continue;
        free.delete(s);
        if (s.capacity >= w.hi - w.lo) return s;
        // Grown: the held frames of the interval move into the bigger span before it is published.
        const big = this.#create(w.hi - w.lo);
        const from = Math.max(s.lo, w.lo);
        big.reset(from);
        const n = s.hi - from;
        const planes = Array.from({ length: this.channels }, () => new Float32Array(n));
        const flat = new Float32Array(this.channels * n);
        const got = s.copyRun(from, s.hi, flat, n, 0);
        for (let c = 0; c < this.channels; c++) planes[c]!.set(flat.subarray(c * n, c * n + got));
        big.append(planes, got);
        this.#spans[this.#spans.indexOf(s)] = big;
        changed = true;
        return big;
      }
      return undefined;
    });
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
        pick = this.#create(w.hi - w.lo);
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
