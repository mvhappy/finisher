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
 * - **A pause keeps the context running** (#810, spec 6 §30.7): `stop` holds the worklet (silence
 *   from the quantum after the message is handled, plus the output latency; its position and
 *   `played` count standing still) instead of suspending the context, as Chromium's output
 *   played up to 256 frames later than `getOutputTimestamp` said after a `resume()`, the error
 *   adding up over resumes. The context is suspended only after `SUSPEND_AFTER_MS` held (a
 *   context given running is held from the start, so its timer starts then), or at once when
 *   the page is hidden while held (a playing page that is hidden plays on, as before; a start
 *   past its plan counts as playing). A start resumes a context that is not running.
 * - **Re-anchor**: after a resume and on an output-device change (`devicechange` when the list of
 *   outputs changed, or when it cannot be read; the context's `sinkchange` where there is one)
 *   the `onReanchor` listeners run; the player makes the scheduler drop its averaged timestamp
 *   pairs (`Scheduler.reanchor`).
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
/**
 * A held (paused) context runs on silent this long before it is suspended (#810, spec 6 §30.7).
 * Under Chromium's own 30 s: after more than 30 s of zero output its `SilentSinkSuspender`
 * pauses the real sink for a fake one (an interactive context with no automatic pull nodes),
 * and back on the next sound, a sink restart this side cannot see or re-anchor. A suspend
 * (`OnPaused`) resets that count, so a pause that starts the silence takes this path instead.
 * Not covered (inferred, unmeasured, like the fake-sink return's step itself): Chromium counts
 * from the last non-zero sample, not from `stop`, so a timeline silent for more than 5 s before
 * the pause, or playing through more than 30 s of silence, can reach the switch first and come
 * back without a re-anchor.
 */
export const SUSPEND_AFTER_MS = 25_000;

/** An event source, as `addEventListener` takes it. */
interface Events {
  addEventListener(type: string, f: () => void): void;
  removeEventListener(type: string, f: () => void): void;
}

/** The page globals the output reads (injected in tests). */
export interface AudioPage {
  readonly document?: (Events & { readonly visibilityState: string }) | undefined;
  readonly mediaDevices?: (Events & { enumerateDevices?: () => Promise<ReadonlyArray<{ kind: string; deviceId: string; groupId: string }>> }) | undefined;
  readonly setTimeout: (f: () => void, ms: number) => unknown;
  readonly clearTimeout: (id: unknown) => void;
}

function globalPage(): AudioPage {
  const g = globalThis as unknown as { document?: AudioPage["document"]; navigator?: { mediaDevices?: AudioPage["mediaDevices"] } };
  return { document: g.document, mediaDevices: g.navigator?.mediaDevices, setTimeout: (f, ms) => setTimeout(f, ms), clearTimeout: (id) => clearTimeout(id as ReturnType<typeof setTimeout>) };
}

export interface WorkletAudioOptions {
  readonly client: RenderWorkerClient;
  /** The project's audio routing, read when a plan is loaded (the snapshot's assets). */
  readonly target: () => AudioTarget;
  /** The page's document, devices and timers (default the globals). */
  readonly page?: AudioPage;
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
  readonly #page: AudioPage;
  readonly #reanchors = new Set<() => void>();
  /** The worklet is held (silent, its position still): from the start until a start runs it, and after every stop. */
  #held = true;
  #suspendTimer: unknown;
  #suspending: Promise<void> | undefined;
  /** The `#gen` of a start past its plan (resuming, or about to run the worklet): page hide leaves it be. */
  #starting = -1;
  /** The outputs last listed (`deviceId:groupId`, sorted), `undefined` before the first listing. */
  #outputs: string | undefined;
  readonly #onVisibility = (): void => {
    if (this.#held && this.#starting !== this.#gen && this.#hidden()) this.#suspend();
  };
  readonly #onSink = (): void => this.#reanchor();
  readonly #onDevice = (): void => {
    void this.#listOutputs().then((now) => {
      const was = this.#outputs;
      this.#outputs = now;
      // Unlisted (no `enumerateDevices`, or empty ids without the permission): any change may be an output's.
      if (now === undefined || was === undefined || now !== was) this.#reanchor();
    });
  };

  private constructor(ctx: AudioContext, node: AudioWorkletNode, module: WebAssembly.Module, status: SharedArrayBuffer, o: WorkletAudioOptions) {
    this.#ctx = ctx;
    this.#node = node;
    this.#module = module;
    this.#status = status;
    this.#head = new Int32Array(status, 0, STATUS_WORDS);
    this.#client = o.client;
    this.#target = o.target;
    this.clock = ctx;
    this.#page = o.page ?? globalPage();
    this.#page.document?.addEventListener("visibilitychange", this.#onVisibility);
    this.#page.mediaDevices?.addEventListener("devicechange", this.#onDevice);
    (ctx as Partial<Events>).addEventListener?.("sinkchange", this.#onSink);
    void this.#listOutputs().then((now) => (this.#outputs ??= now));
    node.port.postMessage({ type: "hold" });
    if (ctx.state === "running") this.#idle();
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
   * came before this one's sources did: it then neither loads its plan nor runs the worklet. A
   * context that is not running (suspended after a long pause, a hidden page, or never started)
   * is resumed first, and the clock re-anchored.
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
    this.#cancelSuspend();
    this.#starting = gen;
    if (this.#suspending !== undefined) await this.#suspending;
    if (gen !== this.#gen) return Number.NaN;
    if (this.#ctx.state !== "running") {
      await this.#ctx.resume();
      if (gen !== this.#gen) return Number.NaN;
      this.#reanchor();
    }
    this.#held = false;
    this.#node.port.postMessage({ type: "run" });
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

  /** Silence at once (the worklet held); the context is suspended later (`SUSPEND_AFTER_MS`) or now when the page is hidden. */
  stop(): void {
    this.#gen++;
    if (!this.#held) {
      this.#held = true;
      this.#node.port.postMessage({ type: "hold" });
    }
    this.#idle();
  }

  /** Held: suspend now on a hidden page, else after `SUSPEND_AFTER_MS`. */
  #idle(): void {
    if (this.#hidden()) this.#suspend();
    else if (this.#suspendTimer === undefined) {
      this.#suspendTimer = this.#page.setTimeout(() => {
        this.#suspendTimer = undefined;
        if (this.#held) this.#suspend();
      }, SUSPEND_AFTER_MS);
    }
  }

  /** The outputs `enumerateDevices` lists, as one key; `undefined` when they cannot be told apart. */
  async #listOutputs(): Promise<string | undefined> {
    const list = await this.#page.mediaDevices?.enumerateDevices?.().catch(() => undefined);
    const outs = list?.filter((d) => d.kind === "audiooutput");
    if (outs === undefined || outs.length === 0 || outs.every((d) => d.deviceId === "")) return undefined;
    return outs.map((d) => `${d.deviceId}:${d.groupId}`).sort().join("|");
  }

  /** `f` runs after every resume and output-device change: the clock's timestamp pairs are stale. */
  onReanchor(f: () => void): () => void {
    this.#reanchors.add(f);
    return () => this.#reanchors.delete(f);
  }

  #reanchor(): void {
    for (const f of [...this.#reanchors]) f();
  }

  #hidden(): boolean {
    return this.#page.document?.visibilityState === "hidden";
  }

  #cancelSuspend(): void {
    if (this.#suspendTimer === undefined) return;
    this.#page.clearTimeout(this.#suspendTimer);
    this.#suspendTimer = undefined;
  }

  /** Suspends the context (a no-op while a suspend is under way); a start waits for it to settle. */
  #suspend(): void {
    this.#cancelSuspend();
    if (this.#suspending !== undefined) return;
    const done = this.#ctx
      .suspend()
      .catch(() => undefined)
      .finally(() => {
        if (this.#suspending === done) this.#suspending = undefined;
      });
    this.#suspending = done;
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
    this.#cancelSuspend();
    this.#page.document?.removeEventListener("visibilitychange", this.#onVisibility);
    this.#page.mediaDevices?.removeEventListener("devicechange", this.#onDevice);
    (this.#ctx as Partial<Events>).removeEventListener?.("sinkchange", this.#onSink);
    this.#reanchors.clear();
    this.#client.send({ rw: "audioClose" });
    this.#node.disconnect();
    void this.#ctx.close().catch(() => undefined);
  }
}
