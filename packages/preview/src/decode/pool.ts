/**
 * The decoder pool (6F Decisions 8–12): WebCodecs `VideoDecoder`s fed whole GOPs fetched through
 * capability URLs, each with its frame ring.
 *
 * - **Readers.** A reader is one consumer of an asset's frames: a layer or item (`SeekOptions.reader`,
 *   default the asset). Two clips of one recording at 0 s and 60 s in one frame are two readers
 *   (Decision 14's case): each has its own decoder per tier ("lane"), ring, last good frame and
 *   seek sequence, so neither cancels the other. The proxy entry (its bytes and sample table) is
 *   shared per (asset, tier) (`entries.ts`).
 * - **Sampling** (Decision 11). The frame of a source time is `frame_at(table.bin, t)` in `fin-wasm`
 *   (`SourceFrames`), the function `fin look` and export use; the proxy's own table is for byte
 *   offsets only, and its decode index is the original frame index (Decision 10).
 * - **Timestamps.** Each chunk's `timestamp` is its sample index (= the original frame index), so a
 *   decoded `VideoFrame.timestamp` is that index, not microseconds; `duration` stays in µs. Ingest
 *   (Task 9) must not read the timestamp as a time.
 * - **Playback.** A target the decoder already has queued is waited for; one in the same or the
 *   next GOP past what is queued is reached by queueing more delta chunks, no reset or flush. The
 *   lane keeps [`AHEAD`] frames queued past the playhead (fewer while the decoder's queue is longer
 *   than the ring), so stepping frame by frame finds each frame decoded.
 * - **Scrub** (Decision 12). Anything else (backward, or beyond the next GOP) is a seek: decode
 *   from the keyframe at or before the target, in the `1080` proxy, or the `540` one while a drag
 *   moves faster than 2 s of timeline per second of wall time (or `1080` is not ready). A newer
 *   seek cancels older decodes: `decoder.reset()` once the target's GOP is fetched and about to
 *   be queued. A target that does not come out within [`STALL_FLUSH_MS`] (or the end of the
 *   stream) is flushed out.
 * - **Codec** (Decision 8). An H.264 entry the browser refuses to configure, or whose first GOP
 *   fails before its first output, is asked for again as AV1 and `codecFallback` is reported; a
 *   refused config otherwise is `CODEC_UNAVAILABLE`, a failed decode `DECODE_FAILED`.
 * - **Idle** decoders close 5 s after their last use (not while a seek runs on them).
 *
 * **Frames handed out** are the ring's own, pinned (`frame-ring.ts`): an answer's frame is the
 * reader's last good frame, valid until the reader's next frame is answered or the pool closes;
 * the caller never closes it. Pins count in the ring's bound of 8, so nothing escapes it while
 * the decoder is open; a decoder that closes leaves its pinned frames to their readers.
 */
import type { CapTarget } from "../session/cap-urls.ts";
import { type FinErrorLike, finError } from "../session/rpc.ts";
import { defaultIsConfigSupported, type IsConfigSupported, type ProxyCodec } from "../probe.ts";
import { type CodecFallback, type DecodeRpc, type Entry, type PoolCaps, ProxyEntries, type SourceFramesLike } from "./entries.ts";
import { FrameRing, RING_MAX } from "./frame-ring.ts";
import type { DemuxLike, Tier } from "./gop-fetcher.ts";

export type { CodecFallback, DecodeRpc, PoolCaps, SourceFramesLike } from "./entries.ts";
export type { CapTarget };

/** What the pool uses of a `VideoFrame`. */
export interface FrameLike {
  readonly timestamp: number;
  close(): void;
}

export interface DecoderInit {
  output(frame: FrameLike): void;
  error(e: Error): void;
}

/** What the pool uses of a `VideoDecoder`. */
export interface DecoderLike {
  readonly state: string;
  readonly decodeQueueSize: number;
  configure(config: VideoDecoderConfig): void;
  decode(chunk: never): void;
  flush(): Promise<void>;
  reset(): void;
  close(): void;
}

