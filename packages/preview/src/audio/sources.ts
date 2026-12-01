/**
 * The feeder's sources (6F Decision 13): an asset's canonical 48 kHz PCM, read in pieces.
 *
 * - an asset with video: its **Opus proxy track** (recipe v2), decoded by `AudioDecoder` and
 *   **trimmed by the track's edit list in our code** ([`OpusProxyReader`]; the `OpusHead` the
 *   demuxer gives has pre-skip 0, so the browser's decoder trims nothing), its packets read from
 *   the proxy's bytes by `fin-wasm`'s demuxer ([`proxyOpusTrack`]);
 * - an audio-only asset (no proxy exists): its **`pcm48` entry** ([`Pcm48Reader`]: `media.pcm
 *   {wait: false}` until ready, then each 8 MiB chunk through `media.url` and `CapUrls`).
 */
import type { CapTarget } from "../session/cap-urls.ts";
import type { FinErrorLike } from "../session/rpc.ts";
import type { FeederNotice, SourceReader } from "./feeder.ts";
import { RATE } from "./pcm-ring.ts";

// ---- Audio-only assets: the `pcm48` entry ----

/** A `pcm48` chunk's bytes (all but the last): `fin-media::jobs::pcm::CHUNK_BYTES`. */
export const PCM48_CHUNK_BYTES = 8 << 20;
/** Decoded chunks kept per reader (planar), least recently used out. */
const KEPT_CHUNKS = 3;

/** `media.pcm`'s answer, as far as the reader uses it. */
export interface PcmAnswerLike {
  readonly key: string;
  readonly state: "ready" | "making";
  readonly job?: string | null;
  readonly result?: { readonly frames: number; readonly layout: string; readonly chunks: number } | undefined;
  /** The entry's length in frames and its chunk count: on every ready answer, a cache hit's too. */
  readonly frames?: number | undefined;
  readonly chunks?: number | undefined;
}

export interface PcmRpc {
  mediaPcm(p: { projectId: string; asset: string; branch?: string; wait?: boolean }): Promise<PcmAnswerLike>;
}

export interface ChunkReads {
  readAll(target: CapTarget, signal?: AbortSignal): Promise<Uint8Array>;
}

export const chunkName = (i: number): string => `chunk-${String(i).padStart(6, "0")}.f32`;

/**
 * An asset's `pcm48` entry: interleaved little-endian `f32` chunks of [`PCM48_CHUNK_BYTES`], read
 * whole through capability URLs and kept planar. Its length is `media.pcm`'s `frames`; from a
 * server that does not say, it is found when a read reaches the short last chunk (or, for a feed
 * of whole chunks, the missing chunk after the last). Below a known length a chunk that is not
 * there (`NOT_FOUND`) is an error, never the end: the feeder reports it
 * (`PREVIEW_STALLED {reason: read}`) and those frames stay missing (underruns), not silence.
 */
export class Pcm48Reader implements SourceReader {
  readonly channels: 1 | 2;
  readonly #caps: ChunkReads;
  readonly #key: string;
  readonly #chunkFrames: number;
  #total: number;
  readonly #kept = new Map<number, Promise<Float32Array[] | null>>();

  constructor(caps: ChunkReads, key: string, channels: 1 | 2, total = -1) {
    this.#caps = caps;
    this.#key = key;
    this.channels = channels;
    this.#chunkFrames = PCM48_CHUNK_BYTES / (4 * channels);
    this.#total = total;
  }

  get total(): number {
    return this.#total;
  }

  /** Chunk `i` planar; `null` past the entry's end. */
  #chunk(i: number, signal: AbortSignal): Promise<Float32Array[] | null> {
    const hit = this.#kept.get(i);
    if (hit !== undefined) {
      this.#kept.delete(i);
      this.#kept.set(i, hit);
      return hit;
    }
    const ch = this.channels;
    const p = this.#caps.readAll({ key: this.#key, file: chunkName(i) }, signal).then(
      (bytes) => {
        const n = Math.floor(bytes.byteLength / (4 * ch));
        // Copied out first: the fetched bytes may not be 4-byte aligned in their buffer.
        const f = new Float32Array(bytes.slice(0, n * 4 * ch).buffer);
        const planes = Array.from({ length: ch }, () => new Float32Array(n));
        for (let k = 0; k < n; k++) for (let c = 0; c < ch; c++) planes[c]![k] = f[k * ch + c]!;
        if (n < this.#chunkFrames && this.#total < 0) this.#total = i * this.#chunkFrames + n;
        return planes;
      },
      (e: unknown) => {
        this.#kept.delete(i);
        // With no known length, a feed whose frames fill its chunks exactly has no short last
        // chunk: the chunk after the last is not there, and that boundary is the end. Only then;
        // a chunk missing below a known length is an error.
        if ((e as Partial<FinErrorLike>).code === "NOT_FOUND" && this.#total < 0 && i > 0) {
          this.#total = i * this.#chunkFrames;
          return null;
        }
        throw e;
      },
    );
    this.#kept.set(i, p);
    while (this.#kept.size > KEPT_CHUNKS) this.#kept.delete(this.#kept.keys().next().value!);
    return p;
  }

