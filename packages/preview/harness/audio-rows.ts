// The audio rows' page side (6F Task 14, `specs/audio.spec.ts`): the shipped pieces (`audio/feeder`,
// `audio/pcm-ring`, `audio/worklet`, `audio/mix-ahead`, `session/cap-urls`, `rpc/ws-client`) driven
// in the page, the production worklet module (`audio/worklet.js`) in an `OfflineAudioContext` (it
// renders as fast as it can, so the rows are not real-time; the feeder follows the playhead at
// `suspend` points). Every mixed frame the worklet plays is captured into a shared buffer, the
// reference is the same `.wasm` mixing the whole source directly (A0 holds that equal to the native
// mixer, `crates/fin-wasm/tests/node/a0.mjs`), and the rows compare them sample by sample.
import { AudioFeeder, type AudioPlanLike, type SourceReader, seconds } from "./audio/feeder.ts";
import { type ChunkReads, OpusProxyReader, type OpusTrack, type PcmAnswerLike, Pcm48Reader, proxyOpusTrack, type ProxyDemuxLike, sourcesFor } from "./audio/sources.ts";
import { MixAhead, measureQuanta, QuantumBudget, readCosts } from "./audio/mix-ahead.ts";
import { PcmSpan, RATE } from "./audio/pcm-ring.ts";
import { captureBuffer, captureView, CLOCK, instantiate, MixerCore, PLAYED, QUANTUM, STATS, STATUS_BYTES, STATUS_WORDS, type SourceRing } from "./audio/worklet.ts";
import { connect } from "./rpc/ws-client.ts";
import { CapUrls } from "./session/cap-urls.ts";

declare global {
  interface Window {
    __finMediaPcm?: (p: unknown) => Promise<PcmAnswerLike>;
  }
}

/** Not literals: `dist/`'s, which the type check never sees. */
const WORKLET_MODULE: string = "audio/worklet.js";
const WASM_GLUE: string = "./wasm/fin_wasm.js";

export interface Compared {
  frames: number;
  mismatches: number;
  firstMismatch: number;
  maxAbs: number;
  rms: number;
  refRms: number;
}

export interface Rendered {
  compared: Compared;
  stats: Record<string, number>;
  workletClock: boolean;
  played: number;
}

let wasmModule: Promise<WebAssembly.Module> | undefined;
const workletModule = (): Promise<WebAssembly.Module> => (wasmModule ??= fetch("wasm/fin_wasm_worklet.wasm").then((r) => WebAssembly.compileStreaming(r)));

/** One asset's whole PCM in one span: the direct mix's source. */
export function wholeRing(asset: string, planes: readonly Float32Array[]): SourceRing {
  const n = planes[0]!.length;
  const span = PcmSpan.create(planes.length, Math.max(1, n), n);
  span.reset(0);
  span.append(planes, n);
  return { asset, channels: planes.length, spans: [span] };
}

/** The plan mixed by the `.wasm` on this thread, straight from whole sources: `frames` mixed frames. */
async function directMix(planJson: string, sources: readonly SourceRing[], frames: number): Promise<[Float32Array, Float32Array]> {
  const core = new MixerCore(instantiate(await workletModule()));
  core.load(planJson, sources);
  const l = new Float32Array(frames);
  const r = new Float32Array(frames);
  const ql = new Float32Array(QUANTUM);
  const qr = new Float32Array(QUANTUM);
  let done = 0;
  for (let guard = 0; done < frames && guard < 1e6; guard++) {
    if (core.quantum(ql, qr) !== 0) continue;
    const k = Math.min(QUANTUM, frames - done);
    l.set(ql.subarray(0, k), done);
    r.set(qr.subarray(0, k), done);
    done += k;
  }
  return [l, r];
}

