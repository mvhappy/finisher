/**
 * The decoder pool (6F Decisions 8–12): one WebCodecs `VideoDecoder` per (asset, tier) in use,
 * each with its frame ring, fed whole GOPs fetched through capability URLs.
 *
 * - **Entries.** `media.proxy {tier, codec, wait: false}` names the proxy's cache entry (its
 *   `proxy.mp4` and the original's `table.bin`); `PROXY_UNAVAILABLE` (still `making`) keeps the
 *   last good frame up, says so in a notice, watches the job (`jobs.watch`) and asks again when
 *   it ends (`proxyReady`).
 * - **Codec** (Decision 8). The probe's choice is a first choice only: an H.264 entry whose
 *   config the browser refuses, or whose first GOP fails before its first output, is asked for
 *   again as AV1 (for every tier of that asset) and `codecFallback` is reported.
 * - **Sampling** (Decision 11). The frame of a source time is `frame_at(table.bin, t)` in
 *   `fin-wasm` (`SourceFrames`), the function `fin look` and export use; the proxy's own table
 *   is for byte offsets only, and its decode index is the original frame index (Decision 10).
 * - **Scrub** (Decision 12). A seek decodes from the keyframe at or before the target in the
 *   `1080` proxy, or the `540` one while a drag moves faster than 2 s of timeline per second of
 *   wall time (or `1080` is not ready); a newer seek cancels older decodes: `decoder.reset()`
 *   once the target's GOP is fetched and about to be queued. Frames up to the ring's size past
 *   the target are decoded with it, so playback steps through the ring.
 * - **Idle** decoders are closed 5 s after their last use (their rings with them); the fetched
 *   bytes and the sample table stay.
 *
 * The frame an answer carries is the pool's own copy, the asset's **last good frame**: it stays
 * valid until a newer frame of that asset is answered or the pool closes, and the caller never
 * closes it. It is one frame per asset beside the rings' 8 per decoder.
 */
import type { JobState, JobWatchEvent, MediaProxyPayload } from "@finisher/contracts";
import type { ProxyCodec as EntryCodec, ProxyTier } from "@finisher/core-types";
import type { CapTarget } from "../session/cap-urls.ts";
import { type FinErrorLike, finError, isFinError } from "../session/rpc.ts";
import { defaultIsConfigSupported, type IsConfigSupported, type ProxyCodec } from "../probe.ts";
import { FrameRing, RING_MAX } from "./frame-ring.ts";
import { capBytes, type DemuxLike, GopFetcher, type RangeReader, type Tier } from "./gop-fetcher.ts";

export type MediaProxyParams = typeof MediaProxyPayload.Type;
/**
 * The fields of a `media.proxy` answer the pool reads (`MediaProxySuccess` is pinned as an
 * encoded answer in the contracts, so its schema type is opaque here).
 */
export interface MediaProxyResult {
  readonly asset: string;
  readonly tier: ProxyTier;
  readonly codec: EntryCodec;
  readonly key: string;
  readonly state: "ready" | "making";
  readonly job?: string | null;
}

/** The calls the pool makes (the page's RPC client provides them; tests pass a fake). */
export interface DecodeRpc {
  mediaProxy(params: MediaProxyParams): Promise<MediaProxyResult>;
  /** `jobs.watch {ids}`: each job's view, then its events; `signal` ends it. */
  jobsWatch(params: { ids: readonly string[] }, signal: AbortSignal): AsyncIterable<JobWatchEvent>;
}

/** What the pool reads bytes through: `CapUrls`. */
export interface PoolCaps extends RangeReader {
  readAll(target: CapTarget, signal?: AbortSignal): Promise<Uint8Array>;
}

/** What the pool uses of a `VideoFrame`. */
export interface FrameLike {
  readonly timestamp: number;
  close(): void;
  clone(): FrameLike;
}

export interface DecoderInit {
  output(frame: FrameLike): void;
  error(e: Error): void;
}

