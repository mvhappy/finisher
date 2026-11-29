// The harness page's script (6F Task 20): a small API on `window.__harness` that the Playwright
// specs call through `page.evaluate`, and nothing else. It is test tooling and never shipped.
// Later tasks add their own namespaces beside the smoke ones, each in its own module loaded on its
// first call (so a page that never calls one fetches nothing of it). No static imports: every URL
// here is relative to the document (6F Decision 30).
import type { AudioRows } from "./audio-rows.ts";
import type { BudgetRows } from "./budget-rows.ts";
import type { ClockRows } from "./clock-rows.ts";
import type { ClientPath } from "./client-path.ts";
import type { DecodeRows } from "./decode-rows.ts";
import type { H264Rows } from "./h264-rows.ts";
import type { IngestRows } from "./ingest-rows.ts";
import type { LottieRows } from "./lottie-rows.ts";
import type { T2Rows } from "./t2-rows.ts";
import type { PlayerRows } from "./player-rows.ts";
import type { ParityRows } from "./parity-rows.ts";
import type { SamplingRows } from "./sampling-rows.ts";

/** WebGPU as far as the smoke rows use it (no `@webgpu/types` dependency). */
interface GpuAdapterInfo {
  vendor: string;
  architecture: string;
  device: string;
  description: string;
  isFallbackAdapter?: boolean;
}
interface GpuBuffer {
  mapAsync(mode: number): Promise<void>;
  getMappedRange(): ArrayBuffer;
  unmap(): void;
  destroy(): void;
}
interface GpuDevice {
  createBuffer(descriptor: { size: number; usage: number }): GpuBuffer;
  queue: { writeBuffer(buffer: GpuBuffer, offset: number, data: Uint32Array): void };
  destroy(): void;
}
interface GpuAdapter {
  info?: GpuAdapterInfo;
  isFallbackAdapter?: boolean;
  features: Iterable<string>;
  requestDevice(): Promise<GpuDevice>;
}

export interface IsolationReport {
  origin: string;
  secureContext: boolean;
  crossOriginIsolated: boolean;
  sharedArrayBuffer: boolean;
  sharedMemory: boolean;
}

export interface SmokeReport {
  worker: { ok: boolean; error?: string; memoryBytes: number };
  worklet: { ok: boolean; error?: string; exports: string[]; imports: number };
  /** The URL paths the page, its worker and its worklet fetched (resource timing). */
  resources: string[];
}

export interface WebGpuReport {
  available: boolean;
  reason?: string;
  adapter?: { vendor: string; architecture: string; device: string; description: string; isFallbackAdapter: boolean };
  features: string[];
  roundTrip: boolean;
}

export interface Av1Report {
  codec: string;
  encoderSupported: boolean;
  decoderSupported: boolean;
  width: number;
  height: number;
  frames: number;
  chunks: number;
  decoded: { index: number; width: number; height: number; rgb: [number, number, number]; expected: [number, number, number] }[];
}

export interface WorkletReport {
  rendered: boolean;
  quanta: number;
  samples: number[];
  expected: number[];
}

export interface Harness {
  isolation(): IsolationReport;
  smokeModules(): Promise<SmokeReport>;
  webgpu(): Promise<WebGpuReport>;
  av1Decode(): Promise<Av1Report>;
  audioWorklet(): Promise<WorkletReport>;
  /** `isConfigSupported` answers, recorded as hints and never asserted. */
  codecHints(): Promise<Record<string, boolean | string>>;
  /** The client-path run's page side (#317, arch D49): `client-path.ts`. */
  clientPath: ClientPath;
  /** The decode rows' page side (6F Task 13): `decode-rows.ts`. */
  decode: DecodeRows;
  /** 6F Task 14's audio rows: `audio-rows.ts`. */
  audio: AudioRows;
  /** 6F Task 16's player rows: `player-rows.ts`. */
  player: PlayerRows;
  /** 6F Task 17's Lottie worker rows: `lottie-rows.ts`. */
  lottie: LottieRows;
  /** 6F Task 18's T2 rows: `t2-rows.ts`. */
  t2: T2Rows;
  /** 6F Task 22's latency and budget rows: `budget-rows.ts`. */
  budgets: BudgetRows;
  /** 6F Task 9's ingest rows: `ingest-rows.ts`. */
  ingest: IngestRows;
  /** 6F Task 21's T1 and T0 parity rows: `parity-rows.ts`. */
  parity: ParityRows;
  /** 6F Task 21's sampling-rule rows: `sampling-rows.ts`. */
  sampling: SamplingRows;
  /** 6F Tasks 24–25's H.264 decode host row: `h264-rows.ts`. */
  h264: H264Rows;
  /** 6F Task 25's audio clock host row: `clock-rows.ts`. */
  clock: ClockRows;
}

