/**
 * The player core (6F Task 16; Decisions 5, 6, 15, 16, 23; spec §12): `mount` puts the engine on
 * a page's canvas, `mountFallback` the no-WebGPU player.
 *
 * - **Per rAF** (engine): the scheduler's frame (`Scheduler.tick`, the audio clock) → the plan
 *   (`Session.frame` in `fin-wasm`) → the provider draws it (`provider.ts`; the render worker's
 *   compositor, or server frames before Batch C) → `report().notices` gets the layers it left
 *   out, with the codes `fin look` gives them. One draw is in flight from the loop at a time; a
 *   frame drawn after its rAF's `displayAtMs` counts as late (the probe's DOM paint and the
 *   worker's canvas share a compositor frame only when the worker drew in time).
 * - **`GPU_DEVICE_LOST`** remounts the provider once (a new device), then the fallback.
 * - **The fallback** (Decision 23): scrub through server frames; playback of the `540` proxy in a
 *   `<video>` element with no compositing (`fallback/video-element.ts`); every layer it cannot
 *   draw is a `LAYER_UNAVAILABLE {reason: noCompositor}` notice, once per item and part.
 * - **Audio** (engine): the mixer plays the whole timeline's audio plan from the position; the
 *   scheduler runs from the context time the first mixed sample is heard (`AudioOut.start`); a
 *   stall holds video (`PREVIEW_STALLED {what: audio}`); `audioPath` is `QuantumBudget.path()`.
 */
import type { Asset, Project, Rational } from "@finisher/core-types";
import type { AudioPath } from "./audio/mix-ahead.ts";
import { WorkletAudio } from "./audio/output.ts";
import { type AudioClockSource, Scheduler, type SchedulerReport } from "./clock/scheduler.ts";
import { type DisplayConstant, detectDisplayPlatform, displayConstantsFor } from "./clock/display-constants.ts";
import { attachElementTimingProbe } from "./clock/presentation-probe.ts";
import { frameTime, ServerFrames } from "./fallback/server-frames.ts";
import { VideoPlayback } from "./fallback/video-element.ts";
import { absentLayers, type FramePlanLike, missingApis, type Notice, NoticeLog, unsupported } from "./notices.ts";
import type { ProxyCodec } from "./probe.ts";
import { type Adapter, type Drawn, type FrameProvider, NO_ADAPTER, PROVIDER_ORDER, type ProviderName } from "./provider.ts";
import { type AudioTarget, canvasSurface, RenderWorkerClient } from "./render-worker.ts";
import { CapUrls } from "./session/cap-urls.ts";
import { type FinErrorLike, isFinError, type PreviewRpc } from "./session/rpc.ts";
import { PreviewSession, type SessionEvent } from "./session/snapshot.ts";

export interface PlayerOptions {
  canvas: HTMLCanvasElement;
  rpc: PreviewRpc;
  projectId: string;
  branch: string;
  timeline: string;
}

export type PlayerEvent = "notice" | "stall" | "frame";

export interface Player {
  play(): void;
  pause(): void;
  seek(t: Rational, opts?: { dragging?: boolean }): Promise<void>;
  report(): PlayerReport;
  on(ev: PlayerEvent, f: (e: unknown) => void): () => void;
  close(): Promise<void>;
}
export type PlayerCore = Player;

export interface PlayerReport {
  ingest: "external" | "planes";
  /** `videoElement` in the fallback: the `<video>` plays the shown clip's own audio, unmixed. */
  audioPath: AudioPath | "videoElement";
  codec: ProxyCodec;
  adapter: Adapter;
  lottie: "client" | "server";
  notices: Notice[];
  mode: "engine" | "fallback";
  provider: ProviderName;
  remounts: number;
  state: "paused" | "waiting" | "playing" | "stalled" | "ended";
  frames: { drawn: number; stale: number; late: number };
  scheduler?: SchedulerReport;
}

/** The engine's audio side: the worklet mixer (or mix-ahead) fed from the render worker. */
export interface AudioOut {
  readonly clock: AudioClockSource;
  /** Plays `planJson` from timeline sample `sample`; resolves with the context time that sample is heard. */
  start(planJson: string, sample: number): Promise<number>;
  stop(): void;
  /** The playhead (timeline seconds), for the feeder's window. */
  playhead?(t: number): void;
  path(): AudioPath;
  onStall(f: (n: FinErrorLike) => void): () => void;
  close(): void;
}

