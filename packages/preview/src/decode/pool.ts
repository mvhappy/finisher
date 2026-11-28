/**
 * The decoder pool (6F Decisions 8–12): WebCodecs `VideoDecoder`s fed whole GOPs fetched through
 * capability URLs, each with its frame ring (`lane.ts`).
 *
 * - **Readers.** A reader is one consumer of an asset's frames: a layer or item (`SeekOptions.reader`,
 *   default the asset). Two clips of one recording at 0 s and 60 s in one frame are two readers
 *   (Decision 14's case): each has its own lane (decoder and ring) per tier, last good frame and
 *   seek sequence, so neither cancels the other. The proxy entry (its bytes and sample table) is
 *   shared per (asset, tier) (`entries.ts`).
 * - **Caps** (judge ruling, 2026-11-26): at most [`MAX_LANES_PER_TIER`] lanes per (asset, tier) and
 *   [`MAX_DECODERS`] in the pool (so at most 64 ring frames), the `540` lanes included. At the pool's
 *   cap the least recently used lane with no request in flight and not used in the current render
 *   tick (`SeekOptions.tick`) is closed first; a reader of a new asset when every lane is in use this
 *   tick is refused (stale, `stalled`). A reader over the per-asset-tier cap shares the lane of its
 *   asset and tier whose playhead is nearest: it gets what that lane reaches without a reset, and
 *   otherwise borrows the lane with one reset when no request is in flight on it and its owner has
 *   not used it this tick (the owner's last good frame stays pinned; the owner's next request takes
 *   the lane back the same way, after a borrower's request in flight). Every same-asset reader thus
 *   gets frames. Either way it raises `PREVIEW_STALLED {what: video, asset, reason: decoders,
 *   millis}` once per episode (until it has a lane of its own again; `millis`: how long it had gone
 *   without a fresh frame). **The player must pass `tick`** once readers can exceed the caps:
 *   without it, a lane counts as unused this tick and may be closed or borrowed.
 * - **Sampling** (Decision 11). The frame of a source time is `frame_at(table.bin, t)` in `fin-wasm`
 *   (`SourceFrames`), the function `fin look` and export use; the proxy's own table is for byte
 *   offsets only, and its decode index is the original frame index (Decision 10). Decoded
 *   `VideoFrame.timestamp`s are that index, not microseconds (`lane.ts`).
 * - **Scrub** (Decision 12): the `1080` proxy, or the `540` one while a drag moves faster than 2 s of
 *   timeline per second of wall time (or `1080` is not ready).
 * - **Codec** (Decision 8). An H.264 entry the browser refuses to configure, or whose first GOP
 *   fails before its first output, is asked for again as AV1 and `codecFallback` is reported; a
 *   refused config otherwise is `CODEC_UNAVAILABLE`, a failed decode `DECODE_FAILED`.
 * - **Lifetime.** A lane closes 5 s after its last use (not while a request runs on it); a reader
 *   left with no lane of its own is forgotten 5 s after its last request. `release(reader)` closes a
 *   reader's lanes and frames now. A frame two readers hold outlives its ring until both let go; a
 *   reader's last frame outlives a closed lane (its decoder is gone, so it stalls nothing).
 *
 * **Frames handed out** are the ring's own, pinned (`frame-ring.ts`): an answer's frame is the
 * reader's last good frame, valid until the reader's next frame is answered, the reader is
 * released or the pool closes; the caller never closes it. Pins count in the ring's bound of 8.
 */
import type { CapTarget } from "../session/cap-urls.ts";
import { type FinErrorLike, finError } from "../session/rpc.ts";
import { defaultIsConfigSupported, type IsConfigSupported, type ProxyCodec } from "../probe.ts";
import { type CodecFallback, type DecodeRpc, type Entry, type PoolCaps, ProxyEntries, type SourceFramesLike } from "./entries.ts";
import type { DemuxLike, Tier } from "./gop-fetcher.ts";
import { type ChunkInit, DecodeFailure, type DecoderInit, type DecoderLike, type FrameLike, Lane, Stalled, Superseded } from "./lane.ts";