function compare(got: readonly [Float32Array, Float32Array], want: readonly [Float32Array, Float32Array], frames: number): Compared {
  let mismatches = 0;
  let firstMismatch = -1;
  let maxAbs = 0;
  let sum = 0;
  let refSum = 0;
  for (let c = 0; c < 2; c++) {
    for (let i = 0; i < frames; i++) {
      const g = got[c]![i] ?? Number.NaN;
      const w = want[c]![i]!;
      sum += g * g;
      refSum += w * w;
      if (!Object.is(g, w)) {
        mismatches++;
        if (firstMismatch < 0) firstMismatch = i;
        maxAbs = Math.max(maxAbs, Math.abs(g - w));
      }
    }
  }
  return { frames, mismatches, firstMismatch, maxAbs, rms: Math.sqrt(sum / (2 * frames)), refRms: Math.sqrt(refSum / (2 * frames)) };
}

interface Live {
  planJson: string;
  sources: readonly SourceRing[];
  feeder?: AudioFeeder;
  /** Timeline seconds at the context's time 0. */
  start: number;
  frames: number;
  /** Mix-ahead: the render worker's mixer stands in on this thread; the worklet plays its output. */
  ahead?: MixAhead;
}

/** The production worklet in an `OfflineAudioContext`: `frames` mixed frames captured, the feeder following. */
async function renderLive(o: Live): Promise<{ l: Float32Array; r: Float32Array; stats: Record<string, number>; clock: boolean; played: number; status: SharedArrayBuffer }> {
  // Priming quanta play silence and are not captured: render more than is mixed (a deep pre-roll
  // of eight stretched items primes for about 2.6 s, `worklet/mod.rs`).
  const length = o.frames + 4 * RATE;
  const ctx = new OfflineAudioContext(2, length, RATE);
  await ctx.audioWorklet.addModule(WORKLET_MODULE);
  const status = new SharedArrayBuffer(STATUS_BYTES);
  const capture = captureBuffer(o.frames);
  const plan = { json: o.planJson, sources: o.sources.map((s) => ({ asset: s.asset, channels: s.channels, spans: s.spans.map((x) => x.buffer) })) };
  const node = new AudioWorkletNode(ctx, "fin-mixer", {
    numberOfInputs: 0,
    outputChannelCount: [2],
    processorOptions: { status, capture, module: await workletModule(), ...(o.ahead === undefined ? { plan } : {}) },
  });
  const errors: unknown[] = [];
  node.port.onmessage = (e) => {
    if ((e.data as { type: string }).type === "error") errors.push((e.data as { error: unknown }).error);
  };
  node.connect(ctx.destination);
  const head = new Int32Array(status, 0, STATUS_WORDS);
  const startSample = Math.round(o.start * RATE);
  if (o.ahead !== undefined) {
    o.ahead.load(o.planJson, o.sources, startSample);
    o.ahead.pump(startSample, 4096);
    node.port.postMessage({ type: "play", out: o.ahead.out.buffer, at: startSample });
  }
  // The feeder (and mix-ahead) follow the playhead every 50 ms of rendered audio.
  const step = 0.05;
  for (let t = step; t < length / RATE; t += step) {
    void ctx.suspend(Math.round(t * RATE / QUANTUM) * QUANTUM / RATE).then(async () => {
      const played = Atomics.load(head, PLAYED);
      if (o.feeder !== undefined) {
        o.feeder.setPlayhead(o.start + played / RATE);
        await o.feeder.pump();
      }
      o.ahead?.pump(startSample + played, 4096);
      await ctx.resume();
    });
  }
  await ctx.startRendering();
  if (errors.length > 0) throw new Error(`the worklet failed: ${JSON.stringify(errors[0])}`);
  const cap = captureView(capture);
  const n = Atomics.load(cap.head, 0);
  const stats = Object.fromEntries(STATS.map((k, i) => [k, Atomics.load(head, i) >>> 0]));
  return { l: cap.l.slice(0, n), r: cap.r.slice(0, n), stats, clock: Atomics.load(head, CLOCK) === 1, played: Atomics.load(head, PLAYED), status };
}