/** The fallback's playback (`fallback/video-element.ts`). */
export interface VideoPlaybackLike {
  start(t: string): Promise<void>;
  tick(nowMs: number): { time: string; shown: string | null; ended: boolean };
  /** Stops; answers the time it stopped at. */
  stop(): string;
  close(): void;
}

/** What the player reads of the session's current handle (`fin-wasm`'s `Session`). */
export interface SessionLike {
  readonly ready: Promise<void>;
  current(): { frameJson(tl: string, t: string): string; audioJson(tl: string, from: string, to: string): string; timelineJson(tl: string): string };
  on(f: (e: SessionEvent) => void): () => void;
  close(): Promise<void>;
}

export type ProviderMake = () => Promise<FrameProvider>;

/** Where a probe's Element Timing entries go: the scheduler (`Scheduler.presented`, `probeUnusable`). */
export interface ProbeSink {
  presented(id: number, presentationTime: number): void;
  unusable(id: number): void;
}

export interface ProbeHost {
  insert(id: number): void;
  close(): void;
}

export interface CoreOptions {
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  readonly session: SessionLike;
  /** The engine's providers, best first; absent: the fallback from the start. */
  readonly engine?: readonly ProviderMake[] | undefined;
  /** The fallback's scrub. */
  readonly serverFrames: ProviderMake;
  readonly audio?: AudioOut | undefined;
  readonly video: () => VideoPlaybackLike;
  readonly raf: (f: (ts: number) => void) => number;
  readonly cancelRaf: (id: number) => void;
  readonly now: () => number;
  readonly display: DisplayConstant;
  readonly displayIntervalMs: number;
  /** Notices the player starts with (the fallback's `PREVIEW_UNSUPPORTED`). */
  readonly notices?: readonly FinErrorLike[];
  readonly codec?: ProxyCodec;
  /**
   * The Element Timing probe (`attachElementTimingProbe`): made with the scheduler's sink, its
   * `insert` called on the rAFs the scheduler names, closed with the player.
   */
  readonly probe?: (sink: ProbeSink) => ProbeHost;
  /** Gives the caller the player's notice sink (notices raised in the render worker, the `<video>`). */
  readonly connect?: (add: (n: FinErrorLike) => void) => void;
  readonly onClose?: () => void;
}

interface TimelineInfo {
  readonly rate: string;
  readonly end: string;
}

const RATE = 48_000;
const STALL_CLEAR_MS = 250;
const seconds = (r: string): number => {
  const [n, d = "1"] = r.split("/");
  return Number(n) / Number(d);
};

class Core implements Player {
  readonly #o: CoreOptions;
  readonly #log = new NoticeLog();
  readonly #listeners = new Map<PlayerEvent, Set<(e: unknown) => void>>();
  readonly #scheduler: Scheduler;
  readonly #info: TimelineInfo;
  readonly #last: number;
  #mode: "engine" | "fallback";
  #provider: FrameProvider | undefined;
  #make: ProviderMake | undefined;
  #remounts = 0;
  #losing: Promise<void> | undefined;
  #video: VideoPlaybackLike | undefined;
  #state: "paused" | "playing" | "ended" = "paused";
  /** The scheduler's state at the last rAF while playing (`waiting` until the audio starts). */
  #ticked: "waiting" | "playing" | "stalled" | "paused" = "waiting";
  #run = 0;
  #seq = 0;
  #tick = 0;
  #inFlight = false;
  #shown: number | null = null;
  #frames = { drawn: 0, stale: 0, late: 0 };
  #raf: number | undefined;
  #stallTimer: ReturnType<typeof setTimeout> | undefined;
  #closed = false;
  readonly #unsub: Array<() => void> = [];
  readonly #probe: ProbeHost | undefined;

