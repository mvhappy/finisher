/**
 * The worklet mixer (6F Decision 14): the import-free worklet `.wasm` (Task 7,
 * `crates/fin-wasm/src/worklet/`) driven one 128-frame quantum at a time: `fin_mix_wants` →
 * a copy of each wanted span from the asset's [`PcmRing`] into its span slot (`fin_mix_window`)
 * → `fin_mix_render`. [`MixerCore`] is that loop over a wasm instance; it runs in the
 * `AudioWorkletGlobalScope` ([`FinMixerProcessor`], registered as `fin-mixer` when this module
 * is loaded by `audioWorklet.addModule`) and, for mix-ahead, in the render worker
 * (`mix-ahead.ts`), the same `.wasm` and the same copies.
 *
 * - **No allocation per quantum**: the wants, the slot and the output regions are arena regions
 *   made at a plan change; JS views of the wasm memory are made again only when it grew
 *   (`arena.rs`: a successful wants, window, render or stats never grows it).
 * - **Underruns are never silent**: a want the ring cannot serve in full is copied as far as it
 *   goes; the mixer reads zeros past it and counts them (`fin_mix_stats`), raising
 *   `PREVIEW_STALLED {what: audio}` (rate-limited to at most one per 100 ms of audio, with
 *   `millis` reporting the stall's cumulative length across quanta, including one closing notice
 *   when the spacing window ends if more underrun frames accumulated), as does a 17th cursor on
 *   one asset (`reason: cursors`, with the item).
 * - **Priming** (a seek, a plan change): the render writes silence and answers 1; the position
 *   does not move, so the clock does not either.
 *
 * Messages to the processor (its port): `init {module}` (a `WebAssembly.Module`, or its bytes:
 * an `AudioWorkletGlobalScope` has no `fetch`), `plan {json, sources: [{asset, channels,
 * spans}]}`, `spans {asset, spans}` (new span buffers of one asset's ring), `source {asset, channels,
 * spans}` (an asset that opened after the plan), `seek {sample}`,
 * `play {out, at}` (mix-ahead: copy from the output span from timeline sample `at`), `mix`
 * (back to mixing here), and `hold` / `run` (#810: a paused player keeps its context running and
 * holds the processor instead: silence, its position and `played` standing still, until `run`). Options: `processorOptions.status` (a `SharedArrayBuffer` of
 * [`STATUS_BYTES`]: the stats, the quanta played and the measured quantum costs) and
 * `processorOptions.capture` (test tooling: every mixed frame appended to a shared buffer);
 * `processorOptions.module` and `.plan` are `init` and `plan` given up front.
 */
import { type RingView, fillWindow, PcmSpan } from "./pcm-ring.ts";

export const QUANTUM = 128;
const INVALID = -2;
const FAILED = -3;
/** The `fin_mix_stats` words, in order. */
export const STATS = ["quanta", "priming", "underrunFrames", "underrunReads", "cursorStalls", "stalledItem", "refusedWindows", "positionLo", "positionHi", "missing", "skippedEffects", "truncatedWants", "nonFinite", "lastPrimed", "words"] as const;
const UNDERRUN_FRAMES = 2;
const CURSOR_STALLS = 4;
const STALLED_ITEM = 5;
/** Stall notices are spaced at least this many frames of audio apart (100 ms). */
export const STALL_SPACING = 4800;

/** The worklet build's exports (`crates/fin-wasm/src/worklet/abi.rs`). */
export interface WorkletExports {
  readonly memory: WebAssembly.Memory;
  fin_arena_alloc(len: number): number;
  fin_arena_reset(): void;
  fin_mix_new(ptr: number, len: number): number;
  fin_mix_source(ptr: number, len: number, layout: number): number;
  fin_mix_wants(out: number, cap: number): number;
  fin_mix_wants_max(): number;
  fin_mix_window(source: number, slot: number, atLo: number, atHi: number, frames: number): number;
  fin_mix_render(outL: number, outR: number, frames: number): number;
  fin_mix_seek(lo: number, hi: number): number;
  fin_mix_stats(out: number): number;
  fin_mix_error(out: number, cap: number): number;
}

