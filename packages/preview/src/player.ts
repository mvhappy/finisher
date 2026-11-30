/**
 * The player core (6F Task 16; Decisions 5, 6, 15, 16, 23; spec §12), over injected pieces
 * (`createPlayer`); `mount.ts` builds them in a page (`mount`, `mountFallback`).
 *
 * - **Per rAF** (engine): the scheduler's frame (`Scheduler.tick`, the audio clock) → the plan
 *   (`Session.frame` in `fin-wasm`) → the provider draws it (`provider.ts`; the render worker's
 *   compositor, or server frames before Batch C) → `report().notices` gets the layers it left
 *   out, with the codes `fin look` gives them. One draw is in flight from the loop at a time; a
 *   frame drawn after its rAF's `displayAtMs` counts as late. The worker's canvas reaches the
 *   glass a refresh after the probe's DOM paint on macOS (spec 6 §30.7), or on the probe's own
 *   refresh when drawn before the first vsync after rAF: the scheduler's delay adds the lag
 *   (`DisplayConstant.canvasLagRefreshes`), and a playing draw is sent so its commit comes after
 *   `Tick.holdUntilMs`, just after that vsync (`clock/draw-hold.ts`), so the lag is always the row's.
 * - **`GPU_DEVICE_LOST`** remounts the provider once (a new device), then the fallback.
 * - **The fallback** (Decision 23): scrub through server frames; playback of the `540` proxy in a
 *   `<video>` element with no compositing (`fallback/video-element.ts`); every layer it cannot
 *   draw is a `LAYER_UNAVAILABLE {reason: noCompositor}` notice, once per item and part.
 * - **Audio** (engine): the mixer plays the whole timeline's audio plan from the position; the
 *   scheduler runs from the context time the first mixed sample is heard (`AudioOut.start`); a
 *   stall holds video (`PREVIEW_STALLED {what: audio}`); `audioPath` is `QuantumBudget.path()`.
 */
import type { Rational } from "@finisher/core-types";
import type { AudioPath } from "./audio/mix-ahead.ts";
import { type AudioClockSource, Scheduler, type SchedulerReport } from "./clock/scheduler.ts";
import type { DisplayConstant } from "./clock/display-constants.ts";
import { DrawHold } from "./clock/draw-hold.ts";
import { frameTime } from "./fallback/server-frames.ts";
import { absentLayers, type FramePlanLike, type Notice, NoticeLog } from "./notices.ts";
import type { GpuTimeReport } from "./gpu-time.ts";
import type { ProxyCodec } from "./probe.ts";
import { type Adapter, type Drawn, type FrameProvider, NO_ADAPTER, type ProviderName } from "./provider.ts";
import { type FinErrorLike, isFinError, type PreviewRpc } from "./session/rpc.ts";
import type { SessionEvent } from "./session/snapshot.ts";

export interface PlayerOptions {
  canvas: HTMLCanvasElement;
  rpc: PreviewRpc;
  projectId: string;
  branch: string;
  timeline: string;
  /** The providers to try, in order (default `provider.ts` `engineOrder`: server frames until the compositor is the default). */
  providers?: readonly ProviderName[];
  /** Time each composite on the GPU (the harness's budget rows, #860): `PlayerReport.gpuTime`. */
  gpuTiming?: boolean;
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
  /** The provider's Lottie draws (the compositor's, client Lottie on): `ProviderReport.lottieDraws`. */
  lottieDraws?: { drawn: number; pastSizeGate: number; sizeRefusedAfterPass: number };
  /** The composite GPU time per frame, while `PlayerOptions.gpuTiming` (`ProviderReport.gpuTime`). */
  gpuTime?: GpuTimeReport;
  notices: Notice[];
  mode: "engine" | "fallback";
  provider: ProviderName;
  remounts: number;
  state: "paused" | "waiting" | "playing" | "stalled" | "ended";
  /** `busy`: rAFs that wanted a new frame while a draw was still in flight (the frame they skipped). */
  frames: { drawn: number; stale: number; late: number; busy: number };
  scheduler?: SchedulerReport;
}