declare global {
  interface Window {
    __harness: Harness;
  }
}

const SAMPLE_RATE = 48_000;
const QUANTUM = 128;
const WORKLET_WASM_URL = "wasm/fin_wasm_worklet.wasm";

const pathsOf = (entries: readonly PerformanceEntry[]): string[] => entries.map((e) => new URL(e.name).pathname);

function isolation(): IsolationReport {
  let sharedMemory = false;
  try {
    sharedMemory = new WebAssembly.Memory({ initial: 1, maximum: 1, shared: true }).buffer instanceof SharedArrayBuffer;
  } catch {
    // Without isolation the shared memory is refused.
  }
  return {
    origin: location.origin,
    secureContext: window.isSecureContext,
    crossOriginIsolated: window.crossOriginIsolated,
    sharedArrayBuffer: typeof SharedArrayBuffer === "function",
    sharedMemory,
  };
}

/** The worklet wasm's bytes: an AudioWorkletGlobalScope has no `fetch`, so the page fetches them. */
async function workletWasm(): Promise<ArrayBuffer> {
  const res = await fetch(WORKLET_WASM_URL);
  if (!res.ok) throw new Error(`${WORKLET_WASM_URL}: HTTP ${res.status}`);
  return res.arrayBuffer();
}

async function smokeModules(): Promise<SmokeReport> {
  // Both loads use URLs relative to the document, as the production modules will (Decision 30).
  const worker = new Worker("smoke/worker.js", { type: "module" });
  const workerDone = new Promise<{ ok: boolean; error?: string; memoryBytes: number; resources: string[] }>((resolve, reject) => {
    worker.onmessage = (e) => resolve(e.data);
    worker.onerror = (e) => reject(new Error(`worker: ${e.message}`));
  });
  const ctx = new OfflineAudioContext(1, QUANTUM, SAMPLE_RATE);
  await ctx.audioWorklet.addModule("smoke/worklet.js");
  const node = new AudioWorkletNode(ctx, "fin-smoke", { numberOfInputs: 0, outputChannelCount: [1], processorOptions: { wasm: await workletWasm() } });
  const worklet = new Promise<SmokeReport["worklet"]>((resolve) => {
    node.port.onmessage = (e) => resolve(e.data);
  });
  node.connect(ctx.destination);
  void ctx.startRendering();
  const [w, wl] = await Promise.all([workerDone, worklet]);
  worker.terminate();
  const resources = [...new Set([...pathsOf(performance.getEntriesByType("resource")), ...w.resources])].sort();
  return { worker: { ok: w.ok, ...(w.error === undefined ? {} : { error: w.error }), memoryBytes: w.memoryBytes }, worklet: wl, resources };
}

async function webgpu(): Promise<WebGpuReport> {
  const none = (reason: string): WebGpuReport => ({ available: false, reason, features: [], roundTrip: false });
  const gpu = (navigator as unknown as { gpu?: { requestAdapter(): Promise<GpuAdapter | null> } }).gpu;
  if (gpu === undefined) return none("navigator.gpu is undefined");
  const adapter = await gpu.requestAdapter();
  if (adapter === null) return none("requestAdapter() returned null");
  const info = adapter.info;
  const device = await adapter.requestDevice();
  // One buffer written and read back: the device really works, not only the adapter.
  const usage = { MAP_READ: 1, COPY_DST: 8 };
  const buffer = device.createBuffer({ size: 16, usage: usage.MAP_READ | usage.COPY_DST });
  device.queue.writeBuffer(buffer, 0, new Uint32Array([1, 2, 3, 4]));
  await buffer.mapAsync(1);
  const back = Array.from(new Uint32Array(buffer.getMappedRange().slice(0)));
  buffer.unmap();
  buffer.destroy();
  device.destroy();
  return {
    available: true,
    adapter: {
      vendor: info?.vendor ?? "",
      architecture: info?.architecture ?? "",
      device: info?.device ?? "",
      description: info?.description ?? "",
      isFallbackAdapter: info?.isFallbackAdapter ?? adapter.isFallbackAdapter ?? false,
    },
    features: [...adapter.features].sort(),
    roundTrip: back.join(",") === "1,2,3,4",
  };
}