/** What the pool uses of a `VideoDecoder`. */
export interface DecoderLike {
  readonly state: string;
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

/** What the pool uses of `fin-wasm`'s `SourceFrames` (`frameAt` → `[index, outOfRange]`). */
export interface SourceFramesLike {
  frameAt(num: number, den: number): Float64Array;
  free(): void;
}

export interface CodecFallback {
  readonly asset: string;
  readonly tier: Tier;
  readonly from: "h264";
  readonly reason: "configure" | "decode";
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
  /** Default `VideoDecoder.isConfigSupported`; checked once per entry before its first configure. */
  readonly isConfigSupported?: IsConfigSupported;
  readonly now?: () => number;
  readonly idleMs?: number;
  readonly onEvent?: (e: PoolEvent) => void;
}

export interface SeekOptions {
  /** The playhead is being dragged: decode for latency, and drop to `540` when the drag is fast. */
  readonly dragging?: boolean;
}

export interface FrameAnswer {
  /** The asset's last good frame (this seek's when `stale` is false); `null` before the first. */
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
  /** Frames held by each open decoder's ring. */
  readonly ringFrames: readonly number[];
}

export const IDLE_CLOSE_MS = 5_000;
/** Seconds of timeline per second of wall time above which a drag uses the `540` proxy. */
export const FAST_DRAG = 2;
/** A `PROXY_UNAVAILABLE` with no job to watch, or an entry that failed to open, is asked again after this long. */
const RETRY_MS = 2_000;
const ENDED: ReadonlySet<JobState> = new Set<JobState>(["succeeded", "failed", "cancelled", "interrupted"]);
export const PROXY_FILE = "proxy.mp4";
export const TABLE_FILE = "table.bin";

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

interface Entry {
  readonly key: string;
  readonly codec: ProxyCodec;
  readonly fetcher: GopFetcher;
  readonly frames: SourceFramesLike;
  readonly config: VideoDecoderConfig;
}

type LaneState = { s: "none" } | { s: "resolving"; p: Promise<void> } | { s: "ready"; entry: Entry } | { s: "making" } | { s: "failed"; error: FinErrorLike };

interface Waiter {
  resolve(frame: FrameLike): void;
  reject(e: unknown): void;
}

interface Lane {
  readonly asset: string;
  readonly tier: Tier;
  state: LaneState;
  decoder: DecoderLike | undefined;
  readonly ring: FrameRing<FrameLike>;
  /** Bumped by each decode: an older one that finds it changed was cancelled. */
  gen: number;
  readonly waiters: Map<number, Waiter[]>;
  sawOutput: boolean;
  idle: ReturnType<typeof setTimeout> | undefined;
}

interface AssetState {
  seq: number;
  last: { t: number; at: number } | undefined;
  good: { frame: FrameLike; index: number; tier: Tier } | undefined;
}

const defaultDecoder = (init: DecoderInit): DecoderLike => new VideoDecoder(init as VideoDecoderInit) as unknown as DecoderLike;
const defaultChunk = (init: ChunkInit): unknown => new EncodedVideoChunk(init as EncodedVideoChunkInit);

export class DecoderPool {
  readonly #o: PoolOptions;
  readonly #lanes = new Map<string, Lane>();
  readonly #assets = new Map<string, AssetState>();
  readonly #av1Only = new Set<string>();
  readonly #fallbacks: CodecFallback[] = [];
  readonly #abort = new AbortController();
  readonly #now: () => number;
  readonly #idleMs: number;
  readonly #support: IsConfigSupported | undefined;
  #closed = false;

  constructor(o: PoolOptions) {
    this.#o = o;
    this.#now = o.now ?? (() => performance.now());
    this.#idleMs = o.idleMs ?? IDLE_CLOSE_MS;
    this.#support = o.isConfigSupported ?? defaultIsConfigSupported();
  }