  constructor(o: CoreOptions, info: TimelineInfo) {
    this.#o = o;
    this.#info = info;
    this.#last = Math.max(0, Math.ceil(seconds(info.end) * seconds(info.rate) - 1e-9) - 1);
    this.#scheduler = new Scheduler({ fps: info.rate, audio: o.audio?.clock ?? { getOutputTimestamp: () => ({}) }, display: o.display, displayIntervalMs: o.displayIntervalMs });
    this.#mode = o.engine === undefined || o.engine.length === 0 || o.audio === undefined ? "fallback" : "engine";
    for (const n of o.notices ?? []) this.#log.add(n);
    this.#log.on((n) => this.#emit("notice", n));
    o.connect?.((n) => this.#log.add(n));
    if (o.audio !== undefined) this.#unsub.push(o.audio.onStall((n) => this.#stall(n)));
    this.#unsub.push(o.session.on((e) => this.#session(e)));
    this.#probe = o.probe?.({ presented: (id, t) => this.#scheduler.presented(id, t), unusable: (id) => this.#scheduler.probeUnusable(id) });
  }

  async init(): Promise<void> {
    if (this.#mode === "engine") {
      this.#make = this.#o.engine![0];
      this.#provider = await this.#make!();
    } else {
      this.#provider = await this.#o.serverFrames();
      this.#video = this.#o.video();
    }
    this.#loop();
  }

  on(ev: PlayerEvent, f: (e: unknown) => void): () => void {
    let set = this.#listeners.get(ev);
    if (set === undefined) this.#listeners.set(ev, (set = new Set()));
    set.add(f);
    return () => set.delete(f);
  }

  #emit(ev: PlayerEvent, e: unknown): void {
    for (const f of this.#listeners.get(ev) ?? []) {
      try {
        f(e);
      } catch (err) {
        queueMicrotask(() => {
          throw err;
        });
      }
    }
  }

