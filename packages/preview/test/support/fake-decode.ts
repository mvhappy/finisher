/**
 * Fakes for the decoder pool's tests: a WebCodecs `VideoDecoder` whose outputs the test
 * releases, the wasm `ProxyDemux` over a synthetic proxy (fixed-size samples, a keyframe every
 * `gop`), the wasm `SourceFrames` of a 30 fps original, the proxy's bytes through a fake
 * `CapUrls`, and `media.proxy`/`jobs.watch`.
 */
import type { CapTarget } from "../../src/session/cap-urls.ts";
import type { DecodeRpc, DecoderInit, DecoderLike, FrameLike, PoolCaps, SourceFramesLike } from "../../src/decode/pool.ts";
import type { DemuxLike } from "../../src/decode/gop-fetcher.ts";
import type { JobWatchEvent, MediaProxyParams, MediaProxyResult } from "../../src/session/rpc.ts";

export const FPS = 30;
export const SAMPLES = 120;
export const GOP = 15;
export const SAMPLE_BYTES = 1000;
export const MOOV_END = 300_000;
export const FILE_LEN = MOOV_END + SAMPLES * SAMPLE_BYTES;

export class FakeFrame implements FrameLike {
  /** Every frame any fake decoder output, to check that all are closed in the end. */
  static all: FakeFrame[] = [];
  closed = false;
  readonly timestamp: number;
  readonly codec: string;
  constructor(timestamp: number, codec: string) {
    this.timestamp = timestamp;
    this.codec = codec;
    FakeFrame.all.push(this);
  }
  close(): void {
    this.closed = true;
  }
}

/** What every fake decoder did, in order, across decoders (`d<n>:` prefixes). */
export const log: string[] = [];