/** `PREVIEW_STALLED {what: audio}`: a notice, never thrown. */
export interface StallNotice {
  readonly code: "PREVIEW_STALLED";
  readonly message: string;
  readonly details: { readonly what: "audio"; readonly reason: "underrun" | "cursors"; readonly millis: number; readonly item?: string };
}

/** One source of a plan: an asset and the spans of its ring. */
export interface SourceRing {
  readonly asset: string;
  readonly channels: number;
  readonly spans: readonly PcmSpan[];
}

interface Ring extends RingView {
  spans: readonly PcmSpan[];
}

export function instantiate(module: WebAssembly.Module): WorkletExports {
  return new WebAssembly.Instance(module, {}).exports as unknown as WorkletExports;
}

/** `fin_mix_error`'s text, decoded by hand (a worklet scope has no `TextDecoder`). */
function errorText(x: WorkletExports): string {
  const ptr = x.fin_arena_alloc(512);
  const n = Math.min(512, x.fin_mix_error(ptr, 512));
  const b = new Uint8Array(x.memory.buffer, ptr, n);
  let s = "";
  for (const c of b) s += String.fromCharCode(c);
  return s;
}

function utf8(s: string): Uint8Array {
  // A worklet scope has no `TextEncoder` either: asset ids and plans are JSON text; encode it here.
  const out: number[] = [];
  for (const ch of s) {
    const c = ch.codePointAt(0)!;
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
  }
  return Uint8Array.from(out);
}

/** The first `n` samples of `from` into `to`, by index (no view is made in a quantum). */
function copy(from: Float32Array, to: Float32Array, n: number): void {
  for (let i = 0; i < n; i++) to[i] = from[i]!;
}

/** The wants → window copies → render loop over one worklet instance. */
export class MixerCore {
  readonly x: WorkletExports;
  /** Hears each stall (in the worklet: posted to the render worker). */
  onStall: ((n: StallNotice) => void) | undefined;
  #rings: Ring[] = [];
  #items: string[] = [];
  #cap = 0;
  #wantsPtr = 0;
  #outL = 0;
  #outR = 0;
  #statsPtr = 0;
  #buffer: ArrayBuffer | SharedArrayBuffer | undefined;
  #wants = new Int32Array(0);
  #l = new Float32Array(0);
  #r = new Float32Array(0);
  #stats = new Uint32Array(0);
  #f32 = new Float32Array(0);
  #ids = new Map<string, number>();
  readonly statsCopy = new Uint32Array(STATS.length);
  #loaded = false;
  /** The mixer failed: silence, without calling it (nor formatting its error), until a plan, seek or source. */
  #failed = false;
  #underrun = 0;
  #stallFrames = 0;
  #pendingUnderrun = 0;
  #cursorStalls = 0;
  #sinceStall = STALL_SPACING;

  constructor(x: WorkletExports) {
    this.x = x;
  }

  get loaded(): boolean {
    return this.#loaded;
  }