export interface ChunkInit {
  readonly type: "key" | "delta";
  /** The original frame index: what the decoder hands back on the frame. */
  readonly timestamp: number;
  readonly duration: number;
  readonly data: Uint8Array;
}

export type PoolEvent =
  | { readonly type: "notice"; readonly notice: FinErrorLike }
  | { readonly type: "codecFallback"; readonly fallback: CodecFallback }
  | { readonly type: "proxyReady"; readonly asset: string; readonly tier: Tier };

export interface PoolOptions {
  readonly rpc: DecodeRpc;
  readonly caps: PoolCaps;
  readonly projectId: string;
  readonly branch?: string;
  /** `preferredCodec(probe, shell)`. */
  readonly codec: ProxyCodec;
  /** `new ProxyDemux(len)` of the loaded `fin-wasm` (the entry's key is for tests). */
  readonly createDemux: (len: number, key: string) => DemuxLike;
  /** `new SourceFrames(tableBin)` of the loaded `fin-wasm`. */
  readonly createSourceFrames: (tableBin: Uint8Array) => SourceFramesLike;
  readonly createDecoder?: (init: DecoderInit) => DecoderLike;
  readonly createChunk?: (init: ChunkInit) => unknown;
  /** Default `VideoDecoder.isConfigSupported`; checked once per H.264 entry before its first configure. */
  readonly isConfigSupported?: IsConfigSupported;
  readonly now?: () => number;
  readonly idleMs?: number;
  readonly onEvent?: (e: PoolEvent) => void;
}

export interface SeekOptions {
  /** The playhead is being dragged: decode for latency, and drop to `540` when the drag is fast. */
  readonly dragging?: boolean;
  /** Who reads (a layer or item id); default the asset. Readers never cancel each other. */
  readonly reader?: string;
}

export interface FrameAnswer {
  /** The reader's last good frame (this seek's when `stale` is false); `null` before the first. */
  readonly frame: FrameLike | null;
  /** The original frame index `frame` shows. */
  readonly index: number | null;
  readonly tier: Tier | null;
  /** `frame` is not this seek's target. */
  readonly stale: boolean;
  /** The time is outside the source (spec §10.2: its first or last frame is shown). */
  readonly outOfRange: boolean;
  readonly reason?: "superseded" | "proxyUnavailable" | "error";
}

export interface PoolReport {
  readonly codec: ProxyCodec;
  readonly codecFallback: readonly CodecFallback[];
  /** Decoders open now. */
  readonly decoders: number;
  /** Frames held by each open decoder's ring (pinned ones included). */
  readonly ringFrames: readonly number[];
}

export const IDLE_CLOSE_MS = 5_000;
/** Seconds of timeline per second of wall time above which a drag uses the `540` proxy. */
export const FAST_DRAG = 2;
/** Frames kept queued past the playhead: the ring's room after the playhead's frame and the reader's last good one. */
export const AHEAD = RING_MAX - 2;
/** A target queued but not out after this long is flushed out (a decoder that holds frames back). */
export const STALL_FLUSH_MS = 500;

/** A seek a newer one replaced. */
class Superseded extends Error {}
/** The decoder refused the entry's config (`configure`), or failed decoding. */
class DecodeFailure extends Error {
  readonly configure: boolean;
  constructor(cause: unknown, configure: boolean) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
    this.configure = configure;
  }
}

interface Waiter {
  resolve(frame: FrameLike): void;
  reject(e: unknown): void;
}

interface Lane {
  readonly tier: Tier;
  entry: Entry | undefined;
  decoder: DecoderLike | undefined;
  readonly ring: FrameRing<FrameLike>;
  /** Bumped by each seek that resets the decoder: an older decode that finds it changed was cancelled. */
  gen: number;
  readonly waiters: Map<number, Waiter[]>;
  sawOutput: boolean;
  idle: ReturnType<typeof setTimeout> | undefined;
  /** In-flight seeks on the lane (the idle close waits for none). */
  busy: number;
  /** The last sample queued since the last configure; the highest index output. */
  queuedTo: number;
  outputTo: number;
  /** After a flush (or before any configure) only a keyframe may follow. */
  needKey: boolean;
  /** Queueing more chunks runs one at a time. */
  chain: Promise<void>;
}