export class FakeDecoder implements DecoderLike {
  static all: FakeDecoder[] = [];
  /** Outputs wait for `release()` (else each comes a microtask after its `decode`). */
  static hold = false;
  /** Fails a `decode` of a config whose codec starts with this, through the error callback ... */
  static failDecodeOf: string | undefined;
  /** ... once this many frames came out of that decoder. */
  static failAfter = 0;
  /** Decoded frames held back (not output, not in the decode queue) until more input or a flush. */
  static holdBack = 0;
  readonly n: number;
  state: "unconfigured" | "configured" | "closed" = "unconfigured";
  config: VideoDecoderConfig | undefined;
  configs: VideoDecoderConfig[] = [];
  readonly decoded: number[] = [];
  outputs = 0;
  #pending: number[] = [];
  #withheld: number[] = [];
  #flushes: Array<{ resolve(): void; reject(e: unknown): void }> = [];
  readonly init: DecoderInit;
  constructor(init: DecoderInit) {
    this.init = init;
    this.n = FakeDecoder.all.length;
    FakeDecoder.all.push(this);
  }
  get decodeQueueSize(): number {
    return this.#pending.length;
  }
  configure(c: VideoDecoderConfig): void {
    if (this.state === "closed") throw new Error("closed");
    this.state = "configured";
    this.config = c;
    this.configs.push(c);
    log.push(`d${this.n}:configure`);
  }
  decode(chunk: { timestamp: number; type: string }): void {
    if (this.state !== "configured") throw new Error(`decode while ${this.state}`);
    log.push(`d${this.n}:decode ${chunk.timestamp}${chunk.type === "key" ? "k" : ""}`);
    if (FakeDecoder.failDecodeOf !== undefined && this.config?.codec.startsWith(FakeDecoder.failDecodeOf) && this.outputs >= FakeDecoder.failAfter) {
      queueMicrotask(() => this.#fail(new DOMException("bad bitstream", "EncodingError")));
      return;
    }
    this.decoded.push(chunk.timestamp);
    this.#pending.push(chunk.timestamp);
    if (!FakeDecoder.hold) queueMicrotask(() => this.#emit(1, FakeDecoder.holdBack));
  }
  flush(): Promise<void> {
    log.push(`d${this.n}:flush`);
    return new Promise((resolve, reject) => {
      this.#flushes.push({ resolve, reject });
      if (!FakeDecoder.hold) queueMicrotask(() => this.release());
    });
  }
  /** Outputs every decoded chunk as a frame and settles the flushes. */
  release(): void {
    if (this.state !== "configured") return;
    this.#emit(this.#pending.length, 0);
    for (const f of this.#flushes.splice(0)) f.resolve();
  }
  reset(): void {
    if (this.state === "closed") throw new Error("closed");
    log.push(`d${this.n}:reset`);
    this.#pending = [];
    this.#withheld = [];
    for (const f of this.#flushes.splice(0)) f.reject(new DOMException("reset", "AbortError"));
    this.state = "unconfigured";
  }
  close(): void {
    log.push(`d${this.n}:close`);
    for (const f of this.#flushes.splice(0)) f.reject(new DOMException("closed", "AbortError"));
    this.#pending = [];
    this.#withheld = [];
    this.state = "closed";
  }
  /** Decodes `n` queued chunks and outputs all decoded frames but the last `keep`. */
  #emit(n: number, keep: number): void {
    if (this.state !== "configured") return;
    this.#withheld.push(...this.#pending.splice(0, n));
    const out = this.#withheld.splice(0, Math.max(0, this.#withheld.length - keep));
    for (const ts of out) {
      this.outputs++;
      this.init.output(new FakeFrame(ts, this.config!.codec));
    }
  }
  #fail(e: DOMException): void {
    if (this.state === "closed") return;
    for (const f of this.#flushes.splice(0)) f.reject(e);
    this.state = "closed";
    this.init.error(e);
  }
}

/** A proxy of `SAMPLES` samples of `SAMPLE_BYTES`, after a `moov` of `MOOV_END` bytes. */
export class FakeDemux implements DemuxLike {
  static all: FakeDemux[] = [];
  readonly ranges: Array<[number, number]> = [];
  #ready = false;
  #last: { data: Uint8Array; key: boolean; ptsUs: number; durUs: number } | undefined;
  readonly len: number;
  readonly key: string;
  constructor(len: number, key: string) {
    this.len = len;
    this.key = key;
    FakeDemux.all.push(this);
  }
  insert(from: number, bytes: Uint8Array): void {
    this.ranges.push([from, from + bytes.length]);
  }
  covers(from: number, to: number): boolean {
    return this.ranges.some(([a, b]) => a <= from && to <= b);
  }
  open(): Float64Array | undefined {
    if (this.#ready) return undefined;
    // The moov passes the first fetch: a second read finishes it, as a large moov does.
    if (!this.covers(0, 262_144)) return new Float64Array([0, 262_144]);
    if (!this.covers(262_144, MOOV_END)) return new Float64Array([262_144, MOOV_END]);
    this.#ready = true;
    return undefined;
  }
  get codec(): string {
    return this.key.includes("h264") ? "avc1.640028" : "av01.0.08M.08";
  }
  get description(): Uint8Array {
    return new Uint8Array([1, 2, 3]);
  }
  get samples(): number {
    return SAMPLES;
  }
  get codedWidth(): number {
    return 960;
  }
  get codedHeight(): number {
    return 540;
  }
  keyframeAtOrBefore(sample: number): number {
    return sample - (sample % GOP);
  }
  plan(fromSample: number, tier: string): Float64Array {
    const first = this.keyframeAtOrBefore(fromSample);
    const gops = tier === "540" ? 3 : 2;
    const last = Math.min(SAMPLES - 1, first + gops * GOP - 1);
    return new Float64Array([MOOV_END + first * SAMPLE_BYTES, MOOV_END + (last + 1) * SAMPLE_BYTES, first, last]);
  }
  chunk(sample: number, audio: boolean): Float64Array | undefined {
    if (audio) throw new Error("no audio here");
    const from = MOOV_END + sample * SAMPLE_BYTES;
    if (!this.covers(from, from + SAMPLE_BYTES)) return new Float64Array([from, from + SAMPLE_BYTES]);
    this.#last = { data: new Uint8Array(SAMPLE_BYTES), key: sample % GOP === 0, ptsUs: Math.round((sample * 1e6) / FPS), durUs: Math.round(1e6 / FPS) };
    return undefined;
  }
  take(): { data: Uint8Array; key: boolean; ptsUs: number; durUs: number } | undefined {
    const c = this.#last;
    this.#last = undefined;
    return c;
  }
  free(): void {}
}

/** A 30 fps original of `SAMPLES` frames: frame `round(t·30)`, clamped. */
export class FakeFrames implements SourceFramesLike {
  frameAt(num: number, den: number): Float64Array {
    const exact = (num * FPS) / den;
    const i = Math.round(exact);
    const out = exact < 0 || exact >= SAMPLES;
    return new Float64Array([Math.min(SAMPLES - 1, Math.max(0, i)), out ? 1 : 0]);
  }
  free(): void {}
}

/** The proxy's bytes: any range of any entry; `gate` (when set) holds every range read until it resolves. */
export class FakeCaps implements PoolCaps {
  readonly reads: string[] = [];
  gate: ((target: CapTarget, from: number) => Promise<void>) | undefined;
  async readRangeSized(target: CapTarget, from: number, to: number): Promise<{ bytes: Uint8Array; total: number }> {
    this.reads.push(`${"key" in target ? target.key : "?"}:${from}-${to}`);
    await this.gate?.(target, from);
    return { bytes: new Uint8Array(Math.min(to, FILE_LEN) - from), total: FILE_LEN };
  }
  async readRange(target: CapTarget, from: number, to: number): Promise<Uint8Array> {
    return (await this.readRangeSized(target, from, to)).bytes;
  }
  async readAll(target: CapTarget): Promise<Uint8Array> {
    this.reads.push(`${"key" in target ? target.key : "?"}:${"file" in target ? target.file : "?"}`);
    return new Uint8Array([0]);
  }
}

type ProxyAnswer = "ready" | { making: string } | { error: { code: string; message: string; details?: unknown } };

export class FakeDecodeRpc implements DecodeRpc {
  readonly proxyCalls: MediaProxyParams[] = [];
  readonly watchCalls: string[][] = [];
  /** How `media.proxy` answers a tier (default: ready, in the codec asked for, else the server's own). */
  answer: (p: MediaProxyParams) => ProxyAnswer = () => "ready";
  /** The codec of the server's own proxy, the one a request naming no codec gets (`proxyCodec`). */
  serverCodec: "h264" | "av1" = "av1";
  #watchers: Array<{ ids: readonly string[]; push(e: JobWatchEvent): void }> = [];
  async mediaProxy(p: MediaProxyParams): Promise<MediaProxyResult> {
    this.proxyCalls.push(p);
    const a = this.answer(p);
    const codec = p.codec ?? this.serverCodec;
    const tier = p.tier ?? "540";
    const key = `k-${p.asset}-${tier}-${codec}`;
    if (typeof a === "object" && "error" in a) throw a.error;
    if (a === "ready") return { asset: p.asset, tier, codec, key, state: "ready", job: null };
    return { asset: p.asset, tier, codec, key, state: "making", job: a.making };
  }
  jobsWatch(p: { readonly ids?: readonly string[] | undefined }, signal: AbortSignal): AsyncIterable<JobWatchEvent> {
    const ids = p.ids ?? [];
    this.watchCalls.push([...ids]);
    const queue: JobWatchEvent[] = [];
    let wake: (() => void) | undefined;
    this.#watchers.push({ ids, push: (e) => (queue.push(e), wake?.()) });
    return (async function* () {
      while (!signal.aborted) {
        const e = queue.shift();
        if (e !== undefined) {
          yield e;
          continue;
        }
        await new Promise<void>((r) => {
          wake = r;
          signal.addEventListener("abort", () => r(), { once: true });
        });
      }
    })();
  }
  /** A job's state as `jobs.watch` sends it. */
  jobState(id: string, state: string): void {
    for (const w of this.#watchers) if (w.ids.includes(id)) w.push({ type: "state", jobView: { id, state } } as unknown as JobWatchEvent);
  }
}

export function resetFakes(): void {
  FakeDecoder.all = [];
  FakeDecoder.hold = false;
  FakeDecoder.failDecodeOf = undefined;
  FakeDecoder.failAfter = 0;
  FakeDecoder.holdBack = 0;
  FakeFrame.all = [];
  FakeDemux.all = [];
  log.length = 0;
}

/** Settles every pending promise chain the pool started (fetches, decodes, flushes). */
export async function settle(rounds = 20): Promise<void> {
  for (let i = 0; i < rounds; i++) await new Promise<void>((r) => setImmediate(r));
}