  /** The frame of `asset` at source time `num/den` s (see the module's note on ownership). */
  async seek(asset: string, t: { readonly num: number; readonly den: number }, opts: SeekOptions = {}): Promise<FrameAnswer> {
    if (this.#closed) throw finError("INVALID_REQUEST", "the decoder pool is closed");
    const a = this.#asset(asset);
    const seq = ++a.seq;
    const dragging = opts.dragging === true;
    const fast = this.#fast(a, t.num / t.den) && dragging;
    for (let attempt = 0; ; attempt++) {
      const lane = await this.#pick(asset, fast ? ["540", "1080"] : ["1080", "540"]);
      if (seq !== a.seq) return this.#stale(a, "superseded");
      if (!("entry" in lane.state)) {
        const unavailable = lane.state.s === "making";
        return this.#stale(a, unavailable ? "proxyUnavailable" : "error");
      }
      const entry = lane.state.entry;
      const at = entry.frames.frameAt(t.num, t.den);
      const index = at[0]!;
      try {
        const frame = await this.#frame(lane, entry, index, dragging);
        if (seq !== a.seq) {
          frame.close();
          return this.#stale(a, "superseded");
        }
        a.good?.frame.close();
        a.good = { frame, index, tier: lane.tier };
        return { frame, index, tier: lane.tier, stale: false, outOfRange: at[1] === 1 };
      } catch (e) {
        if (e instanceof Superseded) return this.#stale(a, "superseded");
        if (this.#closed) throw e;
        if (e instanceof DecodeFailure && entry.codec === "h264" && !lane.sawOutput && attempt === 0) {
          this.#fallBack(asset, lane.tier, e.configure ? "configure" : "decode");
          continue;
        }
        this.#notice(finError("DECODE_FAILED", `the ${lane.tier} proxy of asset ${asset} did not decode here`, { asset, tier: lane.tier, where: "client", index, reason: e instanceof Error ? e.message : String(e) }));
        return this.#stale(a, "error");
      } finally {
        this.#touch(lane);
      }
    }
  }

  report(): PoolReport {
    const open = [...this.#lanes.values()].filter((l) => l.decoder !== undefined);
    return { codec: this.#o.codec, codecFallback: [...this.#fallbacks], decoders: open.length, ringFrames: open.map((l) => l.ring.size) };
  }

  /** Closes every decoder, ring, fetched proxy and last good frame, and stops watching jobs. */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#abort.abort();
    for (const lane of this.#lanes.values()) this.#drop(lane);
    for (const a of this.#assets.values()) {
      a.good?.frame.close();
      a.good = undefined;
    }
  }

  #asset(asset: string): AssetState {
    let a = this.#assets.get(asset);
    if (a === undefined) this.#assets.set(asset, (a = { seq: 0, last: undefined, good: undefined }));
    return a;
  }

  /** Whether the playhead moves faster than `FAST_DRAG` since the previous seek of the asset (every seek is a sample). */
  #fast(a: AssetState, t: number): boolean {
    const now = this.#now();
    const last = a.last;
    a.last = { t, at: now };
    if (last === undefined) return false;
    const moved = Math.abs(t - last.t);
    const wall = (now - last.at) / 1000;
    return wall <= 0 ? moved > 0 : moved / wall > FAST_DRAG;
  }

  /** The first of `tiers` whose entry is ready, else the first one's lane (making or failed). */
  async #pick(asset: string, tiers: readonly Tier[]): Promise<Lane> {
    const lanes: Lane[] = [];
    for (const tier of tiers) {
      const lane = this.#lane(asset, tier);
      await this.#resolve(lane);
      if (lane.state.s === "ready") return lane;
      lanes.push(lane);
    }
    return lanes.find((l) => l.state.s === "making") ?? lanes[0]!;
  }

  #lane(asset: string, tier: Tier): Lane {
    const id = `${asset}\n${tier}`;
    let lane = this.#lanes.get(id);
    if (lane === undefined) {
      lane = { asset, tier, state: { s: "none" }, decoder: undefined, ring: new FrameRing(RING_MAX), gen: 0, waiters: new Map(), sawOutput: false, idle: undefined };
      this.#lanes.set(id, lane);
    }
    return lane;
  }

