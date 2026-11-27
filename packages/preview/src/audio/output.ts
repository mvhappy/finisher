/**
 * The engine's audio output on the main thread (6F Decisions 6, 14, 15): an `AudioContext` at
 * 48 kHz, the `fin-mixer` `AudioWorkletNode` (`worklet.ts`) and its status block; the feeder
 * (the rings, `AudioDecoder`) runs in the render worker, which sends the worklet its plan's
 * sources and span buffers through the main thread (`{rw: "worklet"}` messages, forwarded to the
 * node's port).
 *
 * - **The clock** is the context's `getOutputTimestamp` (the scheduler interpolates it). `start`
 *   answers the context time the first mixed sample after the seek is heard: the worklet primes
 *   (silence, its position held) after a plan or a seek, so the run starts when its `played`
 *   count first moves, `(played − before) / 48000` s before the render time it was read at.
 * - **Mix-ahead** (Decision 14): the worklet's quantum costs feed a `QuantumBudget`; when its p99
 *   passes 0.5 ms the render worker mixes 100 ms ahead with the same `.wasm` and the worklet
 *   copies its output (`audioPath: mixAhead`), for the rest of the player's life.
 * - Stalls (`PREVIEW_STALLED {what: audio}`) from the worklet go to `onStall`.
 */
import type { AudioTarget, RenderWorkerClient } from "../render-worker.ts";
import type { FinErrorLike } from "../session/rpc.ts";
import type { AudioClockSource } from "../clock/scheduler.ts";
import { type AudioPath, QuantumBudget, readCosts } from "./mix-ahead.ts";
import { PLAYED, STATUS_BYTES, STATUS_WORDS } from "./worklet.ts";

const RATE = 48_000;
/** The longest a start waits for the first mixed sample (a deep pre-roll primes for about 2.6 s). */
const START_TIMEOUT_MS = 10_000;
/** The playhead is sent to the worker at most this often. */
const PLAYHEAD_MS = 50;

export interface WorkletAudioOptions {
  readonly client: RenderWorkerClient;
  /** The project's audio routing, read when a plan is loaded (the snapshot's assets). */
  readonly target: () => AudioTarget;
}

/** Not literals: `dist/`'s, which the type check never sees. */
const WORKLET_MODULE: string = "./worklet.js";
const WORKLET_WASM: string = "../wasm/fin_wasm_worklet.wasm";

export class WorkletAudio {
  readonly clock: AudioClockSource;
  onNotice: (n: FinErrorLike) => void = () => undefined;
  readonly #ctx: AudioContext;
  readonly #node: AudioWorkletNode;
  readonly #client: RenderWorkerClient;
  readonly #target: () => AudioTarget;
  readonly #module: WebAssembly.Module;
  readonly #head: Int32Array;
  readonly #status: SharedArrayBuffer;
  readonly #budget = new QuantumBudget();
  readonly #stalls = new Set<(n: FinErrorLike) => void>();
  #costsSeen = 0;
  #plan = "";
  #startSample = 0;
  #playedAt = 0;
  #ahead = false;
  #lastPlayhead = 0;
  /** Bumped by every `start` and `stop`: an older start that resumes finds it moved and gives up. */
  #gen = 0;

