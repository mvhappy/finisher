/**
 * One decoder lane (6F Decisions 10, 12): a `VideoDecoder` on one proxy entry, its frame ring and
 * what it has queued, owned by one reader (a layer or item) and shared by readers attached past
 * the pool's caps (`pool.ts`).
 *
 * - **Requests** from the owner are ordered: each bumps `req`, and a seek that finds a newer
 *   request when its fetch returns gives way without touching the decoder (the newest wins).
 *   An attached reader's requests never move the playhead or reset the decoder, unless the pool
 *   lets it borrow the lane (`borrow`) when no request is in flight and the owner is not using it.
 * - **Playback.** A target already queued is waited for; one in the same or the next GOP past
 *   what is queued is reached by queueing more delta chunks (no reset, no flush), keeping
 *   [`AHEAD`] frames queued past the playhead while the decoder keeps up.
 * - **Hold-back.** A queued target not out after [`STALL_FLUSH_MS`] while the decoder has nothing
 *   left in its queue (it holds frames back) is flushed out; a decoder that is only slow is left
 *   alone. After a flush the next target in a later GOP continues from its keyframe, no reset.
 * - **Seek.** Anything else decodes from the keyframe at or before the target: `reset()` once the
 *   target's GOP is fetched, cancelling what older requests queued.
 * - **Timestamps.** Each chunk's `timestamp` is its sample index (= the original frame index), so
 *   a decoded `VideoFrame.timestamp` is that index, not microseconds; `duration` stays in µs.
 *   Ingest (Task 9) must not read the timestamp as a time.
 */
import { FrameRing, RING_MAX } from "./frame-ring.ts";
import type { Entry } from "./entries.ts";
import type { Tier } from "./gop-fetcher.ts";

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

/** Frames kept queued past the playhead: the ring's room after the playhead's frame and the reader's last good one. */
export const AHEAD = RING_MAX - 2;
/** A queued target not out after this long, with the decoder's queue empty, is flushed out. */
export const STALL_FLUSH_MS = 500;

/** A request a newer one replaced (or the lane closed). */
export class Superseded extends Error {}
/** An attached reader asked for a frame only a reset of the owner's decoder would give. */
export class Stalled extends Error {}
/** The decoder refused the entry's config (`configure`), or failed decoding. */
export class DecodeFailure extends Error {
  readonly configure: boolean;
  constructor(cause: unknown, configure: boolean) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
    this.configure = configure;
  }
}

export interface LaneDeps {
  readonly createDecoder: (init: DecoderInit) => DecoderLike;
  readonly createChunk: (init: ChunkInit) => unknown;
  readonly signal: AbortSignal;
}

interface Waiter {
  resolve(frame: FrameLike): void;
  reject(e: unknown): void;
}

export class Lane {
  readonly asset: string;
  readonly tier: Tier;
  /** The owning reader's key; attached readers' keys. */
  readonly owner: string;
  readonly attached = new Set<string>();
  entry: Entry;
  decoder: DecoderLike | undefined;
  readonly ring = new FrameRing<FrameLike>(RING_MAX);
  sawOutput = false;
  idle: ReturnType<typeof setTimeout> | undefined;
  /** Requests in flight (the idle close waits for none); the order of the last use and its render tick. */
  busy = 0;
  lastUse = 0;
  lastTick: number | undefined;
  /** The last tick the owner used the lane in; a borrower's request in flight. */
  ownerTick: number | undefined;
  borrowing: Promise<FrameLike> | undefined;
  /** Owner requests waiting for a borrower's to end: a borrow yields to them. */
  ownerWaiting = 0;
  readonly #deps: LaneDeps;
  /** Bumped by each reset of the decoder (and by `shut`): older decodes see it changed. */
  #gen = 0;
  /** Bumped by each owner request: an older seek that finds it changed gives way. */
  #req = 0;
  readonly #waiters = new Map<number, Waiter[]>();
  /** Frames handed out that outlived the ring, with how many readers still hold each. */
  readonly #orphans = new Map<FrameLike, number>();
  #removed = false;
  /** The last sample queued since the last configure; the highest index output. */
  #queuedTo = -1;
  #outputTo = -1;
  /** After a flush (or before any configure) only a keyframe may follow. */
  #needKey = true;
  #chain: Promise<void> = Promise.resolve();

  constructor(owner: string, entry: Entry, deps: LaneDeps) {
    this.owner = owner;
    this.asset = entry.asset;
    this.tier = entry.tier;
    this.entry = entry;
    this.#deps = deps;
  }

  /** The source frame index this lane shows now. */
  get playhead(): number {
    return this.ring.playhead;
  }

  /** Starts over on another entry (an H.264 one replaced by AV1); frames handed out stay valid. */
  rebase(entry: Entry): void {
    this.shut();
    this.entry = entry;
    this.sawOutput = false;
  }