/** `frames` of a stereo tone: 440 Hz at −6 dBFS left, 1 kHz at −12 dBFS right. */
export function tone(frames: number): [Float32Array, Float32Array] {
  const l = new Float32Array(frames);
  const r = new Float32Array(frames);
  for (let i = 0; i < frames; i++) {
    l[i] = 0.5 * Math.sin((2 * Math.PI * 440 * i) / RATE);
    r[i] = 0.25 * Math.sin((2 * Math.PI * 1000 * i) / RATE);
  }
  return [l, r];
}

class MemoryReader implements SourceReader {
  readonly channels: 1 | 2;
  readonly total: number;
  readonly #planes: readonly Float32Array[];
  constructor(planes: readonly Float32Array[]) {
    this.#planes = planes;
    this.channels = planes.length as 1 | 2;
    this.total = planes[0]!.length;
  }
  async read(from: number, to: number): Promise<Float32Array[]> {
    return this.#planes.map((p) => p.slice(from, Math.min(to, this.total)));
  }
}

const seg = (k: string, to: string) => ({ from: "0", to, [k]: [0, 0], interp: { type: "hold" }, u: [0, 1] });
const plainPlan = (asset: string, seconds: string): AudioPlanLike & Record<string, unknown> => ({
  timeline: "tl1",
  from: "0",
  to: seconds,
  items: [{ item: "c1", track: "t1", asset, from: "0", to: seconds, sourceFrom: "0", speed: "1", gain: [seg("db", seconds)], pan: [seg("pan", seconds)] } as AudioPlanLike["items"][number]],
});

function feederFor(open: (asset: string) => Promise<SourceReader>, onSpans: (asset: string, spans: readonly PcmSpan[]) => void = () => undefined): AudioFeeder {
  return new AudioFeeder({ open, onSpans, onNotice: (n) => console.warn("audio notice", JSON.stringify(n)) });
}

/** `feeder_to_worklet_to_rust`: a generated tone through feeder → shared ring → worklet copy → Rust mixer. */
async function feederToWorklet(): Promise<Rendered & { worklet: boolean }> {
  const frames = 3 * RATE;
  const planes = tone(frames);
  const plan = plainPlan("a1", "3");
  const json = JSON.stringify(plan);
  const feeder = feederFor(async () => new MemoryReader(planes));
  const sources = await feeder.setPlan(plan);
  feeder.setPlayhead(0);
  await feeder.pump();
  const live = await renderLive({ planJson: json, sources, feeder, start: 0, frames });
  feeder.close();
  const want = await directMix(json, [wholeRing("a1", planes)], frames);
  return { worklet: true, compared: compare([live.l, live.r], want, frames), stats: live.stats, workletClock: live.clock, played: live.played };
}

interface Snapshot {
  rev: number;
  generation?: unknown;
  project: { assets: Record<string, { kind?: string; video?: unknown; audio?: { channels?: number }; duration?: string }> };
}