const AV1 = "av01.0.04M.08";
const CLIP = { width: 128, height: 96, frames: 12, frameUs: 33_333 };
/** One solid colour per frame, so a decode that returns the wrong picture is visible. */
const COLOURS: [number, number, number][] = [
  [220, 30, 30],
  [30, 200, 40],
  [40, 50, 220],
  [230, 220, 40],
];

/** Generates an AV1 clip with the browser's own encoder and decodes it with its decoder. */
async function av1Decode(): Promise<Av1Report> {
  const base = { codec: AV1, width: CLIP.width, height: CLIP.height, frames: CLIP.frames, chunks: 0, decoded: [] as Av1Report["decoded"] };
  const encoderConfig: VideoEncoderConfig = { codec: AV1, width: CLIP.width, height: CLIP.height, bitrate: 2_000_000, framerate: 30, latencyMode: "quality" };
  const enc = await VideoEncoder.isConfigSupported(encoderConfig);
  const dec = await VideoDecoder.isConfigSupported({ codec: AV1, codedWidth: CLIP.width, codedHeight: CLIP.height });
  if (enc.supported !== true || dec.supported !== true) return { ...base, encoderSupported: enc.supported === true, decoderSupported: dec.supported === true };

  const chunks: EncodedVideoChunk[] = [];
  let decoderConfig: VideoDecoderConfig | undefined;
  let encodeFailure: Error | undefined;
  const encoder = new VideoEncoder({
    output: (chunk, meta) => {
      chunks.push(chunk);
      decoderConfig ??= meta?.decoderConfig;
    },
    error: (e) => (encodeFailure = e),
  });
  encoder.configure(encoderConfig);
  const canvas = new OffscreenCanvas(CLIP.width, CLIP.height);
  const ctx = canvas.getContext("2d")!;
  for (let i = 0; i < CLIP.frames; i++) {
    const [r, g, b] = COLOURS[i % COLOURS.length]!;
    ctx.fillStyle = `rgb(${r},${g},${b})`;
    ctx.fillRect(0, 0, CLIP.width, CLIP.height);
    const frame = new VideoFrame(canvas, { timestamp: i * CLIP.frameUs, duration: CLIP.frameUs });
    encoder.encode(frame, { keyFrame: i % 6 === 0 });
    frame.close();
  }
  await encoder.flush().catch((e: Error) => (encodeFailure ??= e));
  if (encoder.state !== "closed") encoder.close(); // the error callback already closed it
  if (encodeFailure !== undefined) throw encodeFailure;

  const out: VideoFrame[] = [];
  let failure: Error | undefined;
  const decoder = new VideoDecoder({ output: (f) => out.push(f), error: (e) => (failure ??= e) });
  decoder.configure(decoderConfig ?? { codec: AV1, codedWidth: CLIP.width, codedHeight: CLIP.height });
  for (const chunk of chunks) decoder.decode(chunk);
  await decoder.flush().catch((e: Error) => (failure ??= e));
  if (decoder.state !== "closed") decoder.close();
  if (failure !== undefined) throw failure;

  out.sort((a, b) => a.timestamp - b.timestamp);
  const read = new OffscreenCanvas(CLIP.width, CLIP.height).getContext("2d")!;
  const decoded = out.map((frame) => {
    const index = Math.round(frame.timestamp / CLIP.frameUs);
    read.drawImage(frame, 0, 0);
    const px = read.getImageData(CLIP.width >> 1, CLIP.height >> 1, 1, 1).data;
    const entry = { index, width: frame.displayWidth, height: frame.displayHeight, rgb: [px[0]!, px[1]!, px[2]!] as [number, number, number], expected: COLOURS[index % COLOURS.length]! };
    frame.close();
    return entry;
  });
  return { ...base, encoderSupported: true, decoderSupported: true, chunks: chunks.length, decoded };
}