  #resolve(lane: Lane): Promise<void> {
    if (lane.state.s === "resolving") return lane.state.p;
    if (lane.state.s !== "none") return Promise.resolve();
    const p = this.#open(lane).catch((e: unknown) => {
      if (this.#closed) return;
      const error = isFinError(e) ? e : finError("INTERNAL", e instanceof Error ? e.message : String(e));
      const failed: LaneState = { s: "failed", error };
      lane.state = failed;
      this.#notice(error);
      // A failure may pass (a lost connection, a fetch refused under load): a later seek asks again.
      setTimeout(() => {
        if (lane.state === failed) lane.state = { s: "none" };
      }, RETRY_MS);
    });
    lane.state = { s: "resolving", p };
    return p;
  }

  /** Asks for the entry and opens it; an H.264 config the browser refuses is asked again as AV1. */
  async #open(lane: Lane): Promise<void> {
    const { asset, tier } = lane;
    for (;;) {
      const codec: ProxyCodec = this.#av1Only.has(asset) ? "av1" : this.#o.codec;
      let r: MediaProxyResult;
      try {
        r = await this.#o.rpc.mediaProxy({ projectId: this.#o.projectId, asset, ...(this.#o.branch === undefined ? {} : { branch: this.#o.branch }), tier, codec, wait: false });
      } catch (e) {
        if (isFinError(e) && e.code === "PROXY_UNAVAILABLE") return this.#making(lane, (e.details as { job?: unknown } | undefined)?.job);
        throw e;
      }
      if (r.state !== "ready") return this.#making(lane, r.job);
      const signal = this.#abort.signal;
      const fetcher = await GopFetcher.open(capBytes(this.#o.caps, { key: r.key, file: PROXY_FILE }), (len) => this.#o.createDemux(len, r.key), signal);
      try {
        const config: VideoDecoderConfig = { codec: fetcher.codec, description: fetcher.description, codedWidth: fetcher.codedWidth, codedHeight: fetcher.codedHeight };
        const entryCodec: ProxyCodec = r.codec === "h264" ? "h264" : "av1";
        if (entryCodec === "h264" && !(await this.#supported(config))) {
          fetcher.free();
          this.#fallBack(asset, tier, "configure");
          continue;
        }
        const frames = this.#o.createSourceFrames(await this.#o.caps.readAll({ key: r.key, file: TABLE_FILE }, signal));
        if (this.#closed) {
          frames.free();
          throw new Superseded("closed");
        }
        lane.state = { s: "ready", entry: { key: r.key, codec: entryCodec, fetcher, frames, config } };
        lane.sawOutput = false;
        return;
      } catch (e) {
        fetcher.free();
        throw e;
      }
    }
  }

  async #supported(config: VideoDecoderConfig): Promise<boolean> {
    if (this.#support === undefined) return true;
    try {
      return (await this.#support(config)).supported === true;
    } catch {
      return false;
    }
  }

  /** The entry is being made: a notice, and the job watched (or a retry later) to ask again. */
  #making(lane: Lane, job: unknown): void {
    lane.state = { s: "making" };
    this.#notice(finError("PROXY_UNAVAILABLE", `the ${lane.tier} proxy of asset ${lane.asset} is being made`, { asset: lane.asset, tier: lane.tier, ...(typeof job === "string" ? { job } : {}) }, "the last good frame stays up until it is ready"));
    const again = (): void => {
      if (this.#closed || lane.state.s !== "making") return;
      lane.state = { s: "none" };
      void this.#resolve(lane).then(() => {
        if (lane.state.s === "ready") this.#o.onEvent?.({ type: "proxyReady", asset: lane.asset, tier: lane.tier });
      });
    };
    if (typeof job !== "string") {
      setTimeout(again, RETRY_MS);
      return;
    }
    void (async () => {
      try {
        for await (const e of this.#o.rpc.jobsWatch({ ids: [job] }, this.#abort.signal)) if (e.job.id === job && ENDED.has(e.job.state)) break;
      } catch {
        // A watch that failed (a lost connection): ask again all the same.
      }
      again();
    })();
  }

  #fallBack(asset: string, tier: Tier, reason: CodecFallback["reason"]): void {
    this.#av1Only.add(asset);
    const fallback: CodecFallback = { asset, tier, from: "h264", reason };
    this.#fallbacks.push(fallback);
    this.#o.onEvent?.({ type: "codecFallback", fallback });
    // Every H.264 lane of the asset goes; each is opened again as AV1 at its next use.
    for (const lane of this.#lanes.values()) {
      if (lane.asset === asset && lane.state.s === "ready" && lane.state.entry.codec === "h264") this.#drop(lane);
    }
  }

  /** The ring's frame `index` (a copy), decoding its GOP first when it is not held. */
  async #frame(lane: Lane, entry: Entry, index: number, latency: boolean): Promise<FrameLike> {
    lane.ring.setPlayhead(index);
    const held = lane.ring.get(index);
    if (held !== undefined) return held.clone();
    const gen = ++lane.gen;
    const { fetcher } = entry;
    const key = fetcher.keyframeAtOrBefore(index);
    const planned = await fetcher.prefetch(index, lane.tier, this.#abort.signal);
    const end = Math.min(index + RING_MAX - 1, Math.max(index, planned), fetcher.samples - 1);
    const samples = await fetcher.samplesFor(key, end, this.#abort.signal);
    if (gen !== lane.gen || lane.state.s !== "ready" || lane.state.entry !== entry) throw new Superseded("a newer seek");
    // The target's GOP is about to be queued: what older seeks queued is cancelled now.
    this.#cancelWaiters(lane);
    const decoder = this.#decoder(lane);
    try {
      if (decoder.state === "configured") decoder.reset();
      decoder.configure({ ...entry.config, optimizeForLatency: latency });
    } catch (e) {
      this.#closeDecoder(lane);
      throw new DecodeFailure(e, true);
    }
    const want = new Promise<FrameLike>((resolve, reject) => {
      const list = lane.waiters.get(index) ?? [];
      list.push({ resolve, reject });
      lane.waiters.set(index, list);
    });
    const makeChunk = this.#o.createChunk ?? defaultChunk;
    try {
      for (const s of samples) decoder.decode(makeChunk({ type: s.key ? "key" : "delta", timestamp: s.index, duration: s.durUs, data: s.data }) as never);
    } catch (e) {
      this.#fail(lane, decoder, e);
    }
    decoder.flush().then(
      () => {
        // Everything queued is out: a target still missing never comes.
        if (gen === lane.gen) this.#rejectWaiters(lane, new DecodeFailure(new Error(`frame ${index} was not output`), false));
      },
      () => {
        // A reset (a newer seek), a close or an error: each settles the waiters itself.
      },
    );
    return want;
  }

  #decoder(lane: Lane): DecoderLike {
    if (lane.decoder !== undefined && lane.decoder.state !== "closed") return lane.decoder;
    const make = this.#o.createDecoder ?? defaultDecoder;
    const decoder: DecoderLike = make({
      output: (frame) => {
        if (lane.decoder !== decoder) {
          frame.close();
          return;
        }
        lane.sawOutput = true;
        const index = frame.timestamp;
        const waiting = lane.waiters.get(index);
        if (waiting !== undefined) {
          lane.waiters.delete(index);
          for (const w of waiting) w.resolve(frame.clone());
        }
        lane.ring.put(index, frame);
      },
      error: (e) => this.#fail(lane, decoder, e),
    });
    lane.decoder = decoder;
    return decoder;
  }

  /** The decoder failed (it closed itself): its waiters fail with it; the ring's frames stay. */
  #fail(lane: Lane, decoder: DecoderLike, e: unknown): void {
    if (lane.decoder !== decoder) return;
    const configure = e instanceof DOMException && e.name === "NotSupportedError";
    this.#closeDecoder(lane);
    this.#rejectWaiters(lane, new DecodeFailure(e, configure));
  }

  #cancelWaiters(lane: Lane): void {
    this.#rejectWaiters(lane, new Superseded("a newer seek"));
  }

  #rejectWaiters(lane: Lane, e: unknown): void {
    const all = [...lane.waiters.values()].flat();
    lane.waiters.clear();
    for (const w of all) w.reject(e);
  }

  #closeDecoder(lane: Lane): void {
    const d = lane.decoder;
    lane.decoder = undefined;
    if (d !== undefined && d.state !== "closed") d.close();
  }

  /** A use: the decoder closes `idleMs` after the last one. */
  #touch(lane: Lane): void {
    if (lane.idle !== undefined) clearTimeout(lane.idle);
    lane.idle = this.#closed
      ? undefined
      : setTimeout(() => {
          lane.idle = undefined;
          this.#cancelWaiters(lane);
          this.#closeDecoder(lane);
          lane.ring.clear();
        }, this.#idleMs);
  }

  /** Closes everything of a lane and forgets its entry (opened again at the next use). */
  #drop(lane: Lane): void {
    if (lane.idle !== undefined) clearTimeout(lane.idle);
    lane.idle = undefined;
    this.#cancelWaiters(lane);
    this.#closeDecoder(lane);
    lane.ring.clear();
    if (lane.state.s === "ready") {
      lane.state.entry.fetcher.free();
      lane.state.entry.frames.free();
    }
    lane.state = { s: "none" };
    lane.gen++;
  }

  #stale(a: AssetState, reason: NonNullable<FrameAnswer["reason"]>): FrameAnswer {
    const g = a.good;
    return { frame: g?.frame ?? null, index: g?.index ?? null, tier: g?.tier ?? null, stale: true, outOfRange: false, reason };
  }

  #notice(notice: FinErrorLike): void {
    this.#o.onEvent?.({ type: "notice", notice });
  }
}