  play(): void {
    if (this.#closed || this.#state === "playing") return;
    if (this.#state === "ended") this.#scheduler.seek("0", this.#o.now());
    this.#state = "playing";
    this.#ticked = "waiting";
    void this.#startPlayback();
  }

  async #startPlayback(): Promise<void> {
    const run = ++this.#run;
    const pos = this.#scheduler.position();
    try {
      if (this.#mode === "fallback") {
        await this.#video!.start(pos);
        return;
      }
      const plan = this.#o.session.current().audioJson(this.#o.timeline, "0", this.#info.end);
      const startCtx = await this.#o.audio!.start(plan, Math.round(seconds(pos) * RATE));
      if (Number.isNaN(startCtx) || run !== this.#run || this.#state !== "playing" || this.#mode !== "engine") return;
      this.#scheduler.play(startCtx, this.#o.now());
    } catch (e) {
      this.#notice(e);
    }
  }

  pause(): void {
    if (this.#closed || this.#state !== "playing") return;
    this.#run++;
    this.#state = "paused";
    const now = this.#o.now();
    if (this.#mode === "fallback") {
      const at = this.#video!.stop();
      this.#scheduler.seek(at, now);
      void this.#draw(at, this.#frameOf(at), false, false);
      return;
    }
    this.#scheduler.pause(now);
    this.#o.audio?.stop();
  }

  async seek(t: Rational, opts: { dragging?: boolean } = {}): Promise<void> {
    if (this.#closed) return;
    this.#scheduler.seek(t, this.#o.now());
    if (this.#state === "ended") this.#state = "paused";
    if (this.#state === "playing") {
      void this.#startPlayback();
      if (this.#mode === "fallback") return;
    }
    await this.#draw(t, this.#frameOf(t), opts.dragging === true, false);
  }

  #frameOf(t: string): number {
    return Math.min(this.#last, Math.max(0, Math.floor(seconds(t) * seconds(this.#info.rate) + 1e-9)));
  }

  #loop(): void {
    if (this.#closed) return;
    this.#raf = this.#o.raf((ts) => {
      this.#raf = undefined;
      try {
        this.#frame(ts);
      } finally {
        this.#loop();
      }
    });
  }

  #frame(ts: number): void {
    this.#tick++;
    if (this.#mode === "fallback") {
      if (this.#state !== "playing") return;
      const v = this.#video!.tick(this.#o.now());
      const frame = this.#frameOf(v.time);
      try {
        const plan = JSON.parse(this.#o.session.current().frameJson(this.#o.timeline, v.time)) as FramePlanLike;
        for (const n of absentLayers(plan, v.shown)) this.#log.add(n);
      } catch (e) {
        this.#notice(e);
      }
      if (frame !== this.#shown) {
        this.#shown = frame;
        this.#emit("frame", { time: v.time, frame, shown: v.shown, provider: "videoElement" });
      }
      if (v.ended) this.#end(v.time);
      return;
    }
    const k = this.#scheduler.tick(ts);
    if (k.probe !== null) this.#probe?.insert(k.probe);
    if (this.#state !== "playing") return;
    this.#ticked = k.state;
    this.#o.audio?.playhead?.(k.seconds);
    if (k.state === "playing" && k.seconds >= seconds(this.#info.end)) return this.#end(frameTime(this.#last, this.#info.rate));
    const frame = Math.min(k.frame, this.#last);
    if (frame === this.#shown || this.#inFlight) return;
    const time = frame === k.frame ? k.time : frameTime(frame, this.#info.rate);
    this.#inFlight = true;
    void this.#draw(time, frame, false, k.state === "playing", k.displayAtMs).finally(() => (this.#inFlight = false));
  }

  #end(at: string): void {
    this.#run++;
    this.#state = "ended";
    const now = this.#o.now();
    if (this.#mode === "fallback") this.#video?.stop();
    else this.#o.audio?.stop();
    this.#scheduler.seek(at, now);
    if (this.#mode === "engine" && this.#shown !== this.#last) void this.#draw(at, this.#last, false, false);
  }

  async #draw(time: string, frame: number, dragging: boolean, playing: boolean, dueMs?: number): Promise<void> {
    let planJson: string;
    try {
      planJson = this.#o.session.current().frameJson(this.#o.timeline, time);
    } catch (e) {
      return this.#notice(e);
    }
    for (let attempt = 0; attempt < 3; attempt++) {
      const p = this.#provider;
      if (p === undefined || this.#closed) return;
      let d: Drawn;
      try {
        d = await p.draw({ seq: ++this.#seq, tick: this.#tick, time, frame, planJson, dragging, playing });
      } catch (e) {
        if (isFinError(e) && e.code === "GPU_DEVICE_LOST") {
          await this.#lost(p, e);
          continue;
        }
        return this.#notice(e);
      }
      this.#drawn(d, dueMs);
      return;
    }
  }

  #drawn(d: Drawn, dueMs: number | undefined): void {
    if (d.stale) this.#frames.stale++;
    else this.#frames.drawn++;
    if (!d.stale && dueMs !== undefined && this.#o.now() > dueMs) this.#frames.late++;
    for (const s of d.skipped) this.#log.add({ code: s.code, message: `${s.kind} ${s.item} is not drawn (${s.code})`, details: { ...s.details, item: s.item, kind: s.kind, at: s.at, ...(s.drawn === true ? { drawn: true } : {}) } });
    if (d.frame !== null && d.frame !== this.#shown) {
      this.#shown = d.frame;
      this.#emit("frame", { time: d.time, frame: d.frame, stale: d.stale, provider: this.#provider?.name });
    }
  }

  /** `GPU_DEVICE_LOST` from `p`: a new one once, then the fallback. Concurrent losses share one. */
  #lost(p: FrameProvider, e: FinErrorLike): Promise<void> {
    if (this.#provider !== p) return this.#losing ?? Promise.resolve();
    this.#losing = (async () => {
      p.close();
      this.#provider = undefined;
      const remount = this.#mode === "engine" && this.#remounts === 0 && this.#make !== undefined;
      this.#log.add({ ...e, details: { ...((e.details ?? {}) as object), provider: p.name, then: remount ? "remount" : "fallback" } });
      if (remount) {
        this.#remounts++;
        try {
          this.#provider = await this.#make!();
          return;
        } catch (err) {
          // The new device was refused too (the usual case after a real loss): the fallback.
          this.#notice(err);
        }
      }
      await this.#toFallback();
    })()
      .catch((err: unknown) => this.#notice(err))
      .finally(() => (this.#losing = undefined));
    return this.#losing;
  }

  async #toFallback(): Promise<void> {
    const wasPlaying = this.#state === "playing";
    this.#run++;
    this.#mode = "fallback";
    this.#o.audio?.stop();
    this.#o.audio?.close();
    this.#video = this.#o.video();
    this.#provider = await this.#o.serverFrames();
    if (wasPlaying) void this.#startPlayback();
  }

  #stall(n: FinErrorLike): void {
    this.#log.add(n);
    this.#emit("stall", n);
    const now = this.#o.now();
    this.#scheduler.setAudioStalled(true, now);
    clearTimeout(this.#stallTimer);
    this.#stallTimer = setTimeout(() => this.#scheduler.setAudioStalled(false, this.#o.now()), STALL_CLEAR_MS);
  }

  #session(e: SessionEvent): void {
    if (e.type === "error") return void this.#log.add(e.error);
    // A new state: a paused picture is drawn again from it.
    if (this.#state === "paused") {
      const at = this.#scheduler.position();
      void this.#draw(at, this.#frameOf(at), false, false);
    }
  }

  #notice(e: unknown): void {
    this.#log.add(isFinError(e) ? e : { code: "INTERNAL", message: String((e as Error)?.message ?? e), details: { where: "player" } });
  }

  report(): PlayerReport {
    const p = this.#provider?.report() ?? { ingest: "planes" as const, adapter: NO_ADAPTER, lottie: "server" as const };
    const k = this.#scheduler.report();
    const live = this.#mode === "engine" && this.#state === "playing" && this.#ticked !== "paused" ? this.#ticked : undefined;
    return {
      ...p,
      audioPath: this.#mode === "fallback" ? "videoElement" : (this.#o.audio?.path() ?? "worklet"),
      codec: this.#o.codec ?? "av1",
      notices: this.#log.list(),
      mode: this.#mode,
      provider: this.#provider?.name ?? (this.#mode === "fallback" ? "serverFrames" : "compositor"),
      remounts: this.#remounts,
      state: live ?? this.#state,
      frames: { ...this.#frames },
      scheduler: k,
    };
  }

  async close(): Promise<void> {
    if (this.#closed) return;
    this.#closed = true;
    this.#run++;
    if (this.#raf !== undefined) this.#o.cancelRaf(this.#raf);
    clearTimeout(this.#stallTimer);
    this.#probe?.close();
    for (const u of this.#unsub) u();
    this.#provider?.close();
    this.#video?.close();
    this.#o.audio?.close();
    this.#o.onClose?.();
    await this.#o.session.close();
  }
}

/** The player over injected pieces (what `mount` and `mountFallback` build; tests pass fakes). */
export async function createPlayer(o: CoreOptions): Promise<Player> {
  await o.session.ready;
  const info = JSON.parse(o.session.current().timelineJson(o.timeline)) as TimelineInfo;
  const core = new Core(o, info);
  await core.init();
  return core;
}

// ---- In a page ----

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Session: { fromSnapshot(projectJson: string, rev: number, generationJson: string | undefined): SessionHandleOf };
}
type SessionHandleOf = ReturnType<SessionLike["current"]> & { readonly rev: number; readonly generation: string | undefined; apply(json: string): number; free(): void };

/** Not a literal: `dist/wasm/`'s glue, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

async function session(o: PlayerOptions, onProject: (project: unknown) => void): Promise<SessionLike> {
  const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
  await g.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
  const s = PreviewSession.start({
    rpc: o.rpc,
    projectId: o.projectId,
    branch: o.branch,
    fromSnapshot: (p, rev, gen) => {
      onProject(JSON.parse(p));
      return g.Session.fromSnapshot(p, rev, gen);
    },
  });
  return s as unknown as SessionLike;
}

/** Each asset's audio as the snapshot holds it (the feeder's routing, `sourcesFor`). */
function audioAssets(project: Project): AudioTarget["assets"] {
  const out: Record<string, { channels: number; video: boolean }> = {};
  for (const [id, a] of Object.entries(project.assets ?? {}) as Array<[string, Asset]>) if (a.audio !== undefined) out[id] = { channels: a.audio.channels, video: a.video !== undefined };
  return out;
}

/** The page globals `pageClock` reads (injected in tests). */
export interface PageScope {
  readonly document: unknown;
  readonly PerformanceObserver?: unknown;
  readonly requestAnimationFrame: (f: (ts: number) => void) => number;
  readonly cancelAnimationFrame: (id: number) => void;
  readonly performance: { now(): number };
  readonly navigator: { userAgent: string };
}

/** rAF, the clock, the display row and the Element Timing probe of a page. */
export function pageClock(g: PageScope = globalThis as unknown as PageScope): Pick<CoreOptions, "raf" | "cancelRaf" | "now" | "display" | "displayIntervalMs" | "probe"> {
  const Observer = g.PerformanceObserver;
  return {
    raf: (f) => g.requestAnimationFrame(f),
    cancelRaf: (id) => g.cancelAnimationFrame(id),
    now: () => g.performance.now(),
    display: displayConstantsFor(detectDisplayPlatform(g.navigator)),
    displayIntervalMs: 1000 / 60,
    ...(typeof Observer !== "function"
      ? {}
      : { probe: (sink: ProbeSink) => attachElementTimingProbe({ document: g.document as never, PerformanceObserver: Observer as never, onPresented: (id, t) => sink.presented(id, t), onUnusable: (id) => sink.unusable(id) }) }),
  };
}

function videoBeside(canvas: HTMLCanvasElement): HTMLVideoElement {
  const v = document.createElement("video");
  v.playsInline = true;
  v.style.display = "none";
  v.style.width = `${canvas.clientWidth || canvas.width}px`;
  v.style.height = `${canvas.clientHeight || canvas.height}px`;
  canvas.after(v);
  return v;
}

/**
 * The engine on `o.canvas`: refuses with `PREVIEW_UNSUPPORTED {missing}` where an API it needs
 * is missing (the page then mounts the fallback). The canvas goes to the render worker.
 */
export async function mount(o: PlayerOptions): Promise<Player> {
  const missing = missingApis();
  if (missing.length > 0) throw unsupported(missing);
  let assets: AudioTarget["assets"] = {};
  const s = await session(o, (p) => (assets = audioAssets(p as Project)));
  try {
    await s.ready;
  } catch (e) {
    await s.close();
    throw e;
  }
  const worker = new Worker(new URL("./render-worker.js", import.meta.url), { type: "module" });
  const client = new RenderWorkerClient(worker as never, o.rpc);
  let audio: WorkletAudio | undefined;
  let video: HTMLVideoElement | undefined;
  try {
    await client.canvas(o.canvas.transferControlToOffscreen());
    const names = await client.providers();
    const info = JSON.parse(s.current().timelineJson(o.timeline)) as TimelineInfo;
    const ctx = { projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end };
    const engine = PROVIDER_ORDER.filter((n) => names.includes(n)).map((n) => () => client.provider(n, ctx));
    audio = await WorkletAudio.open({ client, target: () => ({ projectId: o.projectId, branch: o.branch, assets }) });
    const el = (video = videoBeside(o.canvas));
    const caps = new CapUrls({ rpc: o.rpc, baseUrl: location.origin });
    let add: ((n: FinErrorLike) => void) | undefined;
    const notice = (n: FinErrorLike): void => add?.(n);
    client.onNotice = notice;
    audio.onNotice = notice;
    const out = audio;
    return await createPlayer({
      ...o,
      ...pageClock(),
      session: s,
      engine,
      audio: out,
      serverFrames: () => client.provider("serverFrames", ctx),
      video: () => new VideoPlayback({ video: el, canvas: o.canvas, rpc: o.rpc, caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, plan: (t) => s.current().frameJson(o.timeline, t), onNotice: notice }),
      connect: (a) => (add = a),
      onClose: () => {
        client.close();
        worker.terminate();
        el.remove();
      },
    });
  } catch (e) {
    video?.remove();
    audio?.close();
    client.close();
    worker.terminate();
    await s.close();
    throw e;
  }
}

/**
 * The no-WebGPU player (Decision 23): scrub frames from the server on `o.canvas` (its 2D
 * context, on this thread), playback of the `540` proxy in a `<video>` beside it, no compositing.
 * `reason` is the refusal that led here (`PREVIEW_UNSUPPORTED`), kept as the first notice.
 */
export async function mountFallback(o: PlayerOptions & { reason?: FinErrorLike }): Promise<Player> {
  const s = await session(o, () => undefined);
  let video: HTMLVideoElement | undefined;
  try {
    await s.ready;
    const info = JSON.parse(s.current().timelineJson(o.timeline)) as TimelineInfo;
    const caps = new CapUrls({ rpc: o.rpc, baseUrl: location.origin });
    const surface = canvasSurface(o.canvas as never);
    const el = (video = videoBeside(o.canvas));
    let add: ((n: FinErrorLike) => void) | undefined;
    const notice = (n: FinErrorLike): void => add?.(n);
    return await createPlayer({
      ...o,
      ...pageClock(),
      session: s,
      serverFrames: async () => new ServerFrames({ rpc: o.rpc, bytes: caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, surface, onNotice: notice }),
      video: () => new VideoPlayback({ video: el, canvas: o.canvas, rpc: o.rpc, caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, plan: (t) => s.current().frameJson(o.timeline, t), onNotice: notice }),
      notices: o.reason === undefined ? [] : [o.reason],
      connect: (a) => (add = a),
      onClose: () => el.remove(),
    });
  } catch (e) {
    video?.remove();
    await s.close();
    throw e;
  }
}