/** The engine's audio side: the worklet mixer (or mix-ahead) fed from the render worker. */
export interface AudioOut {
  readonly clock: AudioClockSource;
  /**
   * Plays `planJson` from timeline sample `sample`; resolves with the context time that sample is
   * heard, or `NaN` when a `stop` or a newer `start` superseded it (the player then ignores it).
   */
  start(planJson: string, sample: number): Promise<number>;
  stop(): void;
  /** The playhead (timeline seconds), for the feeder's window. */
  playhead?(t: number): void;
  path(): AudioPath;
  onStall(f: (n: FinErrorLike) => void): () => void;
  /** `f` runs when the clock's timestamp pairs went stale (a resume, an output-device change, #810). */
  onReanchor?(f: () => void): () => void;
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
  current(): { frameJson(tl: string, t: string): string; audioJson(tl: string, from: string, to: string): string; timelineJson(tl: string): string; captionRequestsJson?(planJson: string): string };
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
  /** Waits `ms` (default `setTimeout`): a playing draw's hold (`Tick.holdUntilMs`). */
  readonly sleep?: (ms: number) => Promise<void>;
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
  /** Gives the caller the player's redraw of a paused picture (a provider whose picture changed: `ProviderContext.onChanged`). */
  readonly invalidate?: (redraw: () => void) => void;
  readonly onClose?: () => void;
}

export interface TimelineInfo {
  readonly rate: string;
  readonly end: string;
}

/** A playing draw's times (performance ms): its rAF, when it is due on the glass and its hold. */
interface DrawAt {
  dueMs: number;
  rafMs: number;
  holdUntilMs?: number;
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
  /** Bumped on every new session state (`DrawRequest.state`). */
  #stateN = 0;
  /** The last caption requests asked of the session: by its handle, state and plan (a paused or held frame asks once). */
  #captions: { handle: object; state: number; plan: string; json: string | undefined } | undefined;
  #inFlight = false;
  readonly #hold = new DrawHold();
  #shown: number | null = null;
  #frames = { drawn: 0, stale: 0, late: 0, busy: 0 };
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
    o.invalidate?.(() => this.#redrawPaused());
    if (o.audio !== undefined) this.#unsub.push(o.audio.onStall((n) => this.#stall(n)));
    if (o.audio?.onReanchor !== undefined) this.#unsub.push(o.audio.onReanchor(() => this.#scheduler.reanchor()));
    this.#unsub.push(o.session.on((e) => this.#session(e)));
    this.#probe = o.probe?.({ presented: (id, t) => this.#scheduler.presented(id, t), unusable: (id) => this.#scheduler.probeUnusable(id) });
  }

