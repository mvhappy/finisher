/**
 * GOP fetching (6F Decision 9): a proxy held as fetched byte ranges in `fin-wasm`'s
 * `ProxyDemux`, filled through capability URLs. The first fetch is the head of the file (the
 * `moov`, proxies are written `moov` first) and gives the file's length; then whole GOPs are
 * fetched ahead of the playhead as `ProxyDemux.plan` lays them out (2 GOPs on `540`, 1 s on
 * `1080`, adjacent spans coalesced up to 4 MiB). A demux call that needs bytes it does not hold
 * answers the `[from, to)` to fetch; the fetcher fetches it, inserts it and calls again.
 *
 * One fetch of a range runs at a time: a second ask for the same span waits on the first.
 */
import type { CapTarget } from "../session/cap-urls.ts";

/** What the fetcher uses of `fin-wasm`'s `ProxyDemux` binding (`crates/fin-wasm/src/bindings/demux.rs`). */
export interface DemuxLike {
  insert(from: number, bytes: Uint8Array): void;
  covers(from: number, to: number): boolean;
  /** `undefined` once the `moov` is read, else the `[from, to)` to fetch. */
  open(): Float64Array | undefined;
  readonly codec: string;
  readonly description: Uint8Array;
  readonly samples: number;
  readonly codedWidth: number;
  readonly codedHeight: number;
  keyframeAtOrBefore(sample: number): number;
  /** Flat `[from, to, firstSample, lastSample, …]`. */
  plan(fromSample: number, tier: string): Float64Array;
  /** `undefined` when ready (`take()` it), else the `[from, to)` to fetch. */
  chunk(sample: number, audio: boolean): Float64Array | undefined;
  take(): { readonly data: Uint8Array; readonly key: boolean; readonly ptsUs: number; readonly durUs: number } | undefined;
  free(): void;
}

/** The proxy file's bytes (a `CapUrls` bound to one target, `capBytes`). */
export interface ProxyBytes {
  /** Bytes `[from, to)` and the file's whole length (from `Content-Range`). */
  readSized(from: number, to: number, signal?: AbortSignal): Promise<{ bytes: Uint8Array; total: number }>;
  read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array>;
}

/** What `capBytes` needs of `CapUrls`. */
export interface RangeReader {
  readRangeSized(target: CapTarget, from: number, to: number, signal?: AbortSignal): Promise<{ bytes: Uint8Array; total: number }>;
  readRange(target: CapTarget, from: number, to: number, signal?: AbortSignal): Promise<Uint8Array>;
}

export function capBytes(caps: RangeReader, target: CapTarget): ProxyBytes {
  return {
    readSized: (from, to, signal) => caps.readRangeSized(target, from, to, signal),
    read: (from, to, signal) => caps.readRange(target, from, to, signal),
  };
}

/** One encoded video sample, by its decode-order index (= the original frame it shows). */
export interface EncodedSample {
  readonly index: number;
  readonly data: Uint8Array;
  readonly key: boolean;
  readonly ptsUs: number;
  readonly durUs: number;
}

export type Tier = "540" | "1080";

/** The proxy's head: as `fin-wasm`'s `FIRST_FETCH` (the whole `moov` of a proxy in one fetch). */
export const FIRST_FETCH = 256 << 10;

/** A demux that asks for more than this many fetches for one answer is broken, not slow. */
const MAX_NEEDS = 10_000;

export class GopFetcher {
  readonly #demux: DemuxLike;
  readonly #bytes: ProxyBytes;
  readonly #inflight = new Map<string, Promise<void>>();
  #freed = false;

  private constructor(demux: DemuxLike, bytes: ProxyBytes) {
    this.#demux = demux;
    this.#bytes = bytes;
  }

  /** Reads the head (its length with it) and the `moov`. */
  static async open(bytes: ProxyBytes, makeDemux: (len: number) => DemuxLike, signal?: AbortSignal): Promise<GopFetcher> {
    const head = await bytes.readSized(0, FIRST_FETCH, signal);
    const demux = makeDemux(head.total);
    const f = new GopFetcher(demux, bytes);
    try {
      demux.insert(0, head.bytes);
      await f.#until(() => demux.open(), signal);
      return f;
    } catch (e) {
      f.free();
      throw e;
    }
  }

  get codec(): string {
    return this.#demux.codec;
  }
  get description(): Uint8Array {
    return this.#demux.description;
  }
  get samples(): number {
    return this.#demux.samples;
  }
  get codedWidth(): number {
    return this.#demux.codedWidth;
  }
  get codedHeight(): number {
    return this.#demux.codedHeight;
  }

  keyframeAtOrBefore(sample: number): number {
    return this.#demux.keyframeAtOrBefore(sample);
  }

  /**
   * Fetches the whole GOPs `tier` plans from `fromSample` (those not held yet, concurrently)
   * and answers the last sample they hold (`fromSample - 1` past the end).
   */
  async prefetch(fromSample: number, tier: Tier, signal?: AbortSignal): Promise<number> {
    const flat = this.#demux.plan(fromSample, tier);
    let last = fromSample - 1;
    const fetches: Promise<void>[] = [];
    for (let i = 0; i + 3 < flat.length; i += 4) {
      const [from, to, , lastSample] = [flat[i]!, flat[i + 1]!, flat[i + 2]!, flat[i + 3]!];
      last = Math.max(last, lastSample);
      if (!this.#demux.covers(from, to)) fetches.push(this.#fetch(from, to, signal));
    }
    await Promise.all(fetches);
    return last;
  }

  /** Video samples `from..=to` in decode order, fetching what is missing. */
  async samplesFor(from: number, to: number, signal?: AbortSignal): Promise<EncodedSample[]> {
    const out: EncodedSample[] = [];
    for (let index = from; index <= to; index++) {
      // `chunk` and `take` run together, with no await between: readers share the demux.
      let c: ReturnType<DemuxLike["take"]>;
      await this.#until(() => {
        const need = this.#demux.chunk(index, false);
        if (need === undefined) c = this.#demux.take();
        return need;
      }, signal);
      if (c === undefined) throw new Error(`the demux answered sample ${index} ready but gave no chunk`);
      out.push({ index, data: c.data, key: c.key, ptsUs: c.ptsUs, durUs: c.durUs });
      // The binding's chunk is a wasm object: its memory goes back now, not at a finalizer.
      (c as { free?: () => void }).free?.();
    }
    return out;
  }

  /** Frees the wasm demux (its held bytes). */
  free(): void {
    if (this.#freed) return;
    this.#freed = true;
    this.#demux.free();
  }

  /** Calls `step` until it needs nothing, fetching each range it asks for. */
  async #until(step: () => Float64Array | undefined, signal?: AbortSignal): Promise<void> {
    for (let n = 0; ; n++) {
      if (this.#freed) throw new DOMException("the proxy was closed", "AbortError");
      const need = step();
      if (need === undefined) return;
      if (n >= MAX_NEEDS) throw new Error("the demux keeps asking for bytes");
      await this.#fetch(need[0]!, need[1]!, signal);
    }
  }

  #fetch(from: number, to: number, signal?: AbortSignal): Promise<void> {
    const id = `${from}-${to}`;
    const running = this.#inflight.get(id);
    if (running !== undefined) return running;
    const p = this.#bytes.read(from, to, signal).then(
      (bytes) => {
        this.#inflight.delete(id);
        if (!this.#freed) this.#demux.insert(from, bytes);
      },
      (e: unknown) => {
        this.#inflight.delete(id);
        throw e;
      },
    );
    this.#inflight.set(id, p);
    return p;
  }
}