  #check(r: number, what: string): number {
    if (r < 0) {
      this.#views();
      // A mixer failure carries the mixer's own code (`fin_mix_error`: "<CODE>: <message>").
      const text = r === FAILED ? errorText(this.x) : r === INVALID ? "invalid argument" : "no plan";
      const relayed = r === FAILED ? /^([A-Z][A-Z0-9_]+): /.exec(text)?.[1] : undefined;
      throw { code: relayed ?? (r === INVALID ? "INVALID_ARGUMENT" : "INTERNAL"), message: `${what}: ${text}`, details: { call: what, status: r } };
    }
    return r;
  }

  #bytes(b: Uint8Array): number {
    const ptr = this.x.fin_arena_alloc(b.length);
    new Uint8Array(this.x.memory.buffer, ptr, b.length).set(b);
    return ptr;
  }

  #views(): void {
    const buf = this.x.memory.buffer;
    if (buf === this.#buffer) return;
    this.#buffer = buf;
    this.#wants = new Int32Array(buf, this.#wantsPtr, 5 * this.#cap);
    this.#l = new Float32Array(buf, this.#outL, QUANTUM);
    this.#r = new Float32Array(buf, this.#outR, QUANTUM);
    this.#stats = new Uint32Array(buf, this.#statsPtr, STATS.length);
    this.#f32 = new Float32Array(buf);
  }

  /** A new plan (`AudioPlan` JSON) and its sources; allocates (a plan change). */
  load(planJson: string, sources: readonly SourceRing[]): void {
    const x = this.x;
    this.#loaded = false;
    x.fin_arena_reset();
    const plan = utf8(planJson);
    this.#check(x.fin_mix_new(this.#bytes(plan), plan.length), "fin_mix_new");
    this.#items = ((JSON.parse(planJson) as { items?: { item: string }[] }).items ?? []).map((i) => i.item);
    this.#rings = [];
    this.#ids = new Map();
    for (const s of sources) {
      const a = utf8(s.asset);
      const id = this.#check(x.fin_mix_source(this.#bytes(a), a.length, s.channels), "fin_mix_source");
      // The ring's own list (the feeder's spans change in place on this thread; the worklet's by `spans`).
      this.#rings[id] = { channels: s.channels, spans: s.spans };
      this.#ids.set(s.asset, id);
    }
    this.#cap = Math.max(1, this.#check(x.fin_mix_wants_max(), "fin_mix_wants_max"));
    this.#wantsPtr = x.fin_arena_alloc(this.#cap * 20);
    this.#outL = x.fin_arena_alloc(QUANTUM * 4);
    this.#outR = x.fin_arena_alloc(QUANTUM * 4);
    this.#statsPtr = x.fin_arena_alloc(STATS.length * 4);
    this.#buffer = undefined;
    this.#views();
    this.#underrun = 0;
    this.#stallFrames = 0;
    this.#pendingUnderrun = 0;
    this.#cursorStalls = 0;
    this.#sinceStall = STALL_SPACING;
    this.#failed = false;
    this.#loaded = true;
  }

  /**
   * A source that opened after the plan (an asset whose audio was still being made, or slow to
   * open), its ring already filled around the playhead: registered now, which rebuilds the mixer
   * at its position (allocates, as a plan change does).
   */
  addSource(s: SourceRing): void {
    const x = this.x;
    if (!this.#loaded) return;
    const a = utf8(s.asset);
    const id = this.#check(x.fin_mix_source(this.#bytes(a), a.length, s.channels), "fin_mix_source");
    this.#rings[id] = { channels: s.channels, spans: s.spans };
    this.#ids.set(s.asset, id);
    this.#grow();
    this.#failed = false;
  }

  /** A bigger wants region when the mixer can now want more (a seek or a source changed it). */
  #grow(): void {
    const max = this.#check(this.x.fin_mix_wants_max(), "fin_mix_wants_max");
    if (max > this.#cap) {
      this.#cap = max;
      this.#wantsPtr = this.x.fin_arena_alloc(this.#cap * 20);
      this.#buffer = undefined;
    }
    this.#views();
  }

  /** The spans of `asset`'s ring changed (new buffers). */
  setSpans(asset: string, spans: readonly PcmSpan[]): void {
    const id = this.#ids.get(asset);
    const ring = id === undefined ? undefined : this.#rings[id];
    if (ring !== undefined) ring.spans = spans;
  }

  /** Restarts at timeline sample `sample` (allocates). */
  seek(sample: number): void {
    const x = this.x;
    this.#check(x.fin_mix_seek(sample % 2 ** 32 >>> 0, Math.floor(sample / 2 ** 32)), "fin_mix_seek");
    this.#grow();
    this.#failed = false;
  }

  /**
   * One quantum into `l` and `r` (`frames` ≤ 128 each): `0` mixed, `1` priming (silence
   * written). Frames the rings could not serve are underruns (zeros, counted, a stall raised).
   */
  quantum(l: Float32Array, r: Float32Array, frames = QUANTUM): number {
    if (!this.#loaded || this.#failed) {
      l.fill(0, 0, frames);
      r.fill(0, 0, frames);
      return 1;
    }
    try {
      return this.#quantum(l, r, frames);
    } catch (e) {
      // Reported once by the caller; later quanta are silence until a plan, seek or source.
      this.#failed = true;
      l.fill(0, 0, frames);
      r.fill(0, 0, frames);
      throw e;
    }
  }

  #quantum(l: Float32Array, r: Float32Array, frames: number): number {
    const x = this.x;
    this.#views();
    const n = x.fin_mix_wants(this.#wantsPtr, this.#cap);
    if (n < 0) this.#check(n, "fin_mix_wants");
    const w = this.#wants;
    for (let i = 0; i < n; i++) {
      const count = w[5 * i + 4]!;
      if (count === 0) continue;
      const source = w[5 * i]!;
      const ring = this.#rings[source];
      if (ring === undefined) continue;
      const lo = w[5 * i + 2]!;
      const hi = w[5 * i + 3]!;
      const at = hi * 2 ** 32 + (lo >>> 0);
      const slot = w[5 * i + 1]!;
      const ptr = x.fin_mix_window(source, slot, lo >>> 0, hi, count);
      if (ptr === 0) continue; // refused (a 17th cursor): counted by the mixer
      const base = ptr >>> 2;
      const got = fillWindow(ring, at, count, this.#f32, base);
      if (got < count) {
        // A short prefix: the slot keeps only what was served (planar for `got` frames: the
        // second channel moves down); the rest reads as zeros, counted as an underrun.
        x.fin_mix_window(source, slot, lo >>> 0, hi, got);
        if (ring.channels === 2 && got > 0) this.#f32.copyWithin(base + got, base + count, base + count + got);
      }
    }
    const st = x.fin_mix_render(this.#outL, this.#outR, frames);
    if (st < 0) this.#check(st, "fin_mix_render");
    this.#views();
    copy(this.#l, l, frames);
    copy(this.#r, r, frames);
    this.#watch(frames);
    return st;
  }

  /** The counters (`STATS` order), read now into `statsCopy`. */
  stats(): Uint32Array {
    // A failed mixer is not called at all; the counters stay as they were.
    if (this.#loaded && !this.#failed) {
      this.x.fin_mix_stats(this.#statsPtr);
      this.#views();
      this.statsCopy.set(this.#stats);
    }
    return this.statsCopy;
  }

  #watch(frames: number): void {
    const s = this.stats();
    this.#sinceStall += frames;
    const under = s[UNDERRUN_FRAMES]!;
    const cursors = s[CURSOR_STALLS]!;
    const fresh = under - this.#underrun;
    const crowd = cursors > this.#cursorStalls;
    this.#underrun = under;
    this.#cursorStalls = cursors;
    if (fresh > 0) {
      this.#stallFrames += fresh;
      this.#pendingUnderrun += fresh;
    } else if (this.#pendingUnderrun === 0) {
      this.#stallFrames = 0;
    }
    if ((this.#pendingUnderrun > 0 || crowd) && this.#sinceStall >= STALL_SPACING) {
      this.#sinceStall = 0;
      const item = this.#items[s[STALLED_ITEM]! - 1];
      let details: StallNotice["details"];
      if (crowd) {
        details = { what: "audio", reason: "cursors", millis: frames / 48, ...(item === undefined ? {} : { item }) };
      } else {
        details = { what: "audio", reason: "underrun", millis: this.#stallFrames / 48 };
        this.#pendingUnderrun = 0;
        if (fresh === 0) this.#stallFrames = 0;
      }
      this.onStall?.({ code: "PREVIEW_STALLED", message: crowd ? "more than 16 read cursors on one asset: that item is silent" : "the audio rings ran dry: video waits", details });
    }
  }
}

/** Words of the shared status block: the 15 stats, then `played`, `clock`, `costCount`, then the costs. */
export const STATUS_WORDS = 18;
/** Quantum costs kept (µs, a circle): 10 s of quanta at 48 kHz. */
export const COST_SLOTS = 3750;
export const STATUS_BYTES = (STATUS_WORDS + COST_SLOTS) * 4;
export const PLAYED = 15;
export const CLOCK = 16;
export const COST_COUNT = 17;

/** The processor's capture buffer (test tooling): `[written, capacity]` then L and R planes. */
export function captureView(buf: SharedArrayBuffer): { head: Int32Array; l: Float32Array; r: Float32Array } {
  const head = new Int32Array(buf, 0, 2);
  const cap = (buf.byteLength - 8) / 8;
  return { head, l: new Float32Array(buf, 8, cap), r: new Float32Array(buf, 8 + cap * 4, cap) };
}

export function captureBuffer(frames: number): SharedArrayBuffer {
  const buf = new SharedArrayBuffer(8 + frames * 8);
  new Int32Array(buf, 0, 2)[1] = frames;
  return buf;
}

interface ProcessorScope {
  AudioWorkletProcessor: new (options?: unknown) => { readonly port: MessagePort };
  registerProcessor(name: string, ctor: unknown): void;
  performance?: { now(): number };
}

const scope = globalThis as unknown as Partial<ProcessorScope>;

if (typeof scope.registerProcessor === "function" && scope.AudioWorkletProcessor !== undefined) {
  const Base = scope.AudioWorkletProcessor;
  const clock = scope.performance;

  class FinMixerProcessor extends Base {
    core: MixerCore | undefined;
    sources: SourceRing[] = [];
    status: Int32Array | undefined;
    costs: Float32Array | undefined;
    capture: ReturnType<typeof captureView> | undefined;
    play: { out: PcmSpan; at: number } | undefined;
    l = new Float32Array(QUANTUM);
    r = new Float32Array(QUANTUM);
    pair = new Float32Array(2 * QUANTUM);
    played = 0;
    /** A failing mixer is reported once, not every quantum, until a plan or seek replaces it. */
    failed = false;
    /** `hold` … `run`: silence, nothing mixed or copied, the position held. */
    held = false;

    constructor(options: { processorOptions?: { status?: SharedArrayBuffer; capture?: SharedArrayBuffer; module?: WebAssembly.Module | ArrayBuffer; plan?: Record<string, unknown> } }) {
      super(options);
      const o = options.processorOptions ?? {};
      if (o.status !== undefined) {
        this.status = new Int32Array(o.status, 0, STATUS_WORDS);
        this.costs = new Float32Array(o.status, STATUS_WORDS * 4, COST_SLOTS);
        Atomics.store(this.status, CLOCK, clock === undefined ? 0 : 1);
      }
      if (o.capture !== undefined) this.capture = captureView(o.capture);
      this.port.onmessage = (e: MessageEvent) => this.message(e.data as Record<string, unknown>);
      // The same messages, given up front (an `OfflineAudioContext` delivers port messages only
      // while it renders): `init` then `plan`.
      if (o.module !== undefined) this.message({ type: "init", module: o.module });
      if (o.plan !== undefined) this.message({ ...o.plan, type: "plan" });
    }

    message(m: Record<string, unknown>): void {
      try {
        switch (m.type) {
          case "init": {
            const module = m.module instanceof WebAssembly.Module ? m.module : new WebAssembly.Module(m.module as ArrayBuffer);
            this.core = new MixerCore(instantiate(module));
            this.core.onStall = (n) => this.port.postMessage({ type: "stall", notice: n });
            this.port.postMessage({ type: "ready", clock: clock !== undefined });
            return;
          }
          case "plan": {
            this.failed = false;
            const sources = (m.sources as { asset: string; channels: number; spans: SharedArrayBuffer[] }[]).map((s) => ({ asset: s.asset, channels: s.channels, spans: s.spans.map((b) => new PcmSpan(b)) }));
            this.sources = sources;
            this.core?.load(m.json as string, sources);
            if (typeof m.sample === "number") this.core?.seek(m.sample);
            this.port.postMessage({ type: "loaded" });
            return;
          }
          case "source": {
            const src = { asset: m.asset as string, channels: m.channels as number, spans: (m.spans as SharedArrayBuffer[]).map((b) => new PcmSpan(b)) };
            this.sources.push(src);
            this.failed = false;
            this.core?.addSource(src);
            return;
          }
          case "spans": {
            const spans = (m.spans as SharedArrayBuffer[]).map((b) => new PcmSpan(b));
            const s = this.sources.find((x) => x.asset === m.asset);
            if (s !== undefined) (s as { spans: readonly PcmSpan[] }).spans = spans;
            this.core?.setSpans(m.asset as string, spans);
            return;
          }
          case "seek":
            this.failed = false;
            this.core?.seek(m.sample as number);
            if (this.play !== undefined) this.play.at = m.sample as number;
            return;
          case "play":
            this.play = { out: new PcmSpan(m.out as SharedArrayBuffer), at: m.at as number };
            return;
          case "mix":
            this.play = undefined;
            return;
          case "hold":
            this.held = true;
            return;
          case "run":
            this.held = false;
            return;
        }
      } catch (e) {
        this.port.postMessage({ type: "error", error: e });
      }
    }

    process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
      const out = outputs[0];
      const l = out?.[0];
      const r = out?.[1] ?? l;
      if (l === undefined || r === undefined) return true;
      const n = l.length;
      if (this.held) {
        l.fill(0);
        r.fill(0);
        return true;
      }
      if (this.play !== undefined) {
        this.playAhead(l, r, n);
        return true;
      }
      const core = this.core;
      if (core === undefined) {
        l.fill(0);
        r.fill(0);
        return true;
      }
      const t = clock?.now();
      let st = 1;
      try {
        st = core.quantum(this.l, this.r, n);
      } catch (e) {
        this.l.fill(0);
        this.r.fill(0);
        if (!this.failed) this.port.postMessage({ type: "error", error: e });
        this.failed = true;
      }
      if (t !== undefined && this.status !== undefined && this.costs !== undefined) {
        const k = Atomics.add(this.status, COST_COUNT, 1);
        this.costs[k % COST_SLOTS] = (clock!.now() - t) * 1000;
      }
      copy(this.l, l, n);
      if (r !== l) copy(this.r, r, n);
      if (st === 0) {
        this.played += n;
        this.record(n);
      }
      this.publish(core);
      return true;
    }

    /** Mix-ahead: the render worker mixed already; copy the output span from `play.at`. */
    playAhead(l: Float32Array, r: Float32Array, n: number): void {
      const p = this.play!;
      const got = fillWindow({ channels: 2, spans: [p.out] }, p.at, n, this.pair);
      copy(this.pair, l, n);
      for (let i = 0; i < n; i++) r[i] = this.pair[n + i]!;
      if (got < n) {
        l.fill(0, got);
        r.fill(0, got);
        if (this.status !== undefined) Atomics.add(this.status, UNDERRUN_FRAMES, n - got);
      }
      p.at += n;
      this.played += n;
      copy(l, this.l, n);
      copy(r, this.r, n);
      this.record(n);
      if (this.status !== undefined) {
        Atomics.store(this.status, PLAYED, this.played);
        Atomics.store(this.status, 7, p.at % 2 ** 32 | 0);
        Atomics.store(this.status, 8, Math.floor(p.at / 2 ** 32));
      }
    }

    record(n: number): void {
      const c = this.capture;
      if (c === undefined) return;
      const at = Atomics.load(c.head, 0);
      const k = Math.min(n, c.l.length - at);
      if (k <= 0) return;
      for (let i = 0; i < k; i++) {
        c.l[at + i] = this.l[i]!;
        c.r[at + i] = this.r[i]!;
      }
      Atomics.store(c.head, 0, at + k);
    }

    publish(core: MixerCore): void {
      const st = this.status;
      if (st === undefined) return;
      const s = core.stats();
      for (let i = 0; i < STATS.length; i++) Atomics.store(st, i, s[i]! | 0);
      Atomics.store(st, PLAYED, this.played);
    }
  }

  scope.registerProcessor("fin-mixer", FinMixerProcessor);
}