/** `plays_audio_only_timeline`: the timeline's plan from the wasm session, its WAV read as `pcm48` through `media.url`. */
async function audioOnly(o: { ws: string; projectId: string; timeline: string; asset: string; seconds: string }): Promise<Rendered & { reads: number; sourceFrames: number }> {
  const ticket = window.__finTicket;
  const pcm = window.__finMediaPcm;
  if (ticket === undefined || pcm === undefined) throw new Error("the spec exposes __finTicket and __finMediaPcm");
  const client = connect({ url: o.ws, ticket: () => ticket() });
  try {
    const snap = (await client.snapshotGet({ projectId: o.projectId, branch: "main" })) as unknown as Snapshot;
    const glue = (await import(new URL(WASM_GLUE, import.meta.url).href)) as {
      default(o: { module_or_path: URL }): Promise<unknown>;
      Session: { fromSnapshot(p: string, rev: number, g: string | undefined): { audioJson(tl: string, from: string, to: string): string; free(): void } };
    };
    await glue.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
    const session = glue.Session.fromSnapshot(JSON.stringify(snap.project), snap.rev, snap.generation === undefined ? undefined : JSON.stringify(snap.generation));
    const json = session.audioJson(o.timeline, "0", o.seconds);
    session.free();
    const plan = JSON.parse(json) as AudioPlanLike;
    const caps = new CapUrls({ rpc: client, baseUrl: location.origin });
    let reads = 0;
    const counted: ChunkReads = {
      readAll: (t, signal) => {
        reads++;
        return caps.readAll(t, signal);
      },
    };
    const assets = Object.fromEntries(Object.entries(snap.project.assets).map(([id, a]) => [id, { channels: a.audio?.channels ?? 2, video: a.video !== undefined }]));
    const open = sourcesFor({ rpc: { mediaPcm: (p) => pcm(p) }, caps: counted, projectId: o.projectId, branch: "main", assets });
    const feeder = feederFor(open);
    const sources = await feeder.setPlan(plan);
    if (sources.length !== 1) throw new Error(`the plan's sources: ${JSON.stringify(sources.map((s) => s.asset))}`);
    feeder.setPlayhead(0);
    await feeder.pump();
    const frames = Math.round(seconds(o.seconds) * RATE);
    const live = await renderLive({ planJson: json, sources, feeder, start: 0, frames });
    feeder.close();
    // The reference: the whole `pcm48` entry, read again by a reader of its own.
    const reader = (await open(o.asset)) as Pcm48Reader;
    if (reader.total < 0) throw new Error("media.pcm gave no length");
    const whole = await reader.read(0, reader.total, new AbortController().signal);
    const want = await directMix(json, [wholeRing(o.asset, whole)], frames);
    return { compared: compare([live.l, live.r], want, frames), stats: live.stats, workletClock: live.clock, played: live.played, reads, sourceFrames: whole[0]!.length };
  } finally {
    client.close();
  }
}

/** `worklet_a0_equal_native_on_pcm48`: one A0 case, its sources served as `pcm48` chunks; the output posted back. */
async function a0Case(o: { name: string; plan: string; sources: { asset: string; channels: number }[]; frames: number }): Promise<{ stats: Record<string, number>; captured: number }> {
  const plan = JSON.parse(o.plan) as AudioPlanLike;
  const chunks: ChunkReads = {
    readAll: async (t) => {
      const r = await fetch(`a0/${o.name}/${(t as { key: string }).key}/${(t as { file: string }).file}`);
      if (r.status === 404) throw { code: "NOT_FOUND", message: "no such chunk" };
      return new Uint8Array(await r.arrayBuffer());
    },
  };
  const channels = new Map(o.sources.map((s) => [s.asset, s.channels]));
  const feeder = feederFor(async (asset) => new Pcm48Reader(chunks, asset, channels.get(asset) === 1 ? 1 : 2));
  const sources = await feeder.setPlan(plan);
  const start = seconds(plan.from);
  feeder.setPlayhead(start);
  await feeder.pump();
  const live = await renderLive({ planJson: o.plan, sources, feeder, start, frames: o.frames });
  feeder.close();
  const out = new Float32Array(2 * o.frames);
  out.set(live.l.subarray(0, o.frames));
  out.set(live.r.subarray(0, o.frames), o.frames);
  const posted = await fetch(`a0-out/${o.name}`, { method: "POST", body: out });
  if (!posted.ok) throw new Error(`posting ${o.name}: ${posted.status}`);
  return { stats: live.stats, captured: live.l.length };
}