async function audioWorklet(): Promise<WorkletReport> {
  const quanta = 4;
  const ctx = new OfflineAudioContext(1, QUANTUM * quanta, SAMPLE_RATE);
  await ctx.audioWorklet.addModule("smoke/worklet.js");
  const node = new AudioWorkletNode(ctx, "fin-smoke", { numberOfInputs: 0, outputChannelCount: [1], processorOptions: { wasm: await workletWasm() } });
  node.connect(ctx.destination);
  const buffer = await ctx.startRendering();
  const samples = Array.from(buffer.getChannelData(0).subarray(0, 8), (v) => Math.round(v * 1e6) / 1e6);
  // The processor writes what the wasm computes: frame n of the render is `fin_worklet_version() * n / 1024`
  // (see smoke/worklet.js); the version is read from the same export, on the page's own instance.
  const { instance } = await WebAssembly.instantiate(await workletWasm(), {});
  const version = (instance.exports.fin_worklet_version as () => number)();
  const expected = Array.from({ length: 8 }, (_, n) => Math.round(((version * n) / 1024) * 1e6) / 1e6);
  return { rendered: buffer.length === QUANTUM * quanta, quanta, samples, expected };
}

async function codecHints(): Promise<Record<string, boolean | string>> {
  const hints: Record<string, boolean | string> = {};
  const video = async (name: string, codec: string, hardwareAcceleration: "prefer-hardware" | "prefer-software") => {
    try {
      hints[name] = (await VideoDecoder.isConfigSupported({ codec, codedWidth: 1280, codedHeight: 720, hardwareAcceleration })).supported === true;
    } catch (e) {
      hints[name] = `error: ${(e as Error).message}`;
    }
  };
  for (const [codec, label] of [["avc1.640028", "avc1"], ["av01.0.08M.08", "av01"]] as const) {
    await video(`${label}.prefer-hardware`, codec, "prefer-hardware");
    await video(`${label}.prefer-software`, codec, "prefer-software");
  }
  for (const codec of ["mp4a.40.2", "opus"]) {
    try {
      hints[`audio.${codec}`] = (await AudioDecoder.isConfigSupported({ codec, sampleRate: SAMPLE_RATE, numberOfChannels: 2 })).supported === true;
    } catch (e) {
      hints[`audio.${codec}`] = `error: ${(e as Error).message}`;
    }
  }
  return hints;
}

/** The namespace `load` gives, its methods forwarded: it is loaded on the first call. */
function lazy<T extends object>(load: () => Promise<T>): T {
  let loaded: Promise<T> | undefined;
  return new Proxy({} as T, {
    // Not a thenable (`await` / Playwright's result wrapping probe `then`) nor JSON-shaped.
    get: (_, name) =>
      typeof name !== "string" || name === "then" || name === "toJSON"
        ? undefined
        : async (...args: unknown[]) => {
            const ns = (await (loaded ??= load())) as Record<string, (...a: unknown[]) => Promise<unknown>>;
            const method = ns[name];
            if (typeof method !== "function") throw new Error(`no such harness method: ${name}`);
            return method(...args);
          },
  });
}

const clientPath = lazy(() => import("./client-path.ts").then((m) => m.clientPath));
const audio = lazy(() => import("./audio-rows.ts").then((m) => m.audioRows));

const decode = lazy(() => import("./decode-rows.ts").then((m) => m.decodeRows));
const player = lazy(() => import("./player-rows.ts").then((m) => m.playerRows));
const lottie = lazy(() => import("./lottie-rows.ts").then((m) => m.lottieRows));
const t2 = lazy(() => import("./t2-rows.ts").then((m) => m.t2Rows));
const budgets = lazy(() => import("./budget-rows.ts").then((m) => m.budgetRows));
const ingest = lazy(() => import("./ingest-rows.ts").then((m) => m.ingestRows));
const parity = lazy(() => import("./parity-rows.ts").then((m) => m.parityRows));
const sampling = lazy(() => import("./sampling-rows.ts").then((m) => m.samplingRows));
const h264 = lazy(() => import("./h264-rows.ts").then((m) => m.h264Rows));
const clock = lazy(() => import("./clock-rows.ts").then((m) => m.clockRows));

window.__harness = { isolation, smokeModules, webgpu, av1Decode, audioWorklet, codecHints, clientPath, decode, audio, player, lottie, t2, budgets, ingest, parity, sampling, h264, clock };
