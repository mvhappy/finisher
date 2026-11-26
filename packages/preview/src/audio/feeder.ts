/**
 * The audio feeder (6F Decision 13), in the render worker: it keeps each asset's [`PcmRing`]
 * filled with the source frames the plan's items read over **[playhead − 1 s, playhead + 7 s]**,
 * one ring span per read cursor (an item; cursors whose spans overlap share one), from the
 * asset's source:
 *
 * - an asset with video: its **Opus proxy track** (recipe v2), decoded by `AudioDecoder` and
 *   **trimmed by the track's edit list in our code** ([`OpusProxyReader`]: `priming` decoded
 *   samples dropped, `segment` kept; the `OpusHead` the demuxer gives has pre-skip 0, so the
 *   browser's decoder trims nothing);
 * - an audio-only asset (no proxy exists): its **`pcm48` entry** ([`Pcm48Reader`]: `media.pcm
 *   {wait: false}` until ready, then each 8 MiB chunk through `media.url` and `CapUrls`).
 *
 * A span reaches `margin` (0.75 s) of source beyond each end of what the window plays, for the
 * mixer's pre-roll after a seek (about 500 ms of source) and a stretched item's look-ahead. The
 * mixer reads what the worklet copies out of these rings (`worklet.ts`); a frame they do not hold
 * is an underrun, counted and reported there.
 */
import type { CapTarget } from "../session/cap-urls.ts";
import type { FinErrorLike } from "../session/rpc.ts";
import { type Interval, MAX_SPANS, PcmRing, type PcmSpan, RATE } from "./pcm-ring.ts";
import type { SourceRing } from "./worklet.ts";

/** An asset's canonical 48 kHz PCM, read in pieces. */
export interface SourceReader {
  readonly channels: 1 | 2;
  /** Frames, `-1` until known (a read that comes back short sets it). */
  readonly total: number;
  /** Frames `[from, to)` planar, one array per channel; shorter only at the source's end. */
  read(from: number, to: number, signal: AbortSignal): Promise<Float32Array[]>;
}

/** What the feeder reads of an `AudioPlan` (fin-core's JSON, rationals as `"n/d"` strings). */
export interface AudioPlanLike {
  readonly from: string;
  readonly to: string;
  readonly items: ReadonlyArray<{ readonly item: string; readonly asset: string; readonly from: string; readonly to: string; readonly sourceFrom: string; readonly speed: string }>;
}

/** `PREVIEW_STALLED {what: audio}` and the other notices the feeder raises (never thrown). */
export interface FeederNotice {
  readonly code: string;
  readonly message: string;
  readonly details: Record<string, unknown>;
}

export interface FeederOptions {
  /** The reader of an asset (`sourcesFor`); a rejection leaves the asset out (missing, as natively). */
  readonly open: (asset: string) => Promise<SourceReader>;
  /** A ring's buffers changed: post them to the worklet (`{type: "spans"}`). */
  readonly onSpans?: (asset: string, spans: readonly PcmSpan[]) => void;
  readonly onNotice?: (n: FeederNotice) => void;
  /** Seconds of timeline kept behind and ahead of the playhead (1 and 7). */
  readonly behind?: number;
  readonly ahead?: number;
  /** Seconds of source beyond each end of a cursor's span (0.75). */
  readonly margin?: number;
  /** Frames per source read (0.5 s). */
  readonly block?: number;
}

/** `"n/d"` (or `"n"`) as a number of seconds. */
export function seconds(r: string): number {
  const slash = r.indexOf("/");
  return slash < 0 ? Number(r) : Number(r.slice(0, slash)) / Number(r.slice(slash + 1));
}

interface Cursor extends Interval {
  readonly asset: string;
  readonly item: string;
  /** Seconds of timeline between the playhead and the item's part in the window (for ranking). */
  readonly distance: number;
}

interface Source {
  readonly ring: PcmRing;
  readonly reader: SourceReader;
  wanted: Array<{ span: PcmSpan; want: Interval }>;
}

export class AudioFeeder {
  readonly #o: FeederOptions;
  readonly #behind: number;
  readonly #ahead: number;
  readonly #margin: number;
  readonly #block: number;
  #plan: AudioPlanLike | undefined;
  readonly #sources = new Map<string, Source>();
  #cursors: Cursor[] = [];
  #abort = new AbortController();
  #pumping: Promise<void> | undefined;
  #again = false;
  readonly #crowded = new Set<string>();

  constructor(o: FeederOptions) {
    this.#o = o;
    this.#behind = o.behind ?? 1;
    this.#ahead = o.ahead ?? 7;
    this.#margin = o.margin ?? 0.75;
    this.#block = o.block ?? RATE / 2;
  }