/** BS.1770 loudness (K-weighted, ungated) of stereo planes, in LUFS. */
function loudness(planes: readonly Float32Array[], n: number): number {
  let sum = 0;
  for (const x of planes) {
    const stages = [
      { b: [1.53512485958697, -2.69169618940638, 1.19839281085285], a: [-1.69065929318241, 0.73248077421585] },
      { b: [1, -2, 1], a: [-1.99004745483398, 0.99007225036621] },
    ];
    let y = Float64Array.from(x.subarray(0, n));
    for (const s of stages) {
      const out = new Float64Array(n);
      let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
      for (let i = 0; i < n; i++) {
        const v = s.b[0]! * y[i]! + s.b[1]! * x1 + s.b[2]! * x2 - s.a[0]! * y1 - s.a[1]! * y2;
        x2 = x1;
        x1 = y[i]!;
        y2 = y1;
        y1 = v;
        out[i] = v;
      }
      y = out;
    }
    for (let i = 0; i < n; i++) sum += y[i]! * y[i]!;
  }
  return -0.691 + 10 * Math.log10(sum / n);
}

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  ProxyDemux: new (len: number) => ProxyDemuxLike & { free(): void };
}

/** The lag in `−max..max` at which `got` best matches `want` (normalised cross-correlation of channel 0). */
function bestLag(got: Float32Array, want: Float32Array, max: number): { lag: number; score: number } {
  const n = Math.min(got.length, want.length);
  let best = { lag: 0, score: -Infinity };
  for (let lag = -max; lag <= max; lag++) {
    let dot = 0;
    let gg = 0;
    let ww = 0;
    for (let i = 2 * max; i < n - 2 * max; i += 2) {
      const a = got[i + lag]!;
      const b = want[i]!;
      dot += a * b;
      gg += a * a;
      ww += b * b;
    }
    const score = dot / Math.sqrt(gg * ww);
    if (score > best.score) best = { lag, score };
  }
  return best;
}

/**
 * Decision 25's decoded-Opus row: a real proxy's Opus track (its edit list and `OpusHead` as the
 * server wrote them, demuxed by `fin-wasm` from ranges fetched through `media.url`) decoded by
 * the browser's `AudioDecoder` and trimmed by our code, against the asset's `pcm48`.
 */
async function decodedOpus(o: { ws: string; projectId: string; asset: string; proxyKey: string }): Promise<Record<string, unknown>> {
  if (typeof AudioDecoder === "undefined" || !(await AudioDecoder.isConfigSupported({ codec: "opus", sampleRate: RATE, numberOfChannels: 2 })).supported) return { skipped: "AudioDecoder has no Opus here" };
  const ticket = window.__finTicket;
  const pcm = window.__finMediaPcm;
  if (ticket === undefined || pcm === undefined) throw new Error("the spec exposes __finTicket and __finMediaPcm");
  const client = connect({ url: o.ws, ticket: () => ticket() });
  try {
    const caps = new CapUrls({ rpc: client, baseUrl: location.origin });
    const glue = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
    await glue.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
    const target = { key: o.proxyKey, file: "proxy.mp4" };
    // The proxy's length: one byte's range answer is enough to learn it, but `CapUrls` gives bytes
    // only, so the first read is the whole (small) proxy and later ranges come from it.
    const len = (await caps.readAll(target)).length;
    const demux = new glue.ProxyDemux(len);
    let ranges = 0;
    const track = await proxyOpusTrack(demux, len, (from, to, signal) => {
      ranges++;
      return caps.readRange(target, from, to, signal);
    });
    if (track === undefined) throw new Error("the proxy has no audio track");
    const reader = new OpusProxyReader(track, { decoder: (init) => new AudioDecoder(init as unknown as AudioDecoderInit) as never, chunk: (c) => new EncodedAudioChunk(c) });
    const decoded = await reader.read(0, track.segment, new AbortController().signal);
    demux.free();
    const open = sourcesFor({ rpc: { mediaPcm: (p) => pcm(p) }, caps, projectId: o.projectId, branch: "main", assets: { [o.asset]: { channels: 2, video: false } } });
    const pcm48 = await open(o.asset);
    if (pcm48.total < 0) throw new Error("media.pcm gave no length");
    const ref = await pcm48.read(0, pcm48.total, new AbortController().signal);
    const { lag, score } = bestLag(decoded[0]!, ref[0]!, 960);
    return {
      codec: track.codec,
      priming: track.priming,
      segment: track.segment,
      packets: track.packets,
      ranges,
      decodedFrames: decoded[0]!.length,
      pcm48Frames: ref[0]!.length,
      lag,
      correlation: +score.toFixed(4),
      loudnessPcm48: +loudness(ref, ref[0]!.length).toFixed(3),
      loudnessDecoded: +loudness(decoded, decoded[0]!.length).toFixed(3),
    };
  } finally {
    client.close();
  }
}