export type { CodecFallback, DecodeRpc, PoolCaps, SourceFramesLike } from "./entries.ts";
export { AHEAD, type ChunkInit, type DecoderInit, type DecoderLike, type FrameLike, STALL_FLUSH_MS } from "./lane.ts";
export type { CapTarget };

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
  /** Who reads (a layer or item id, unique in the pool); default the asset. Readers never cancel each other. */
  readonly reader?: string;
  /** The render tick this request belongs to: a lane used in the current tick is never closed for another. */
  readonly tick?: number;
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
  /** `stalled`: the reader shares a lane past the caps and its target is not reachable there now. */
  readonly reason?: "superseded" | "proxyUnavailable" | "error" | "stalled";
}

export interface PoolReport {
  /** The codec of the entries open now (H.264 if any is); the preference while none is open. */
  readonly codec: ProxyCodec;
  readonly codecFallback: readonly CodecFallback[];
  /** Decoders open now. */
  readonly decoders: number;
  /** Frames held by each open decoder's ring (pinned ones included). */
  readonly ringFrames: readonly number[];
  /** Lanes (each one decoder at most). */
  readonly lanes: number;
}

export const IDLE_CLOSE_MS = 5_000;
/** Seconds of timeline per second of wall time above which a drag uses the `540` proxy. */
export const FAST_DRAG = 2;
export const MAX_LANES_PER_TIER = 4;
export const MAX_DECODERS = 8;

interface Reader {
  readonly key: string;
  readonly asset: string;
  readonly own: Map<Tier, Lane>;
  readonly shared: Map<Tier, Lane>;
  seq: number;
  last: { t: number; at: number } | undefined;
  good: { frame: FrameLike; index: number; tier: Tier; lane: Lane } | undefined;
  /** When the current over-cap episode began (its notice is sent once). */
  stalledSince: number | undefined;
  /** When the reader last got a fresh frame. */
  lastFresh: number | undefined;
  idle: ReturnType<typeof setTimeout> | undefined;
  /** Its requests in flight (the idle forgetting waits for none). */
  inFlight: number;
}

const defaultDecoder = (init: DecoderInit): DecoderLike => new VideoDecoder(init as VideoDecoderInit) as unknown as DecoderLike;
const defaultChunk = (init: ChunkInit): unknown => new EncodedVideoChunk(init as EncodedVideoChunkInit);