  /**
   * Frame `index`, pinned for the caller (who gives it back with `release`). `owner` and `borrow`
   * (an attached reader the pool lets reset the lane once) move the playhead and may reset;
   * `attached` is served only what the lane reaches without a reset, else `Stalled`.
   */
  async frame(index: number, latency: boolean, mode: "owner" | "attached" | "borrow"): Promise<FrameLike> {
    if (this.#removed) throw new Superseded("the lane was removed");
    const owner = mode !== "attached";
    const req = owner ? ++this.#req : this.#req;
    if (owner) this.ring.setPlayhead(index);
    const held = this.ring.get(index);
    const d = this.decoder;
    const configured = d !== undefined && d.state === "configured";
    const open = configured && !this.#needKey;
    if (held !== undefined) {
      this.ring.pin(index);
      if (open && owner) this.#queue(index + AHEAD);
      return held;
    }
    if (open && index > this.#outputTo && index <= this.#queuedTo) return this.#await(index, owner);
    const k = (i: number): number => this.entry.fetcher.keyframeAtOrBefore(Math.min(i, this.entry.fetcher.samples - 1));
    if (open && index > this.#queuedTo && k(index) <= k(this.#queuedTo + 1)) return this.#await(index, true);
    // After a flush: a target whose GOP is not queued yet starts at its keyframe, no reset.
    if (owner && configured && this.#needKey && index > this.#queuedTo && k(index) > this.#queuedTo) {
      this.#queuedTo = k(index) - 1;
      this.#outputTo = k(index) - 1;
      this.#needKey = false;
      return this.#await(index, true);
    }
    if (!owner) throw new Stalled("the shared lane is elsewhere");
    return this.#seekTo(index, latency, req);
  }

  /**
   * Gives back a frame handed out: unpinned while the ring holds it; one that outlived its ring
   * (the lane shut or rebased) is closed when the last reader holding it gives it back.
   */
  release(index: number, frame: FrameLike): void {
    if (this.ring.get(index) === frame) {
      this.ring.unpin(index);
      return;
    }
    const n = this.#orphans.get(frame);
    if (n === undefined) return; // given back already (closed by its last holder)
    if (n > 1) this.#orphans.set(frame, n - 1);
    else {
      this.#orphans.delete(frame);
      frame.close();
    }
  }

  /** Closes the decoder and the ring; frames handed out stay valid, counted, until given back. */
  shut(): void {
    if (this.idle !== undefined) clearTimeout(this.idle);
    this.idle = undefined;
    this.#gen++;
    this.#rejectWaiters(new Superseded("closed"));
    this.#closeDecoder();
    for (const { frame, pins } of this.ring.clear()) this.#orphans.set(frame, (this.#orphans.get(frame) ?? 0) + pins);
  }

  /** `shut` for good: the pool forgot the lane, and no request opens a decoder on it again. */
  retire(): void {
    this.#removed = true;
    this.shut();
  }

  get removed(): boolean {
    return this.#removed;
  }

  /** `shut`, and every frame handed out closed too (the pool closing). */
  close(): void {
    this.shut();
    for (const f of this.#orphans.keys()) f.close();
    this.#orphans.clear();
  }

  #await(index: number, queue: boolean): Promise<FrameLike> {
    const want = this.#wait(index);
    if (queue) this.#queue(Math.max(index, this.ring.playhead) + AHEAD);
    return this.#watchStall(index, want);
  }

  async #seekTo(index: number, latency: boolean, req: number): Promise<FrameLike> {
    const entry = this.entry;
    const gen = this.#gen;
    const { fetcher } = entry;
    const key = fetcher.keyframeAtOrBefore(index);
    const planned = await fetcher.prefetch(index, this.tier, this.#deps.signal);
    const end = Math.min(index + AHEAD, Math.max(index, planned), fetcher.samples - 1);
    const samples = await fetcher.samplesFor(key, end, this.#deps.signal);
    // A newer request (any path), a lane shut or removed meanwhile, or a closed pool: this seek gives way, the decoder untouched.
    if (req !== this.#req || gen !== this.#gen || this.#removed || this.entry !== entry || this.#deps.signal.aborted) throw new Superseded("a newer request");
    this.#gen++;
    this.#rejectWaiters(new Superseded("a newer seek"));
    const decoder = this.#decoder();
    try {
      if (decoder.state === "configured") decoder.reset();
      decoder.configure({ ...entry.config, optimizeForLatency: latency });
    } catch (e) {
      this.#closeDecoder();
      throw new DecodeFailure(e, true);
    }
    this.#needKey = false;
    this.#queuedTo = key - 1;
    this.#outputTo = key - 1;
    const want = this.#wait(index);
    this.#decode(decoder, samples);
    return this.#watchStall(index, want);
  }

  /** Queues chunks after what is queued up to `to` (one run at a time), throttled by the decoder's queue. */
  #queue(to: number): void {
    const entry = this.entry;
    this.#chain = this.#chain
      .then(async () => {
        const d = this.decoder;
        const gen = this.#gen;
        const last = Math.min(to, entry.fetcher.samples - 1);
        if (d === undefined || d.state !== "configured" || this.#needKey || this.#queuedTo >= last) return;
        // The decoder's queue is longer than the ring and the playhead is queued: more when it has caught up.
        if (d.decodeQueueSize > RING_MAX && this.#queuedTo >= this.ring.playhead) return;
        const from = this.#queuedTo + 1;
        await entry.fetcher.prefetch(from, this.tier, this.#deps.signal);
        const samples = await entry.fetcher.samplesFor(from, last, this.#deps.signal);
        if (gen !== this.#gen || this.decoder !== d || d.state !== "configured" || this.#needKey || this.#queuedTo !== from - 1) return;
        this.#decode(d, samples);
      })
      .catch(() => {
        // A fetch that failed or was aborted: the next request queues again, or seeks.
      });
  }

  #decode(decoder: DecoderLike, samples: ReadonlyArray<{ index: number; key: boolean; durUs: number; data: Uint8Array }>): void {
    try {
      for (const s of samples) {
        decoder.decode(this.#deps.createChunk({ type: s.key ? "key" : "delta", timestamp: s.index, duration: s.durUs, data: s.data }) as never);
        this.#queuedTo = s.index;
      }
    } catch (e) {
      this.#fail(decoder, e);
      return;
    }
    // The end of the stream: nothing more pushes the last frames out but a flush.
    if (this.#queuedTo >= this.entry.fetcher.samples - 1) this.#flush();
  }

  /** Flushes what is queued out; a waiter for a queued frame still missing after it never comes. */
  #flush(): void {
    const d = this.decoder;
    if (d === undefined || d.state !== "configured" || this.#needKey) return;
    this.#needKey = true;
    const gen = this.#gen;
    const queued = this.#queuedTo;
    d.flush().then(
      () => {
        if (gen !== this.#gen || this.decoder !== d) return;
        for (const [i, list] of [...this.#waiters]) {
          if (i > queued) continue;
          this.#waiters.delete(i);
          for (const w of list) w.reject(new DecodeFailure(new Error(`frame ${i} was not output`), false));
        }
      },
      () => {
        // A reset (a newer seek), a close or an error: each settles the waiters itself.
      },
    );
  }

  /** Flushes the queue out when frame `index` is not out after `STALL_FLUSH_MS` and the decoder has nothing left queued. */
  #watchStall(index: number, want: Promise<FrameLike>): Promise<FrameLike> {
    const gen = this.#gen;
    let timer: ReturnType<typeof setTimeout>;
    const check = (): void => {
      if (gen !== this.#gen || !this.#waiters.has(index)) return;
      // Only slow (still decoding what it has): wait on.
      if ((this.decoder?.decodeQueueSize ?? 0) > 0) timer = setTimeout(check, STALL_FLUSH_MS);
      else this.#flush();
    };
    timer = setTimeout(check, STALL_FLUSH_MS);
    const clear = (): void => clearTimeout(timer);
    want.then(clear, clear);
    return want;
  }

  #wait(index: number): Promise<FrameLike> {
    return new Promise<FrameLike>((resolve, reject) => {
      const list = this.#waiters.get(index) ?? [];
      list.push({ resolve, reject });
      this.#waiters.set(index, list);
    });
  }

  #decoder(): DecoderLike {
    if (this.#removed) throw new Superseded("the lane was removed");
    if (this.decoder !== undefined && this.decoder.state !== "closed") return this.decoder;
    const decoder: DecoderLike = this.#deps.createDecoder({
      output: (frame) => {
        if (this.decoder !== decoder || this.#deps.signal.aborted) {
          frame.close();
          return;
        }
        this.sawOutput = true;
        const index = frame.timestamp;
        this.#outputTo = Math.max(this.#outputTo, index);
        const waiting = this.#waiters.get(index) ?? [];
        this.#waiters.delete(index);
        // Pinned once per waiter: each gives it back (`release`) when it is done with it.
        const held = this.ring.put(index, frame, waiting.length);
        for (const w of waiting) w.resolve(held);
      },
      error: (e) => this.#fail(decoder, e),
    });
    this.decoder = decoder;
    this.#needKey = true;
    return decoder;
  }

  /** The decoder failed (it closed itself): its waiters fail with it; the ring's frames stay. */
  #fail(decoder: DecoderLike, e: unknown): void {
    if (this.decoder !== decoder) return;
    const configure = e instanceof DOMException && e.name === "NotSupportedError";
    this.#closeDecoder();
    this.#rejectWaiters(new DecodeFailure(e, configure));
  }

  #rejectWaiters(e: unknown): void {
    const all = [...this.#waiters.values()].flat();
    this.#waiters.clear();
    for (const w of all) w.reject(e);
  }

  #closeDecoder(): void {
    const d = this.decoder;
    this.decoder = undefined;
    this.#needKey = true;
    if (d !== undefined && d.state !== "closed") d.close();
  }
}