/** `quantum_budget_and_mix_ahead_switch`: costs for 0, 1, 4, 8 stretched of 8 items × 4 effects; the path; mix-ahead plays exactly. */
async function budget(o: { chain: string }): Promise<Record<string, unknown>> {
  const chain = (JSON.parse(o.chain) as { plan: AudioPlanLike & { items: Record<string, unknown>[] } }).plan;
  const base = chain.items[0]!;
  const planOf = (stretched: number) => JSON.stringify({ ...chain, items: Array.from({ length: 8 }, (_, i) => ({ ...base, item: `c${i}`, sourceFrom: `${i}/2`, speed: i < stretched ? "3/2" : "1" })) });
  const asset = base.asset as string;
  const src = tone(14 * RATE);
  const whole = [wholeRing(asset, src)];
  const rows: Record<string, unknown>[] = [];
  let worst: QuantumBudget | undefined;
  // Whether the worklet's scope has a clock to time its own quanta (Chromium's has no `performance`).
  const clock = (await renderLive({ planJson: planOf(0), sources: whole, start: 0, frames: QUANTUM })).clock;
  for (const k of [0, 1, 4, 8]) {
    const json = planOf(k);
    const b = new QuantumBudget();
    // 10 s of quanta (the budget's window): in the worklet when it can time them, else here.
    if (clock) readCosts((await renderLive({ planJson: json, sources: whole, start: 0, frames: 10 * RATE })).status, b, 0);
    else measureQuanta(withPlan(new MixerCore(instantiate(await workletModule())), json, whole), (10 * RATE) / QUANTUM, b);
    rows.push({ stretched: k, of: 8, where: clock ? "worklet" : "page (the worklet scope has no clock)", quanta: b.count, p50Us: +b.percentile(0.5).toFixed(1), p99Us: +b.p99().toFixed(1), maxUs: +b.percentile(1).toFixed(1), path: b.path() });
    if (k === 8) worst = b;
  }
  // Mix-ahead on the worst plan: the render worker's loop (here) feeding the worklet's play mode.
  const json = planOf(8);
  const frames = 2 * RATE;
  const ahead = new MixAhead(instantiate(await workletModule()));
  const live = await renderLive({ planJson: json, sources: whole, start: seconds(chain.from), frames, ahead });
  // The same plan mixed in the worklet itself: what the listener hears is the same either path.
  const inWorklet = await renderLive({ planJson: json, sources: whole, start: seconds(chain.from), frames });
  const want = await directMix(json, whole, frames);
  return {
    rows,
    clock,
    p99Us: worst!.p99(),
    budgetUs: worst!.budgetUs,
    audioPath: worst!.path(),
    mixAhead: { vsWorklet: compare([live.l, live.r], [inWorklet.l, inWorklet.r], frames), vsDirect: compare([live.l, live.r], want, frames), underrunFrames: live.stats.underrunFrames, workletUnderrunFrames: inWorklet.stats.underrunFrames },
  };
}

function withPlan(core: MixerCore, json: string, sources: readonly SourceRing[]): MixerCore {
  core.load(json, sources);
  return core;
}

export const audioRows = { feederToWorklet, audioOnly, a0Case, decodedOpus, budget };
export type AudioRows = typeof audioRows;