export class DecoderPool {
  readonly #o: PoolOptions;
  readonly #readers = new Map<string, Reader>();
  readonly #lanes = new Set<Lane>();
  readonly #entries: ProxyEntries;
  readonly #abort = new AbortController();
  readonly #now: () => number;
  readonly #idleMs: number;
  #uses = 0;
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
    if (r.idle !== undefined) clearTimeout(r.idle);
    r.idle = undefined;
    r.inFlight++;
    try {
      const a = await this.#seek(r, asset, t, opts);
      if (!a.stale) r.lastFresh = this.#now();
      return a;
    } finally {
      r.inFlight--;
      // A reader with no lane of its own (only ever shared or refused) is forgotten 5 s after its last request ends.
      if (r.inFlight === 0 && !this.#closed && this.#readers.get(r.key) === r) {
        if (r.idle !== undefined) clearTimeout(r.idle);
        r.idle = setTimeout(() => {
          r.idle = undefined;
          if (this.#readers.get(r.key) === r && r.inFlight === 0 && r.own.size === 0) this.release(r.key);
        }, this.#idleMs);
      }
    }
  }

  async #seek(r: Reader, asset: string, t: { readonly num: number; readonly den: number }, opts: SeekOptions): Promise<FrameAnswer> {
    const seq = ++r.seq;
    const dragging = opts.dragging === true;
    const fast = this.#fast(r, t.num / t.den) && dragging;
    // `attempt` counts retries after a failure (one H.264 fallback, one freed entry); getting a lane
    // again after one went (evicted, released) is not a retry, bounded on its own.
    let attempt = 0;
    for (let lanesLost = 0; lanesLost <= MAX_DECODERS; ) {
      const picked = await this.#pick(r, fast ? ["540", "1080"] : ["1080", "540"]);
      if (this.#closed || seq !== r.seq || this.#readers.get(r.key) !== r) return this.#stale(r, "superseded");
      if (!("entry" in picked)) return this.#stale(r, picked.making ? "proxyUnavailable" : "error");
      const { entry } = picked;
      const at = entry.frames.frameAt(t.num, t.den);
      const index = at[0]!;
      const slot = this.#slot(r, entry, index, opts.tick);
      if (slot === undefined) return this.#stale(r, "stalled");
      const { lane, owner } = slot;
      // An owner waits for a borrower's request in flight: neither cancels the other's (and no new borrow overtakes it).
      if (owner && lane.borrowing !== undefined) {
        lane.ownerWaiting++;
        try {
          while (lane.borrowing !== undefined) await lane.borrowing.catch(() => undefined);
        } finally {
          lane.ownerWaiting--;
        }
      }
      if (this.#closed || seq !== r.seq || this.#readers.get(r.key) !== r) return this.#stale(r, "superseded");
      // Its lane went meanwhile (evicted): ask for a lane again.
      if (!this.#lanes.has(lane)) {
        lanesLost++;
        continue;
      }
      lane.busy++;
      lane.lastUse = ++this.#uses;
      if (opts.tick !== undefined) {
        lane.lastTick = opts.tick;
        if (owner) lane.ownerTick = opts.tick;
      }
      if (lane.idle !== undefined) clearTimeout(lane.idle);
      lane.idle = undefined;
      try {
        const frame = await this.#frameOf(lane, index, dragging, owner, opts.tick);
        if (this.#closed || seq !== r.seq || this.#readers.get(r.key) !== r) {
          lane.release(index, frame);
          return this.#stale(r, "superseded");
        }
        if (r.good !== undefined) r.good.lane.release(r.good.index, r.good.frame);
        r.good = { frame, index, tier: lane.tier, lane };
        return { frame, index, tier: lane.tier, stale: false, outOfRange: at[1] === 1 };
      } catch (e) {
        // The lane went under the request (its owner released, it evicted) while the request is still the reader's newest: ask again.
        if (e instanceof Superseded && !this.#closed && seq === r.seq && this.#readers.get(r.key) === r && !this.#lanes.has(lane)) {
          lanesLost++;
          continue;
        }
        if (e instanceof Superseded || this.#closed) return this.#stale(r, "superseded");
        if (e instanceof Stalled) return this.#stale(r, "stalled");
        // The entry was freed under this request (another reader's H.264 fallback): try again on its successor.
        if (e instanceof DOMException && e.name === "AbortError") {
          if (attempt++ === 0) continue;
          return this.#stale(r, "superseded");
        }
        const failure = e instanceof DecodeFailure ? e : new DecodeFailure(e, false);
        if (entry.codec === "h264" && !lane.sawOutput && attempt === 0) {
          attempt++;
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
    // Lanes kept going away under it (a pool churning past its caps): the last good frame stays.
    return this.#stale(r, "superseded");
  }

  /**
   * A shared lane's frame: what it reaches without a reset; else, when no other request is in
   * flight on it and its owner has not used it in this tick, borrowed with one reset (the owner's
   * last good frame stays pinned; its next request takes the lane back the same way).
   */
  async #frameOf(lane: Lane, index: number, latency: boolean, owner: boolean, tick: number | undefined): Promise<FrameLike> {
    if (owner) return lane.frame(index, latency, "owner");
    try {
      return await lane.frame(index, latency, "attached");
    } catch (e) {
      if (!(e instanceof Stalled) || lane.busy !== 1 || lane.ownerWaiting > 0 || (tick !== undefined && lane.ownerTick === tick)) throw e;
    }
    // The lane may have gone while the attached request settled (its owner released, it evicted).
    if (!this.#lanes.has(lane)) throw new Superseded("the lane was removed");
    const p = lane.frame(index, latency, "borrow");
    lane.borrowing = p;
    try {
      return await p;
    } finally {
      if (lane.borrowing === p) lane.borrowing = undefined;
    }
  }

  /** Closes `reader`'s lanes and its last good frame now (a layer or item gone from the timeline). */
  release(reader: string): void {
    const r = this.#readers.get(reader);
    if (r === undefined) return;
    this.#readers.delete(reader);
    if (r.idle !== undefined) clearTimeout(r.idle);
    for (const lane of [...r.own.values()]) this.#remove(lane);
    for (const lane of r.shared.values()) lane.attached.delete(r.key);
    r.shared.clear();
    // Unpinned in a ring still open (a shared lane), else one hold less (closed by the last holder).
    if (r.good !== undefined) r.good.lane.release(r.good.index, r.good.frame);
    r.good = undefined;
  }

  report(): PoolReport {
    const open = [...this.#lanes].filter((l) => l.decoder !== undefined);
    // The open entries' codec, not the preference: H.264 if any entry is, the preference before any opens.
    const codecs = this.#entries.openCodecs();
    const codec: ProxyCodec = codecs.length === 0 ? this.#o.codec : codecs.includes("h264") ? "h264" : "av1";
    return { codec, codecFallback: [...this.#entries.fallbacks], decoders: open.length, ringFrames: open.map((l) => l.ring.size), lanes: this.#lanes.size };
  }

  /** Closes every decoder, ring, fetched proxy and last good frame, and stops watching jobs. */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#abort.abort();
    const lanes = new Set(this.#lanes);
    for (const r of this.#readers.values()) {
      if (r.idle !== undefined) clearTimeout(r.idle);
      if (r.good !== undefined) lanes.add(r.good.lane); // a removed lane still holding the frame
      r.good = undefined;
    }
    for (const lane of lanes) lane.close();
    this.#lanes.clear();
    this.#readers.clear();
    this.#entries.close();
  }

  #reader(asset: string, reader: string | undefined): Reader {
    const key = reader ?? asset;
    let r = this.#readers.get(key);
    if (r !== undefined && r.asset !== asset) {
      this.release(key); // the id now reads another asset: start over
      r = undefined;
    }
    if (r === undefined) this.#readers.set(key, (r = { key, asset, own: new Map(), shared: new Map(), seq: 0, last: undefined, good: undefined, stalledSince: undefined, lastFresh: undefined, idle: undefined, inFlight: 0 }));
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

  /** The first of `tiers` whose entry is ready. */
  async #pick(r: Reader, tiers: readonly Tier[]): Promise<{ entry: Entry } | { making: boolean }> {
    let making = false;
    for (const tier of tiers) {
      const st = await this.#entries.get(r.asset, tier);
      if (st.s === "ready") return { entry: st.entry };
      making ||= st.s === "making";
    }
    return { making };
  }

  /** The reader's lane on `entry`: its own, a new one within the caps, else the nearest one it may share. */
  #slot(r: Reader, entry: Entry, index: number, tick: number | undefined): { lane: Lane; owner: boolean } | undefined {
    const { tier } = entry;
    const own = r.own.get(tier);
    if (own !== undefined) {
      // Pinned frames the old ring hands back stay their readers' (`Lane.release` closes them).
      if (own.entry !== entry) own.rebase(entry);
      return { lane: own, owner: true };
    }
    const same = [...this.#lanes].filter((l) => l.asset === r.asset && l.tier === tier);
    if (same.length < MAX_LANES_PER_TIER && this.#lanes.size >= MAX_DECODERS) {
      const victim = [...this.#lanes].filter((l) => l.busy === 0 && (tick === undefined || l.lastTick !== tick)).sort((a, b) => a.lastUse - b.lastUse)[0];
      if (victim !== undefined) this.#remove(victim);
    }
    if (same.length < MAX_LANES_PER_TIER && this.#lanes.size < MAX_DECODERS) {
      r.shared.get(tier)?.attached.delete(r.key);
      r.shared.delete(tier);
      r.stalledSince = undefined;
      const lane = new Lane(r.key, entry, { createDecoder: this.#o.createDecoder ?? defaultDecoder, createChunk: this.#o.createChunk ?? defaultChunk, signal: this.#abort.signal });
      this.#lanes.add(lane);
      r.own.set(tier, lane);
      return { lane, owner: true };
    }
    // Over a cap: share the lane of this asset and tier whose playhead is nearest.
    const near = same.filter((l) => l.entry === entry).sort((a, b) => Math.abs(a.playhead - index) - Math.abs(b.playhead - index))[0];
    const now = this.#now();
    if (r.stalledSince === undefined) {
      r.stalledSince = now;
      // `millis`: how long the reader has gone without a fresh frame so far.
      const millis = r.lastFresh === undefined ? 0 : Math.round(now - r.lastFresh);
      const message = near === undefined ? `too many decoders: no lane for a reader of asset ${r.asset} (${tier})` : `too many decoders: a reader of asset ${r.asset} shares another's (${tier})`;
      this.#notice(finError("PREVIEW_STALLED", message, { what: "video", asset: r.asset, reason: "decoders", millis }, "fewer layers at once, or wait for idle ones to close"));
    }
    if (near === undefined) return undefined;
    if (r.shared.get(tier) !== near) {
      r.shared.get(tier)?.attached.delete(r.key);
      r.shared.set(tier, near);
      near.attached.add(r.key);
    }
    return { lane: near, owner: false };
  }

  /** Closes a lane and forgets it; its owner and attached readers lose it. */
  #remove(lane: Lane): void {
    lane.retire(); // frames handed out stay valid, counted, until their readers give them back
    this.#lanes.delete(lane);
    const owner = this.#readers.get(lane.owner);
    if (owner?.own.get(lane.tier) === lane) owner.own.delete(lane.tier);
    for (const key of lane.attached) {
      const a = this.#readers.get(key);
      if (a?.shared.get(lane.tier) === lane) a.shared.delete(lane.tier);
    }
    lane.attached.clear();
  }

  /** A use ended: the lane closes `idleMs` after the last one; a reader left with nothing is forgotten. */
  #touch(lane: Lane): void {
    if (lane.idle !== undefined) clearTimeout(lane.idle);
    lane.idle = undefined;
    if (this.#closed || lane.busy > 0 || !this.#lanes.has(lane)) return;
    lane.idle = setTimeout(() => {
      lane.idle = undefined;
      if (lane.busy > 0) return;
      const readers = [lane.owner, ...lane.attached];
      this.#remove(lane);
      for (const key of readers) {
        const r = this.#readers.get(key);
        // A reader with a request in flight (waiting for another tier's entry) is left to its own idle timer.
        if (r !== undefined && r.inFlight === 0 && r.own.size === 0 && r.shared.size === 0) this.release(key);
      }
    }, this.#idleMs);
  }

  #stale(r: Reader, reason: NonNullable<FrameAnswer["reason"]>): FrameAnswer {
    const g = r.good;
    return { frame: g?.frame ?? null, index: g?.index ?? null, tier: g?.tier ?? null, stale: true, outOfRange: false, reason };
  }

  #notice(notice: FinErrorLike): void {
    this.#o.onEvent?.({ type: "notice", notice });
  }
}
