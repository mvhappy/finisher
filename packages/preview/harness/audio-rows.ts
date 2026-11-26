// The audio rows' page side (6F Task 14, `specs/audio.spec.ts`): the shipped pieces (`audio/feeder`,
// `audio/pcm-ring`, `audio/worklet`, `audio/mix-ahead`, `session/cap-urls`, `rpc/ws-client`) driven
// in the page, the production worklet module (`audio/worklet.js`) in an `OfflineAudioContext` (it
// renders as fast as it can, so the rows are not real-time; the feeder follows the playhead at
// `suspend` points). Every mixed frame the worklet plays is captured into a shared buffer, the
// reference is the same `.wasm` mixing the whole source directly (A0 holds that equal to the native
// mixer, `crates/fin-wasm/tests/node/a0.mjs`), and the rows compare them sample by sample.
import { AudioFeeder, type AudioPlanLike, type ChunkReads, OpusProxyReader, type OpusTrack, type PcmAnswerLike, Pcm48Reader, type SourceReader, seconds, sourcesFor } from "./audio/feeder.ts";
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
function wholeRing(asset: string, planes: readonly Float32Array[]): SourceRing {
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
function tone(frames: number): [Float32Array, Float32Array] {
  const l = new Float32Array(frames);
  const r = new Float32Array(frames);
  for (let i = 0; i < frames; i++) {
    l[i] = 0.5 * Math.sin((2 * Math.PI * 440 * i) / RATE);
    r[i] = 0.25 * Math.sin((2 * Math.PI * 1000 * i) / RATE);
  }
  return [l, r];
}

/** `frames` of deterministic stereo noise, low-passed twice (one pole each, about 5 kHz) like programme material: Opus keeps no band above 20 kHz. */
function noise(frames: number): [Float32Array, Float32Array] {
  let seed = 12345;
  const next = () => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return seed / 2 ** 31 - 0.5;
  };
  const l = new Float32Array(frames);
  const r = new Float32Array(frames);
  const s = [0, 0, 0, 0];
  for (let i = 0; i < frames; i++) {
    s[0]! += 0.5 * (next() - s[0]!);
    s[1]! += 0.5 * (s[0]! - s[1]!);
    s[2]! += 0.5 * (next() - s[2]!);
    s[3]! += 0.5 * (s[2]! - s[3]!);
    l[i] = 1.5 * s[1]!;
    r[i] = 1.5 * s[3]!;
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
    const whole = await reader.read(0, 24 * 3600 * RATE, new AbortController().signal);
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

/** The `OpusHead` with its pre-skip set to 0, and the pre-skip it had. */
function noPreSkip(head: Uint8Array): { head: Uint8Array; preSkip: number } {
  const h = head.slice();
  const preSkip = h[10]! | (h[11]! << 8);
  h[10] = 0;
  h[11] = 0;
  return { head: h, preSkip };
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

/** Decision 25's decoded-Opus row: a tone encoded by the browser, decoded by the feeder's Opus reader. */
async function decodedOpus(): Promise<Record<string, unknown>> {
  const config = { codec: "opus", sampleRate: RATE, numberOfChannels: 2, bitrate: 192_000 };
  if (typeof AudioEncoder === "undefined" || !(await AudioEncoder.isConfigSupported(config)).supported) return { skipped: "AudioEncoder has no Opus here" };
  if (!(await AudioDecoder.isConfigSupported({ codec: "opus", sampleRate: RATE, numberOfChannels: 2 })).supported) return { skipped: "AudioDecoder has no Opus here" };
  const frames = 3 * RATE;
  // Noise, not a tone: a periodic signal would line up at many lags.
  const planes = noise(frames);
  const chunks: { data: Uint8Array; ptsUs: number; durUs: number }[] = [];
  let description: Uint8Array | undefined;
  const enc = new AudioEncoder({
    output: (c, meta) => {
      const data = new Uint8Array(c.byteLength);
      c.copyTo(data);
      chunks.push({ data, ptsUs: c.timestamp, durUs: c.duration ?? 20_000 });
      if (meta?.decoderConfig?.description !== undefined) description ??= new Uint8Array(meta.decoderConfig.description as ArrayBuffer);
    },
    error: (e) => console.warn(e),
  });
  enc.configure(config);
  const all = new Float32Array(2 * frames);
  all.set(planes[0]);
  all.set(planes[1], frames);
  enc.encode(new AudioData({ format: "f32-planar", sampleRate: RATE, numberOfFrames: frames, numberOfChannels: 2, timestamp: 0, data: all }));
  await enc.flush();
  enc.close();
  // Without an `OpusHead` from the encoder, libopus' encoder delay at 48 kHz (312) is the priming.
  const fromEncoder = description !== undefined && description.length >= 19;
  const { head, preSkip } = fromEncoder ? noPreSkip(description!) : { head: Uint8Array.from([0x4f, 0x70, 0x75, 0x73, 0x48, 0x65, 0x61, 0x64, 1, 2, 0, 0, 0x80, 0xbb, 0, 0, 0, 0, 0]), preSkip: 312 };
  // Packet times from the decoded index (the encoder's timestamps start at the first input sample).
  let at = 0;
  const packets = chunks.map((c) => {
    const p = { ...c, ptsUs: (at * 1e6) / RATE };
    at += Math.round((c.durUs * RATE) / 1e6);
    return p;
  });
  const track: OpusTrack = { codec: "opus", description: head, sampleRate: RATE, channels: 2, priming: preSkip, segment: frames, packets: packets.length, packet: async (i) => packets[i]! };
  const reader = new OpusProxyReader(track, { decoder: (init) => new AudioDecoder(init as unknown as AudioDecoderInit) as never, chunk: (c) => new EncodedAudioChunk(c) });
  const decoded = await reader.read(0, frames, new AbortController().signal);
  // Cross-correlation of the left channels over ±20 ms: the lag where they line up best.
  let best = 0;
  let bestLag = 0;
  const n = Math.min(decoded[0]!.length, frames) - 2000;
  for (let lag = -960; lag <= 960; lag++) {
    let s = 0;
    for (let i = 1000; i < n; i += 4) s += decoded[0]![i + lag]! * planes[0][i]!;
    if (s > best) {
      best = s;
      bestLag = lag;
    }
  }
  return {
    preSkip,
    preSkipFrom: fromEncoder ? "encoder OpusHead" : "assumed (no OpusHead from the encoder)",
    packets: packets.length,
    decodedFrames: decoded[0]!.length,
    sourceFrames: frames,
    lag: bestLag,
    loudnessSource: +loudness(planes, frames).toFixed(3),
    loudnessDecoded: +loudness(decoded, decoded[0]!.length).toFixed(3),
  };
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
  const want = await directMix(json, whole, frames);
  return { rows, clock, p99Us: worst!.p99(), budgetUs: worst!.budgetUs, audioPath: worst!.path(), mixAhead: { compared: compare([live.l, live.r], want, frames), underrunFrames: live.stats.underrunFrames } };
}

function withPlan(core: MixerCore, json: string, sources: readonly SourceRing[]): MixerCore {
  core.load(json, sources);
  return core;
}

export const audioRows = { feederToWorklet, audioOnly, a0Case, decodedOpus, budget };
export type AudioRows = typeof audioRows;