  async read(from: number, to: number, signal: AbortSignal): Promise<Float32Array[]> {
    if (this.#total >= 0) to = Math.min(to, this.#total);
    const out = Array.from({ length: this.channels }, () => new Float32Array(Math.max(0, to - from)));
    let p = from;
    while (p < to && (this.#total < 0 || p < this.#total)) {
      const i = Math.floor(p / this.#chunkFrames);
      const planes = await this.#chunk(i, signal);
      if (planes === null) break;
      const first = i * this.#chunkFrames;
      const k = Math.min(to, first + (planes[0]?.length ?? 0)) - p;
      if (k <= 0) break;
      for (let c = 0; c < this.channels; c++) out[c]!.set(planes[c]!.subarray(p - first, p - first + k), p - from);
      p += k;
    }
    return out.map((plane) => plane.subarray(0, p - from));
  }
}

// ---- Assets with video: the Opus proxy track ----

/** The proxy's Opus track as the demuxer gives it (`ProxyDemux.audioTiming`, `audioDescription`, `chunk(i, true)`). */
export interface OpusTrack {
  readonly codec: string;
  /** The `OpusHead` (pre-skip 0: the priming is ours to trim). */
  readonly description: Uint8Array;
  readonly sampleRate: number;
  readonly channels: number;
  /** Decoded samples to drop at the start (the edit list). */
  readonly priming: number;
  /** Samples to present after them: the source's length. */
  readonly segment: number;
  readonly packets: number;
  packet(i: number, signal?: AbortSignal): Promise<{ data: Uint8Array; ptsUs: number; durUs: number }>;
}

/** What the reader uses of an `AudioData`. */
export interface AudioDataLike {
  readonly numberOfFrames: number;
  readonly numberOfChannels: number;
  copyTo(dst: Float32Array, o: { planeIndex: number; format: "f32-planar" }): void;
  close(): void;
}

export interface OpusDecoderInit {
  output(d: AudioDataLike): void;
  error(e: unknown): void;
}

export interface AudioDecoderLike {
  configure(c: { codec: string; sampleRate: number; numberOfChannels: number; description: Uint8Array }): void;
  decode(chunk: never): void;
  flush(): Promise<void>;
  reset(): void;
  close(): void;
}

export interface OpusDecoding {
  /** `(init) => new AudioDecoder(init)` in a browser. */
  readonly decoder: (init: OpusDecoderInit) => AudioDecoderLike;
  /** `(c) => new EncodedAudioChunk(c)` in a browser. */
  readonly chunk: (c: { type: "key"; timestamp: number; duration: number; data: Uint8Array }) => unknown;
}

/** Packets decoded before a read that does not continue the last one (Opus converges in 80 ms). */
const PREROLL_PACKETS = 4;
/** Packets sent to the decoder before waiting for its output (0.5 s at 20 ms). */
const BATCH = 25;

/**
 * The Opus proxy track as source PCM: decoded sample `s + priming` is source sample `s`, and
 * the source has `segment` samples (6C Decision 22; 6F Decision 13). A read that continues the
 * previous one continues the decoder; any other restarts it [`PREROLL_PACKETS`] early.
 */
export class OpusProxyReader implements SourceReader {
  readonly channels: 1 | 2;
  readonly total: number;
  readonly #t: OpusTrack;
  readonly #d: OpusDecoding;
  #dec: AudioDecoderLike | undefined;
  #out: AudioDataLike[] = [];
  #failure: unknown;
  /** Decoded sample index of `#buf`'s first frame, and the decoded frames held (planar). */
  #pos = 0;
  #buf: Float32Array[] = [];
  #next = 0;
  #per = 0;

  constructor(track: OpusTrack, decoding: OpusDecoding) {
    if (track.sampleRate !== RATE || !(track.channels === 1 || track.channels === 2)) throw { code: "CODEC_UNAVAILABLE", message: "the proxy's audio is not 48 kHz mono or stereo Opus", details: { direction: "decode", where: "client", sampleRate: track.sampleRate, channels: track.channels } };
    this.#t = track;
    this.#d = decoding;
    this.channels = track.channels;
    this.total = track.segment;
  }

  #held(): number {
    return this.#buf[0]?.length ?? 0;
  }

  async #restart(at: number, signal: AbortSignal): Promise<void> {
    if (this.#per === 0) this.#per = Math.round(((await this.#t.packet(0, signal)).durUs * RATE) / 1e6) || 960;
    let k = Math.min(this.#t.packets - 1, Math.floor(at / this.#per));
    // Step to the packet holding `at` by its pts (packets may vary in length).
    for (;;) {
      const p = await this.#t.packet(k, signal);
      const s = Math.round((p.ptsUs * RATE) / 1e6);
      if (s > at && k > 0) k--;
      else if (s + Math.round((p.durUs * RATE) / 1e6) <= at && k + 1 < this.#t.packets) k++;
      else break;
    }
    k = Math.max(0, k - PREROLL_PACKETS);
    const first = await this.#t.packet(k, signal);
    this.#dec?.close();
    this.#out = [];
    this.#failure = undefined;
    this.#dec = this.#d.decoder({ output: (d) => this.#out.push(d), error: (e) => (this.#failure = e) });
    this.#dec.configure({ codec: this.#t.codec, sampleRate: this.#t.sampleRate, numberOfChannels: this.#t.channels, description: this.#t.description });
    this.#pos = Math.round((first.ptsUs * RATE) / 1e6);
    this.#buf = Array.from({ length: this.channels }, () => new Float32Array(0));
    this.#next = k;
  }

  /** Decodes packets until decoded sample `end` is held or the track ends. */
  async #decodeTo(end: number, signal: AbortSignal): Promise<void> {
    while (this.#pos + this.#held() < end && this.#next < this.#t.packets) {
      const dec = this.#dec!;
      const stop = Math.min(this.#t.packets, this.#next + BATCH);
      for (; this.#next < stop; this.#next++) {
        const p = await this.#t.packet(this.#next, signal);
        dec.decode(this.#d.chunk({ type: "key", timestamp: p.ptsUs, duration: p.durUs, data: p.data }) as never);
      }
      await dec.flush();
      if (this.#failure !== undefined) throw this.#failure;
      const got = this.#out.splice(0);
      const n = got.reduce((s, d) => s + d.numberOfFrames, 0);
      const held = this.#held();
      const next = this.#buf.map((old) => {
        const b = new Float32Array(held + n);
        b.set(old);
        return b;
      });
      let o = held;
      const tmp = new Float32Array(Math.max(0, ...got.map((d) => d.numberOfFrames)));
      for (const d of got) {
        for (let c = 0; c < this.channels; c++) {
          d.copyTo(tmp, { planeIndex: Math.min(c, d.numberOfChannels - 1), format: "f32-planar" });
          next[c]!.set(tmp.subarray(0, d.numberOfFrames), o);
        }
        o += d.numberOfFrames;
        d.close();
      }
      this.#buf = next;
    }
  }

  async read(from: number, to: number, signal: AbortSignal): Promise<Float32Array[]> {
    const end = Math.min(to, this.total);
    if (end <= from) return Array.from({ length: this.channels }, () => new Float32Array(0));
    const a = from + this.#t.priming;
    const b = end + this.#t.priming;
    const continues = this.#dec !== undefined && a >= this.#pos && a <= this.#pos + this.#held() + this.#per;
    if (!continues) await this.#restart(a, signal);
    await this.#decodeTo(b, signal);
    const off = a - this.#pos;
    const n = Math.max(0, Math.min(b, this.#pos + this.#held()) - a);
    const out = this.#buf.map((p) => p.slice(off, off + n));
    // Keep what follows the read for the next one.
    this.#buf = this.#buf.map((p) => p.subarray(off + n));
    this.#pos = a + n;
    return out;
  }
}

// ---- Routing ----

export interface SourcesOptions {
  readonly rpc: PcmRpc;
  readonly caps: ChunkReads;
  readonly projectId: string;
  readonly branch: string;
  /** Per asset: its canonical channel count and whether it has video (from the snapshot). */
  readonly assets: Readonly<Record<string, { readonly channels: number; readonly video: boolean }>>;
  /**
   * The Opus track of a video asset's proxy (Task 13's fetcher); `undefined`: `audioSkipped`, no
   * audio. It calls `making` (with the job, when the server names one) while no proxy is ready.
   */
  readonly proxyAudio?: (asset: string, making: (job?: string | null) => void) => Promise<OpusTrack | undefined>;
  readonly decoding?: OpusDecoding;
  readonly onNotice?: (n: FeederNotice) => void;
  /** Between `media.pcm` asks while the entry is being made (1 s). */
  readonly retryMs?: number;
}

/**
 * The feeder's `open`: the Opus proxy for a video asset, the `pcm48` entry for an audio-only one.
 * While either is still being made it says so once (`PREVIEW_STALLED {reason: making}`) and calls
 * `making` (the feeder then stops waiting for it).
 */
export function sourcesFor(o: SourcesOptions): (asset: string, signal?: AbortSignal, making?: () => void) => Promise<SourceReader> {
  return async (asset, signal, making) => {
    const a = o.assets[asset];
    if (a === undefined) throw { code: "ASSET_NOT_FOUND", message: `no asset ${asset}`, details: { asset } };
    const channels: 1 | 2 = a.channels === 1 ? 1 : 2;
    let told = false;
    const stillMaking = (job?: string | null): void => {
      if (told) return;
      told = true;
      o.onNotice?.({ code: "PREVIEW_STALLED", message: `the audio of asset ${asset} is still being made`, details: { what: "audio", asset, reason: "making", millis: 0, ...(job ? { job } : {}) } });
      making?.();
    };
    if (a.video) {
      const track = o.proxyAudio === undefined ? undefined : await o.proxyAudio(asset, stillMaking);
      if (track === undefined || o.decoding === undefined) throw { code: "PROXY_UNAVAILABLE", message: `asset ${asset} has no proxy audio here`, details: { asset, reason: o.proxyAudio === undefined ? "noFetcher" : "audioSkipped" } };
      return new OpusProxyReader(track, o.decoding);
    }
    for (;;) {
      // A closed feeder stops asking.
      signal?.throwIfAborted();
      const r = await o.rpc.mediaPcm({ projectId: o.projectId, asset, branch: o.branch, wait: false });
      if (r.state === "ready") return new Pcm48Reader(o.caps, r.key, channels, r.frames ?? r.result?.frames ?? -1);
      stillMaking(r.job);
      await new Promise<void>((done, fail) => {
        const onAbort = (): void => {
          clearTimeout(timer);
          fail(signal?.reason);
        };
        const timer = setTimeout(() => {
          signal?.removeEventListener("abort", onAbort);
          done();
        }, o.retryMs ?? 1000);
        signal?.addEventListener("abort", onAbort, { once: true });
      });
    }
  };
}

// ---- The proxy's Opus track, from its bytes ----

/** What `proxyOpusTrack` uses of `fin-wasm`'s `ProxyDemux` (a `[from, to)` answer: fetch those bytes). */
export interface ProxyDemuxLike {
  open(): ArrayLike<number> | undefined;
  insert(from: number, bytes: Uint8Array): void;
  readonly audioCodec: string | undefined;
  readonly audioDescription: Uint8Array | undefined;
  /** `[sampleRate, channels, priming, segment, packets]`. */
  readonly audioTiming: ArrayLike<number> | undefined;
  chunk(sample: number, audio: boolean): ArrayLike<number> | undefined;
  take(): { readonly data: Uint8Array; readonly ptsUs: number; readonly durUs: number; free?(): void } | undefined;
}

/** Bytes fetched at least this many at a time (one range request covers many packets). */
const READ_AHEAD = 256 * 1024;

/**
 * The Opus track of a proxy of `len` bytes, demuxed by `demux` from ranges `read` fetches
 * (`CapUrls.readRange` of the proxy file); `undefined` for a proxy without audio
 * (`audioSkipped`: the asset is missing from the mix, as natively).
 */
export async function proxyOpusTrack(demux: ProxyDemuxLike, len: number, read: (from: number, to: number, signal?: AbortSignal) => Promise<Uint8Array>): Promise<OpusTrack | undefined> {
  const fill = async (need: ArrayLike<number>, signal?: AbortSignal): Promise<void> => {
    const from = need[0]!;
    const to = Math.min(len, Math.max(need[1]!, from + READ_AHEAD));
    demux.insert(from, await read(from, to, signal));
  };
  for (let need = demux.open(); need !== undefined; need = demux.open()) await fill(need);
  const timing = demux.audioTiming;
  const description = demux.audioDescription;
  if (demux.audioCodec === undefined || timing === undefined || description === undefined) return undefined;
  return {
    codec: demux.audioCodec,
    description,
    sampleRate: timing[0]!,
    channels: timing[1]!,
    priming: timing[2]!,
    segment: timing[3]!,
    packets: timing[4]!,
    async packet(i, signal) {
      for (let need = demux.chunk(i, true); need !== undefined; need = demux.chunk(i, true)) await fill(need, signal);
      const c = demux.take();
      if (c === undefined) throw { code: "MEDIA_CORRUPT", message: `the proxy's audio packet ${i} could not be read`, details: { at: "audio", packet: i } };
      const p = { data: c.data, ptsUs: c.ptsUs, durUs: c.durUs };
      c.free?.();
      return p;
    },
  };
}