interface Reader {
  readonly asset: string;
  readonly lanes: Map<Tier, Lane>;
  seq: number;
  last: { t: number; at: number } | undefined;
  good: { frame: FrameLike; index: number; tier: Tier; lane: Lane } | undefined;
}

const defaultDecoder = (init: DecoderInit): DecoderLike => new VideoDecoder(init as VideoDecoderInit) as unknown as DecoderLike;
const defaultChunk = (init: ChunkInit): unknown => new EncodedVideoChunk(init as EncodedVideoChunkInit);

export class DecoderPool {
  readonly #o: PoolOptions;
  readonly #readers = new Map<string, Reader>();
  readonly #entries: ProxyEntries;
  readonly #abort = new AbortController();
  readonly #now: () => number;
  readonly #idleMs: number;
  #closed = false;

  constructor(o: PoolOptions) {
    this.#o = o;
    this.#now = o.now ?? (() => performance.now());
    this.#idleMs = o.idleMs ?? IDLE_CLOSE_MS;
    this.#entries = new ProxyEntries({
      rpc: o.rpc,
      caps: o.caps,
      projectId: o.projectId,
      ...(o.branch === undefined ? {} : { branch: o.branch }),
      codec: o.codec,
      createDemux: o.createDemux,
      createSourceFrames: o.createSourceFrames,
      isConfigSupported: o.isConfigSupported ?? defaultIsConfigSupported(),
      signal: this.#abort.signal,
      notice: (n) => this.#notice(n),
      onReady: (asset, tier) => o.onEvent?.({ type: "proxyReady", asset, tier }),
      onFallback: (fallback) => o.onEvent?.({ type: "codecFallback", fallback }),
    });
  }

  /** The frame of `asset` at source time `num/den` s for `opts.reader` (see the module's note on ownership). */
  async seek(asset: string, t: { readonly num: number; readonly den: number }, opts: SeekOptions = {}): Promise<FrameAnswer> {
    if (this.#closed) throw finError("INVALID_REQUEST", "the decoder pool is closed");
    const r = this.#reader(asset, opts.reader);
    const seq = ++r.seq;
    const dragging = opts.dragging === true;
    const fast = this.#fast(r, t.num / t.den) && dragging;
    for (let attempt = 0; ; attempt++) {
      const picked = await this.#pick(r, fast ? ["540", "1080"] : ["1080", "540"]);
      if (this.#closed || seq !== r.seq) return this.#stale(r, "superseded");
      if (!("lane" in picked)) return this.#stale(r, picked.making ? "proxyUnavailable" : "error");
      const { lane, entry } = picked;
      const at = entry.frames.frameAt(t.num, t.den);
      const index = at[0]!;
      lane.busy++;
      this.#stopIdle(lane);
      try {
        const frame = await this.#frame(lane, entry, index, dragging);
        if (this.#closed || seq !== r.seq) {
          this.#release(lane, index, frame);
          return this.#stale(r, "superseded");
        }
        if (r.good !== undefined) this.#release(r.good.lane, r.good.index, r.good.frame);
        r.good = { frame, index, tier: lane.tier, lane };
        return { frame, index, tier: lane.tier, stale: false, outOfRange: at[1] === 1 };
      } catch (e) {
        if (e instanceof Superseded || this.#closed) return this.#stale(r, "superseded");
        const failure = e instanceof DecodeFailure ? e : new DecodeFailure(e, false);
        if (entry.codec === "h264" && !lane.sawOutput && attempt === 0) {
          this.#entries.fallBack(asset, lane.tier, failure.configure ? "configure" : "decode");
          continue;
        }
        const details = { asset, tier: lane.tier, where: "client", index, reason: failure.message };
        this.#notice(
          failure.configure
            ? finError("CODEC_UNAVAILABLE", `this browser does not decode the ${lane.tier} proxy of asset ${asset} (${entry.config.codec})`, { ...details, direction: "decode", codec: entry.config.codec }, "request the proxy with codec av1")
            : finError("DECODE_FAILED", `the ${lane.tier} proxy of asset ${asset} did not decode here`, details),
        );
        return this.#stale(r, "error");
      } finally {
        lane.busy--;
        this.#touch(lane);
      }
    }
  }

  report(): PoolReport {
    const open = [...this.#readers.values()].flatMap((r) => [...r.lanes.values()]).filter((l) => l.decoder !== undefined);
    return { codec: this.#o.codec, codecFallback: [...this.#entries.fallbacks], decoders: open.length, ringFrames: open.map((l) => l.ring.size) };
  }

  /** Closes every decoder, ring, fetched proxy and last good frame, and stops watching jobs. */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#abort.abort();
    const closed = new Set<FrameLike>();
    for (const r of this.#readers.values()) {
      for (const lane of r.lanes.values()) for (const f of this.#shut(lane)) closed.add(f);
      if (r.good !== undefined) closed.add(r.good.frame);
      r.good = undefined;
    }
    for (const f of closed) f.close();
    this.#entries.close();
  }

  #reader(asset: string, reader: string | undefined): Reader {
    const id = `${asset}\n${reader ?? ""}`;
    let r = this.#readers.get(id);
    if (r === undefined) this.#readers.set(id, (r = { asset, lanes: new Map(), seq: 0, last: undefined, good: undefined }));
    return r;
  }

  /** Whether the playhead moves faster than `FAST_DRAG` since the reader's previous seek (every seek is a sample). */
  #fast(r: Reader, t: number): boolean {
    const now = this.#now();
    const last = r.last;
    r.last = { t, at: now };
    if (last === undefined) return false;
    const moved = Math.abs(t - last.t);
    const wall = (now - last.at) / 1000;
    return wall <= 0 ? moved > 0 : moved / wall > FAST_DRAG;
  }

  /** The first of `tiers` whose entry is ready, with the reader's lane on it. */
  async #pick(r: Reader, tiers: readonly Tier[]): Promise<{ lane: Lane; entry: Entry } | { making: boolean }> {
    let making = false;
    for (const tier of tiers) {
      const st = await this.#entries.get(r.asset, tier);
      if (st.s === "ready") return { lane: this.#lane(r, tier, st.entry), entry: st.entry };
      making ||= st.s === "making";
    }
    return { making };
  }

  /** The reader's lane on `entry`: a lane on another entry (an H.264 one replaced) starts over. */
  #lane(r: Reader, tier: Tier, entry: Entry): Lane {
    let lane = r.lanes.get(tier);
    if (lane === undefined) {
      lane = { tier, entry, decoder: undefined, ring: new FrameRing(RING_MAX), gen: 0, waiters: new Map(), sawOutput: false, idle: undefined, busy: 0, queuedTo: -1, outputTo: -1, needKey: true, chain: Promise.resolve() };
      r.lanes.set(tier, lane);
    } else if (lane.entry !== entry) {
      this.#shut(lane);
      lane.entry = entry;
      lane.sawOutput = false;
    }
    return lane;
  }

  /** Frame `index` of the lane, pinned for the caller: from the ring, from the decoder's queue, by queueing more, or by a seek. */
  async #frame(lane: Lane, entry: Entry, index: number, latency: boolean): Promise<FrameLike> {
    lane.ring.setPlayhead(index);
    const held = lane.ring.get(index);
    const d = lane.decoder;
    const open = d !== undefined && d.state === "configured" && !lane.needKey;
    if (held !== undefined) {
      lane.ring.pin(index);
      if (open) this.#queue(lane, entry, index + AHEAD);
      return held;
    }
    if (open && index > lane.outputTo && index <= lane.queuedTo) {
      const want = this.#wait(lane, index);
      this.#queue(lane, entry, index + AHEAD);
      return this.#watchStall(lane, index, want);
    }
    const k = entry.fetcher.keyframeAtOrBefore.bind(entry.fetcher);
    if (open && index > lane.queuedTo && k(index) <= k(Math.min(lane.queuedTo + 1, entry.fetcher.samples - 1))) {
      const want = this.#wait(lane, index);
      this.#queue(lane, entry, index + AHEAD);
      return this.#watchStall(lane, index, want);
    }
    return this.#seekTo(lane, entry, index, latency);
  }

  /** A seek: decode from the keyframe at or before `index`, cancelling what was queued. */
  async #seekTo(lane: Lane, entry: Entry, index: number, latency: boolean): Promise<FrameLike> {
    const gen = ++lane.gen;
    const { fetcher } = entry;
    const key = fetcher.keyframeAtOrBefore(index);
    const planned = await fetcher.prefetch(index, lane.tier, this.#abort.signal);
    const end = Math.min(index + AHEAD, Math.max(index, planned), fetcher.samples - 1);
    const samples = await fetcher.samplesFor(key, end, this.#abort.signal);
    if (gen !== lane.gen || lane.entry !== entry || this.#closed) throw new Superseded("a newer seek");
    // The target's GOP is about to be queued: what older seeks queued is cancelled now.
    this.#rejectWaiters(lane, new Superseded("a newer seek"));
    const decoder = this.#decoder(lane);
    try {
      if (decoder.state === "configured") decoder.reset();
      decoder.configure({ ...entry.config, optimizeForLatency: latency });
    } catch (e) {
      this.#closeDecoder(lane);
      throw new DecodeFailure(e, true);
    }
    lane.needKey = false;
    lane.queuedTo = key - 1;
    lane.outputTo = key - 1;
    const want = this.#wait(lane, index);
    this.#decode(lane, decoder, samples);
    return this.#watchStall(lane, index, want);
  }

  /** Queues chunks after what is queued up to `to` (one run at a time), throttled by the decoder's queue. */
  #queue(lane: Lane, entry: Entry, to: number): void {
    lane.chain = lane.chain
      .then(async () => {
        const d = lane.decoder;
        const gen = lane.gen;
        const last = Math.min(to, entry.fetcher.samples - 1);
        if (d === undefined || d.state !== "configured" || lane.needKey || lane.queuedTo >= last) return;
        // The decoder's queue is longer than the ring: it gets more when it has caught up.
        const playhead = lane.ring.playhead;
        if (d.decodeQueueSize > RING_MAX && lane.queuedTo >= playhead) return;
        const from = lane.queuedTo + 1;
        await entry.fetcher.prefetch(from, lane.tier, this.#abort.signal);
        const samples = await entry.fetcher.samplesFor(from, last, this.#abort.signal);
        if (gen !== lane.gen || lane.decoder !== d || d.state !== "configured" || lane.needKey || lane.queuedTo !== from - 1) return;
        this.#decode(lane, d, samples);
      })
      .catch(() => {
        // A fetch that failed or was aborted: the next request queues again, or seeks.
      });
  }

  #decode(lane: Lane, decoder: DecoderLike, samples: ReadonlyArray<{ index: number; key: boolean; durUs: number; data: Uint8Array }>): void {
    const makeChunk = this.#o.createChunk ?? defaultChunk;
    try {
      for (const s of samples) {
        decoder.decode(makeChunk({ type: s.key ? "key" : "delta", timestamp: s.index, duration: s.durUs, data: s.data }) as never);
        lane.queuedTo = s.index;
      }
    } catch (e) {
      this.#fail(lane, decoder, e);
      return;
    }
    // The end of the stream: nothing more pushes the last frames out but a flush.
    if (lane.entry !== undefined && lane.queuedTo >= lane.entry.fetcher.samples - 1) this.#flush(lane);
  }

  /** Flushes what is queued out; any waiter still missing after it never comes. */
  #flush(lane: Lane): void {
    const d = lane.decoder;
    if (d === undefined || d.state !== "configured" || lane.needKey) return;
    lane.needKey = true;
    const gen = lane.gen;
    d.flush().then(
      () => {
        if (gen === lane.gen && lane.decoder === d) this.#rejectWaiters(lane, new DecodeFailure(new Error("the frame was not output"), false));
      },
      () => {
        // A reset (a newer seek), a close or an error: each settles the waiters itself.
      },
    );
  }

  /** Flushes the queue out when `want` (frame `index`) has not come out after `STALL_FLUSH_MS`. */
  #watchStall(lane: Lane, index: number, want: Promise<FrameLike>): Promise<FrameLike> {
    const gen = lane.gen;
    const timer = setTimeout(() => {
      if (gen === lane.gen && lane.waiters.has(index)) this.#flush(lane);
    }, STALL_FLUSH_MS);
    const clear = (): void => clearTimeout(timer);
    want.then(clear, clear);
    return want;
  }

  /** Frame `index` when it comes out, pinned for the caller. */
  #wait(lane: Lane, index: number): Promise<FrameLike> {
    return new Promise<FrameLike>((resolve, reject) => {
      const list = lane.waiters.get(index) ?? [];
      list.push({ resolve, reject });
      lane.waiters.set(index, list);
    });
  }

  #decoder(lane: Lane): DecoderLike {
    if (lane.decoder !== undefined && lane.decoder.state !== "closed") return lane.decoder;
    const make = this.#o.createDecoder ?? defaultDecoder;
    const decoder: DecoderLike = make({
      output: (frame) => {
        if (lane.decoder !== decoder || this.#closed) {
          frame.close();
          return;
        }
        lane.sawOutput = true;
        const index = frame.timestamp;
        lane.outputTo = Math.max(lane.outputTo, index);
        const waiting = lane.waiters.get(index) ?? [];
        lane.waiters.delete(index);
        // Pinned once per waiter: each gives it back (`#release`) when it is done with it.
        const held = lane.ring.put(index, frame, waiting.length);
        for (const w of waiting) w.resolve(held);
      },
      error: (e) => this.#fail(lane, decoder, e),
    });
    lane.decoder = decoder;
    lane.needKey = true;
    return decoder;
  }

  /** The decoder failed (it closed itself): its waiters fail with it; the ring's frames stay. */
  #fail(lane: Lane, decoder: DecoderLike, e: unknown): void {
    if (lane.decoder !== decoder) return;
    const configure = e instanceof DOMException && e.name === "NotSupportedError";
    this.#closeDecoder(lane);
    this.#rejectWaiters(lane, new DecodeFailure(e, configure));
  }

  #rejectWaiters(lane: Lane, e: unknown): void {
    const all = [...lane.waiters.values()].flat();
    lane.waiters.clear();
    for (const w of all) w.reject(e);
  }

  #closeDecoder(lane: Lane): void {
    const d = lane.decoder;
    lane.decoder = undefined;
    lane.needKey = true;
    if (d !== undefined && d.state !== "closed") d.close();
  }

  /** Gives back a frame handed out: unpinned while its ring holds it, else (its decoder gone) closed. */
  #release(lane: Lane, index: number, frame: FrameLike): void {
    if (lane.ring.get(index) === frame) lane.ring.unpin(index);
    else frame.close();
  }

  #stopIdle(lane: Lane): void {
    if (lane.idle !== undefined) clearTimeout(lane.idle);
    lane.idle = undefined;
  }

  /** A use ended: the decoder closes `idleMs` after the last one, unless a seek runs on it then. */
  #touch(lane: Lane): void {
    this.#stopIdle(lane);
    if (this.#closed || lane.busy > 0) return;
    lane.idle = setTimeout(() => {
      lane.idle = undefined;
      if (lane.busy === 0) this.#shut(lane);
    }, this.#idleMs);
  }

  /** Closes the lane's decoder and ring; answers the pinned frames, now their readers'. */
  #shut(lane: Lane): FrameLike[] {
    this.#stopIdle(lane);
    lane.gen++;
    this.#rejectWaiters(lane, new Superseded("closed"));
    this.#closeDecoder(lane);
    return lane.ring.clear();
  }

  #stale(r: Reader, reason: NonNullable<FrameAnswer["reason"]>): FrameAnswer {
    const g = r.good;
    return { frame: g?.frame ?? null, index: g?.index ?? null, tier: g?.tier ?? null, stale: true, outOfRange: false, reason };
  }

  #notice(notice: FinErrorLike): void {
    this.#o.onEvent?.({ type: "notice", notice });
  }
}