  private constructor(ctx: AudioContext, node: AudioWorkletNode, module: WebAssembly.Module, status: SharedArrayBuffer, o: WorkletAudioOptions) {
    this.#ctx = ctx;
    this.#node = node;
    this.#module = module;
    this.#status = status;
    this.#head = new Int32Array(status, 0, STATUS_WORDS);
    this.#client = o.client;
    this.#target = o.target;
    this.clock = ctx;
    o.client.onWorklet = (msg) => node.port.postMessage(msg);
    node.port.onmessage = (e: MessageEvent) => {
      const m = e.data as { type: string; notice?: FinErrorLike; error?: unknown };
      if (m.type === "stall" && m.notice !== undefined) for (const f of this.#stalls) f(m.notice);
      else if (m.type === "error") this.onNotice({ code: "INTERNAL", message: `the audio mixer failed: ${JSON.stringify(m.error)}`, details: { where: "worklet", error: m.error as never } });
    };
  }

  /** Over parts made elsewhere (a host with its own context; tests): the node's processor is `fin-mixer`. */
  static over(p: { readonly context: AudioContext; readonly node: AudioWorkletNode; readonly module: WebAssembly.Module; readonly status: SharedArrayBuffer }, o: WorkletAudioOptions): WorkletAudio {
    return new WorkletAudio(p.context, p.node, p.module, p.status, o);
  }

  static async open(o: WorkletAudioOptions): Promise<WorkletAudio> {
    const ctx = new AudioContext({ sampleRate: RATE, latencyHint: "interactive" });
    try {
      await ctx.suspend();
      await ctx.audioWorklet.addModule(new URL(WORKLET_MODULE, import.meta.url));
      const module = await WebAssembly.compileStreaming(fetch(new URL(WORKLET_WASM, import.meta.url)));
      const status = new SharedArrayBuffer(STATUS_BYTES);
      const node = new AudioWorkletNode(ctx, "fin-mixer", { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { status, module } });
      node.connect(ctx.destination);
      return new WorkletAudio(ctx, node, module, status, o);
    } catch (e) {
      await ctx.close().catch(() => undefined);
      throw e;
    }
  }

  /**
   * Plays `planJson` from timeline sample `sample`. Answers `NaN` when a `stop` or a newer `start`
   * came before this one's sources did: it then neither loads its plan nor resumes the context.
   */
  async start(planJson: string, sample: number): Promise<number> {
    const gen = ++this.#gen;
    const sources = await this.#client.request({ rw: "audioPlan", json: planJson, target: this.#target(), t: sample / RATE });
    if (gen !== this.#gen) return Number.NaN;
    this.#plan = planJson;
    this.#startSample = sample;
    const before = Atomics.load(this.#head, PLAYED);
    this.#playedAt = before;
    if (this.#ahead) {
      await this.#client.request({ rw: "audioAhead", module: this.#module, json: planJson, sample });
      if (gen !== this.#gen) return Number.NaN;
    } else this.#node.port.postMessage({ type: "plan", json: planJson, sources, sample });
    await this.#ctx.resume();
    if (gen !== this.#gen) return Number.NaN;
    const deadline = performance.now() + START_TIMEOUT_MS;
    for (;;) {
      if (gen !== this.#gen) return Number.NaN;
      const played = Atomics.load(this.#head, PLAYED);
      if (played !== before) return this.#ctx.currentTime - (played - before) / RATE;
      if (performance.now() > deadline) {
        this.onNotice({ code: "PREVIEW_STALLED", message: "the audio did not start", details: { what: "audio", reason: "underrun", millis: START_TIMEOUT_MS } });
        return this.#ctx.currentTime;
      }
      await new Promise((r) => setTimeout(r, 4));
    }
  }

  stop(): void {
    this.#gen++;
    void this.#ctx.suspend();
  }

  playhead(t: number): void {
    const now = performance.now();
    if (now - this.#lastPlayhead < PLAYHEAD_MS) return;
    this.#lastPlayhead = now;
    const played = Atomics.load(this.#head, PLAYED) - this.#playedAt;
    this.#client.send({ rw: "audioPlayhead", t, at: this.#startSample + played });
    this.#costsSeen = readCosts(this.#status, this.#budget, this.#costsSeen);
    if (!this.#ahead && this.#budget.path() === "mixAhead") {
      this.#ahead = true;
      void this.#client.request({ rw: "audioAhead", module: this.#module, json: this.#plan, sample: this.#startSample + played }).catch((e: unknown) => this.onNotice(e as FinErrorLike));
    }
  }

  path(): AudioPath {
    return this.#ahead ? "mixAhead" : this.#budget.path();
  }

  onStall(f: (n: FinErrorLike) => void): () => void {
    this.#stalls.add(f);
    return () => this.#stalls.delete(f);
  }

  close(): void {
    this.#client.send({ rw: "audioClose" });
    this.#node.disconnect();
    void this.#ctx.close().catch(() => undefined);
  }
}