  async init(): Promise<void> {
    if (this.#mode === "engine") {
      // The first provider that opens (a compositor without a usable WebGPU device refuses).
      const engine = this.#o.engine!;
      for (const [i, make] of engine.entries()) {
        try {
          this.#provider = await make();
          this.#make = make;
          break;
        } catch (e) {
          if (i === engine.length - 1) throw e;
          this.#log.add({ code: (e as FinErrorLike)?.code ?? "INTERNAL", message: String((e as FinErrorLike)?.message ?? e), details: { ...(((e as FinErrorLike)?.details ?? {}) as object), provider: "next" } });
        }
      }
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
    if (this.#closed) return;
    const run = ++this.#run;
    const pos = this.#scheduler.position();
    try {
      if (this.#mode === "fallback") {
        await this.#video!.start(pos);
        return;
      }
      const plan = this.#o.session.current().audioJson(this.#o.timeline, "0", this.#info.end);
      const startCtx = await this.#o.audio!.start(plan, Math.round(seconds(pos) * RATE));
      if (Number.isNaN(startCtx) || this.#closed || run !== this.#run || this.#state !== "playing" || this.#mode !== "engine") return;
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
    await this.#draw(t, this.#frameOf(t), opts.dragging === true, this.#state === "playing");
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
    if (frame === this.#shown) return;
    // A new frame due while a draw (held or drawing) is in flight: this rAF shows none.
    if (this.#inFlight) return void this.#frames.busy++;
    const time = frame === k.frame ? k.time : frameTime(frame, this.#info.rate);
    this.#inFlight = true;
    // The player's state, not the tick's: a `waiting` or `stalled` tick is still playback (never a paused draw's long wait).
    void this.#draw(time, frame, false, true, { dueMs: k.displayAtMs, rafMs: ts, ...(k.holdUntilMs === undefined ? {} : { holdUntilMs: k.holdUntilMs }) }).finally(() => (this.#inFlight = false));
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

  async #draw(time: string, frame: number, dragging: boolean, playing: boolean, at?: DrawAt): Promise<void> {
    // A playing draw's hold (spec 6 §30.7), before the plan is read, so the plan and the state it
    // is drawn with are of one moment. A draw asked meanwhile (a seek) or a close stands it down.
    const waitMs = at?.holdUntilMs === undefined ? 0 : this.#hold.waitMs(at.holdUntilMs, this.#o.now());
    if (waitMs > 0) {
      const asked = this.#seq;
      await (this.#o.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms))))(waitMs);
      if (this.#closed || this.#seq !== asked) return;
    }
    let planJson: string;
    try {
      planJson = this.#o.session.current().frameJson(this.#o.timeline, time);
    } catch (e) {
      return this.#notice(e);
    }
    let captionsJson: string | undefined;
    for (let attempt = 0; attempt < 4; attempt++) {
      if (this.#closed) return;
      // Every draw asked takes a seq first, one asked while a loss is being handled too: an
      // older draw waiting to be sent again then sees it and stands down.
      const seq = ++this.#seq;
      const p = this.#provider;
      if (p === undefined) {
        if (this.#losing === undefined) return;
        await this.#losing;
        if (this.#seq !== seq) return;
        continue;
      }
      let d: Drawn;
      try {
        // The plan's caption requests, for the compositor that draws captions itself (#860).
        if (p.name === "compositor") captionsJson ??= this.#captionRequests(planJson);
        d = await p.draw({ seq, tick: this.#tick, time, frame, planJson, dragging, playing, state: this.#stateN, ...(captionsJson === undefined ? {} : { captionsJson }) });
        // The worker's own time, not the reply's: a busy main thread picks a reply up late.
        if (at !== undefined && d.workMs !== undefined) this.#hold.drew(d.workMs);
      } catch (e) {
        // A draw is sent again on the new provider (a device loss) only while no newer one was
        // asked for since: a newer draw shows its own frame, which an older one must not cover.
        if (isFinError(e) && e.code === "GPU_DEVICE_LOST") {
          await this.#lost(p, e);
          if (this.#seq !== seq) return;
          continue;
        }
        // Closed, or the provider replaced during the draw: its error is not news.
        if (this.#closed) return;
        if (this.#provider !== p) {
          await this.#losing;
          if (this.#seq !== seq) return;
          continue;
        }
        return this.#notice(e);
      }
      this.#drawn(d, at);
      return;
    }
  }

  /** `captionRequestsJson(planJson)` of the current handle, asked again only for another handle, state or plan. */
  #captionRequests(planJson: string): string | undefined {
    const handle = this.#o.session.current();
    const c = this.#captions;
    if (c !== undefined && c.handle === handle && c.state === this.#stateN && c.plan === planJson) return c.json;
    const json = handle.captionRequestsJson?.(planJson);
    this.#captions = { handle, state: this.#stateN, plan: planJson, json };
    return json;
  }

  #drawn(d: Drawn, at: DrawAt | undefined): void {
    const dueMs = at?.dueMs;
    if (d.stale) this.#frames.stale++;
    else this.#frames.drawn++;
    // Drawn after its time on the glass (the provider waited): counted, and said in the frame
    // event beside that time (`due`, performance ms: the scheduler's `displayAtMs` for a playing draw).
    const late = !d.stale && dueMs !== undefined && this.#o.now() > dueMs;
    if (late) this.#frames.late++;
    for (const s of d.skipped) this.#log.add({ code: s.code, message: `${s.kind} ${s.item} is not drawn (${s.code})`, details: { ...s.details, item: s.item, kind: s.kind, at: s.at, ...(s.drawn === true ? { drawn: true } : {}) } });
    if (d.frame !== null && d.frame !== this.#shown) {
      this.#shown = d.frame;
      this.#emit("frame", { time: d.time, frame: d.frame, stale: d.stale, late, ...(at === undefined ? {} : { due: at.dueMs, raf: at.rafMs, ...(at.holdUntilMs === undefined ? {} : { holdUntil: at.holdUntilMs }) }), provider: this.#provider?.name });
    }
  }

  /** `GPU_DEVICE_LOST` from `p`: a new one once, then the fallback. Concurrent losses share one. */
  #lost(p: FrameProvider, e: FinErrorLike): Promise<void> {
    if (this.#closed) return Promise.resolve();
    if (this.#provider !== p) return this.#losing ?? Promise.resolve();
    this.#losing = (async () => {
      p.close();
      this.#provider = undefined;
      const remount = this.#mode === "engine" && this.#remounts === 0 && this.#make !== undefined;
      this.#log.add({ ...e, details: { ...((e.details ?? {}) as object), provider: p.name, then: remount ? "remount" : "fallback" } });
      if (remount) {
        this.#remounts++;
        try {
          const fresh = await this.#make!();
          if (this.#closed) return fresh.close();
          this.#provider = fresh;
          return;
        } catch (err) {
          if (this.#closed) return;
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
    if (this.#closed) return;
    const wasPlaying = this.#state === "playing";
    this.#run++;
    this.#mode = "fallback";
    this.#o.audio?.stop();
    this.#o.audio?.close();
    this.#video = this.#o.video();
    const scrub = await this.#o.serverFrames();
    // Closed meanwhile: `close` closed the video; the provider that arrived goes too.
    if (this.#closed) return scrub.close();
    this.#provider = scrub;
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
    this.#stateN++;
    // A new state: a paused picture is drawn again from it.
    this.#redrawPaused();
  }

  /** A paused picture drawn again (a playing one is drawn next frame anyway). */
  #redrawPaused(): void {
    if (this.#closed || this.#state !== "paused") return;
    const at = this.#scheduler.position();
    void this.#draw(at, this.#frameOf(at), false, false);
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
      codec: p.codec ?? this.#o.codec ?? "av1",
      notices: this.#log.list(),
      mode: this.#mode,
      provider: this.#provider?.name ?? (this.#mode === "fallback" ? "serverFrames" : "compositor"),
      remounts: this.#remounts,
      state: live ?? this.#state,
      frames: { ...this.#frames },
      scheduler: k,
    };
  }

  /** Stops the loop and lets go of the listeners and the probe (also when `init` failed). */
  detach(): void {
    this.#closed = true;
    this.#run++;
    this.#state = "paused";
    if (this.#raf !== undefined) this.#o.cancelRaf(this.#raf);
    clearTimeout(this.#stallTimer);
    this.#probe?.close();
    for (const u of this.#unsub.splice(0)) u();
  }

  async close(): Promise<void> {
    if (this.#closed) return;
    this.detach();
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
  try {
    await core.init();
  } catch (e) {
    // The caller still owns the session and the audio it passed: only the core's own hooks go.
    core.detach();
    throw e;
  }
  return core;
}