  /** A new plan: opens the assets it has not seen (one ring each) and answers the mixer's sources. */
  async setPlan(plan: AudioPlanLike): Promise<SourceRing[]> {
    this.#plan = plan;
    this.#crowded.clear();
    const assets = [...new Set(plan.items.map((i) => i.asset))];
    await Promise.all(
      assets
        .filter((a) => !this.#sources.has(a))
        .map(async (asset) => {
          try {
            const reader = await this.#o.open(asset);
            const ring = new PcmRing(asset, reader.channels);
            if (reader.total >= 0) ring.setTotal(reader.total);
            this.#sources.set(asset, { ring, reader, wanted: [] });
          } catch (e) {
            const err = e as Partial<FinErrorLike>;
            this.#notice("PREVIEW_STALLED", `asset ${asset} has no audio source here: it is missing from the mix`, { what: "audio", asset, reason: "source", cause: err.code ?? String(e) });
          }
        }),
    );
    return assets.flatMap((asset) => {
      const s = this.#sources.get(asset);
      return s === undefined ? [] : [{ asset, channels: s.ring.channels, spans: s.ring.spans }];
    });
  }

  ring(asset: string): PcmRing | undefined {
    return this.#sources.get(asset)?.ring;
  }

  /** The merged source spans wanted now, by asset and start. */
  cursors(): Array<{ asset: string; lo: number; hi: number }> {
    return this.#cursors.map((c) => ({ asset: c.asset, lo: c.lo, hi: c.hi }));
  }

  /** Moves the window to timeline second `t`: lays the rings' spans out (the filling is `pump`'s). */
  setPlayhead(t: number): void {
    const plan = this.#plan;
    if (plan === undefined) return;
    const w0 = t - this.#behind;
    const w1 = t + this.#ahead;
    const byAsset = new Map<string, Cursor[]>();
    for (const it of plan.items) {
      const s = this.#sources.get(it.asset);
      if (s === undefined) continue;
      const from = seconds(it.from);
      const to = seconds(it.to);
      const a = Math.max(from, w0);
      const b = Math.min(to, w1);
      if (b <= a) continue;
      const speed = seconds(it.speed);
      const src = seconds(it.sourceFrom);
      const reach = this.#margin * Math.max(1, speed);
      const total = s.ring.total;
      let lo = Math.max(0, Math.floor((src + (a - from) * speed - reach) * RATE));
      let hi = Math.ceil((src + (b - from) * speed + reach) * RATE);
      if (total >= 0) {
        hi = Math.min(hi, total);
        lo = Math.min(lo, hi);
      }
      if (hi <= lo) continue;
      const list = byAsset.get(it.asset) ?? [];
      list.push({ asset: it.asset, item: it.item, lo, hi, distance: Math.max(0, a - t, t - b) });
      byAsset.set(it.asset, list);
    }
    const all: Cursor[] = [];
    for (const [asset, list] of byAsset) {
      // The 16 nearest cursors keep a span; a 17th is that item's stall, as in the mixer.
      const kept = [...list].sort((x, y) => x.distance - y.distance).slice(0, MAX_SPANS);
      for (const c of list) {
        if (kept.includes(c) || this.#crowded.has(c.item)) continue;
        this.#crowded.add(c.item);
        this.#notice("PREVIEW_STALLED", `more than ${MAX_SPANS} read cursors on asset ${asset}: item ${c.item} is silent`, { what: "audio", reason: "cursors", asset, item: c.item, millis: 0 });
      }
      const merged = merge(kept);
      all.push(...merged);
      const s = this.#sources.get(asset)!;
      const { spans, changed } = s.ring.layout(merged);
      s.wanted = spans.map((span, i) => ({ span, want: merged[i]! }));
      if (changed) this.#o.onSpans?.(asset, s.ring.spans);
    }
    for (const [asset, s] of this.#sources) {
      if (byAsset.has(asset)) continue;
      s.ring.layout([]);
      s.wanted = [];
    }
    this.#cursors = all.sort((x, y) => (x.asset < y.asset ? -1 : x.asset > y.asset ? 1 : x.lo - y.lo));
  }

  /** Fills every span up to its want; one pump at a time (a call during one runs it again after). */
  pump(): Promise<void> {
    if (this.#pumping !== undefined) {
      this.#again = true;
      return this.#pumping;
    }
    const run = async (): Promise<void> => {
      try {
        do {
          this.#again = false;
          await this.#fill(this.#abort.signal);
        } while (this.#again && !this.#abort.signal.aborted);
      } finally {
        this.#pumping = undefined;
      }
    };
    this.#pumping = run();
    return this.#pumping;
  }

  /** Round-robin over the spans, one block each, nearest the playhead first, until all are full. */
  async #fill(signal: AbortSignal): Promise<void> {
    for (;;) {
      let progressed = false;
      for (const [asset, s] of this.#sources) {
        for (const { span, want } of s.wanted) {
          if (signal.aborted) return;
          // A span holding frames before its want keeps them (the window moved on); one that
          // starts after the want's start, or holds nothing of it, starts again there.
          if ((span.lo > want.lo || span.hi < want.lo) && !(span.lo === want.lo && span.hi === want.lo)) span.reset(want.lo);
          const end = s.reader.total >= 0 ? Math.min(want.hi, s.reader.total) : want.hi;
          const from = span.hi;
          if (from >= end) continue;
          const to = Math.min(end, from + this.#block);
          let planes: Float32Array[];
          try {
            planes = await s.reader.read(from, to, signal);
          } catch (e) {
            if (signal.aborted) return;
            this.#notice("PREVIEW_STALLED", `the audio of asset ${asset} could not be read`, { what: "audio", asset, reason: "read", cause: (e as Partial<FinErrorLike>).code ?? String(e) });
            continue;
          }
          // The writes since the read began may have moved this span: append only where it still ends.
          if (span.hi !== from) continue;
          const n = planes[0]?.length ?? 0;
          span.append(planes, n);
          if (n < to - from && s.ring.total < 0) s.ring.setTotal(from + n);
          else if (s.reader.total >= 0 && s.ring.total !== s.reader.total) s.ring.setTotal(s.reader.total);
          progressed = progressed || n > 0;
        }
      }
      if (!progressed) return;
    }
  }

  #notice(code: string, message: string, details: Record<string, unknown>): void {
    this.#o.onNotice?.({ code, message, details });
  }

  /** Stops filling (reads in flight are aborted). */
  close(): void {
    this.#abort.abort();
    this.#abort = new AbortController();
  }
}

/** Cursors of one asset merged where their spans overlap or touch, by start. */
function merge(list: readonly Cursor[]): Cursor[] {
  const sorted = [...list].sort((a, b) => a.lo - b.lo);
  const out: Cursor[] = [];
  for (const c of sorted) {
    const last = out.at(-1);
    if (last !== undefined && c.lo <= last.hi) out[out.length - 1] = { ...last, hi: Math.max(last.hi, c.hi), distance: Math.min(last.distance, c.distance) };
    else out.push(c);
  }
  return out;
}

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
 * whole through capability URLs and kept planar. Its length is the answer's `result.frames` when
 * the entry was just made; a cache hit gives none, so it is found when a read reaches the short
 * last chunk, or a chunk past it (`NOT_FOUND`).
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
        if ((e as Partial<FinErrorLike>).code === "NOT_FOUND" && i > 0) {
          if (this.#total < 0) this.#total = i * this.#chunkFrames;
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

export interface DecoderInit {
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
  readonly decoder: (init: DecoderInit) => AudioDecoderLike;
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
  /** The Opus track of a video asset's proxy (Task 13's fetcher); `undefined`: `audioSkipped`, no audio. */
  readonly proxyAudio?: (asset: string) => Promise<OpusTrack | undefined>;
  readonly decoding?: OpusDecoding;
  readonly onNotice?: (n: FeederNotice) => void;
  /** Between `media.pcm` asks while the entry is being made (1 s). */
  readonly retryMs?: number;
}

/** The feeder's `open`: the Opus proxy for a video asset, the `pcm48` entry for an audio-only one. */
export function sourcesFor(o: SourcesOptions): (asset: string) => Promise<SourceReader> {
  return async (asset) => {
    const a = o.assets[asset];
    if (a === undefined) throw { code: "ASSET_NOT_FOUND", message: `no asset ${asset}`, details: { asset } };
    const channels: 1 | 2 = a.channels === 1 ? 1 : 2;
    if (a.video) {
      const track = o.proxyAudio === undefined ? undefined : await o.proxyAudio(asset);
      if (track === undefined || o.decoding === undefined) throw { code: "PROXY_UNAVAILABLE", message: `asset ${asset} has no proxy audio here`, details: { asset, reason: o.proxyAudio === undefined ? "noFetcher" : "audioSkipped" } };
      return new OpusProxyReader(track, o.decoding);
    }
    let told = false;
    for (;;) {
      const r = await o.rpc.mediaPcm({ projectId: o.projectId, asset, branch: o.branch, wait: false });
      if (r.state === "ready") return new Pcm48Reader(o.caps, r.key, channels, r.result?.frames ?? -1);
      if (!told) {
        told = true;
        o.onNotice?.({ code: "PREVIEW_STALLED", message: `the audio of asset ${asset} is still being made`, details: { what: "audio", asset, reason: "making", millis: 0, ...(r.job ? { job: r.job } : {}) } });
      }
      await new Promise((done) => setTimeout(done, o.retryMs ?? 1000));
    }
  };
}
