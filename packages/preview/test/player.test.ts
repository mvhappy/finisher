// 6F Task 16: the player core (`player.ts`): providers, remount, fallback, the support check,
// and the render worker's seam (`render-worker.ts`) over a real `MessageChannel`.
import { MessageChannel } from "node:worker_threads";
import { describe, expect, it, vi } from "vitest";
import { type AudioOut, type CoreOptions, createPlayer, type PlayerCore, type ProviderMake, type VideoPlaybackLike } from "../src/player.ts";
import { mount } from "../src/mount.ts";
import { pageClock } from "../src/clock/page-clock.ts";
import { missingApis, PREVIEW_APIS } from "../src/notices.ts";
import type { DrawRequest, Drawn, FrameProvider, ProviderContext } from "../src/provider.ts";
import { RenderWorkerClient, serveRenderWorker } from "../src/render-worker.ts";
import { displayConstantsFor } from "../src/clock/display-constants.ts";
import { Scheduler } from "../src/clock/scheduler.ts";
import type { SessionEvent } from "../src/session/snapshot.ts";
import { finErr } from "./support/fake-rpc.ts";

const layer = (item: string, kind: string, extra: Record<string, unknown> = {}) => ({ item, kind, track: "t1", blend: "normal", crop: {}, opacity: 1, local: "0", transform: {}, ...extra });

/** A 2 s, 30 fps timeline: a clip with an effect, a caption, a graphic and an image over it. */
function planAt(t: string): Record<string, unknown> {
  return {
    t,
    timeline: "tl1",
    resolution: { width: 640, height: 360 },
    layers: [
      layer("c1", "clip", { source: { asset: "a1", time: t }, effects: [{ kind: "blur" }] }),
      layer("img1", "image", { source: { asset: "a2", time: "0" } }),
      layer("g1", "graphic", { graphic: { asset: "a3", time: t } }),
      layer("cap1", "caption", { caption: { layout: null, words: [] } }),
    ],
  };
}

function fakeSession() {
  return {
    ready: Promise.resolve(),
    current: () => ({
      frameJson: (_tl: string, t: string) => JSON.stringify(planAt(t)),
      audioJson: (_tl: string, from: string, to: string) => JSON.stringify({ timeline: "tl1", from, to, items: [] }),
      timelineJson: () => JSON.stringify({ rate: "30", end: "2", resolution: { width: 640, height: 360 } }),
    }),
    on: (_f: (e: SessionEvent) => void) => () => undefined,
    close: async () => undefined,
  };
}

class FakeProvider implements FrameProvider {
  readonly draws: DrawRequest[] = [];
  lose = false;
  closed = false;
  readonly name: FrameProvider["name"];
  constructor(name: FrameProvider["name"]) {
    this.name = name;
  }
  async draw(r: DrawRequest): Promise<Drawn> {
    if (this.lose) throw finErr("GPU_DEVICE_LOST", { reason: "test" });
    this.draws.push(r);
    return { seq: r.seq, time: r.time, frame: r.frame, stale: false, skipped: [] };
  }
  /** The proxy codec its pool asks for, when it has one (`ProviderReport.codec`). */
  codec: "av1" | "h264" | undefined;
  report() {
    return { ingest: "planes" as const, adapter: { vendor: 1, device: 2, description: "fake" }, lottie: "server" as const, ...(this.codec === undefined ? {} : { codec: this.codec }) };
  }
  close(): void {
    this.closed = true;
  }
}

function factory(name: FrameProvider["name"]): { make: ProviderMake; made: FakeProvider[] } {
  const made: FakeProvider[] = [];
  return {
    made,
    make: async () => {
      const p = new FakeProvider(name);
      made.push(p);
      return p;
    },
  };
}

/** rAF and the clock under the test's control. */
function frames() {
  let now = 0;
  let cb: ((ts: number) => void) | undefined;
  return {
    now: () => now,
    raf: (f: (ts: number) => void) => {
      cb = f;
      return 1;
    },
    cancelRaf: () => {
      cb = undefined;
    },
    /** Time passes with no rAF (a draw taking `ms`). */
    advance(ms: number) {
      now += ms;
    },
    /** One rAF at `ms` later. */
    step(ms = 1000 / 60) {
      now += ms;
      const f = cb;
      cb = undefined;
      f?.(now);
    },
  };
}

/** An audio output whose clock the test moves: it starts at once and plays from context time 1. */
function fakeAudio() {
  const ts = { contextTime: 0, performanceTime: 0 };
  const a: AudioOut & { ts: typeof ts; starts: number[]; stops: number } = {
    ts,
    starts: [],
    stops: 0,
    clock: { getOutputTimestamp: () => ({ ...ts }) },
    async start(_plan: string, sample: number) {
      a.starts.push(sample);
      return 1;
    },
    stop() {
      a.stops++;
    },
    path: () => "worklet",
    onStall: () => () => undefined,
    close: () => undefined,
  };
  return a;
}

function fakeVideo() {
  const v = {
    started: [] as string[],
    stopped: 0,
    time: "0",
    shown: "c1" as string | null,
    async start(t: string) {
      v.started.push(t);
      v.time = t;
    },
    tick() {
      return { time: v.time, shown: v.shown, ended: false };
    },
    stop() {
      v.stopped++;
      return v.time;
    },
    report: () => ({ src: null, notices: [] }),
    close: () => undefined,
  };
  return v satisfies VideoPlaybackLike;
}

/** A fake `<video>` playback that records starts after its close too. */
function trackedVideo() {
  const v = { ...fakeVideo(), closed: false };
  v.close = () => void (v.closed = true);
  return v;
}

async function core(o: { engine?: ProviderMake[]; serverFrames: ProviderMake; audio?: AudioOut; video?: () => VideoPlaybackLike; probe?: CoreOptions["probe"]; session?: ReturnType<typeof fakeSession>; display?: CoreOptions["display"]; sleep?: CoreOptions["sleep"] }): Promise<{ p: PlayerCore; f: ReturnType<typeof frames> }> {
  const f = frames();
  const p = await createPlayer({
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    session: o.session ?? fakeSession(),
    engine: o.engine,
    serverFrames: o.serverFrames,
    audio: o.audio,
    video: o.video ?? (() => fakeVideo()),
    ...f,
    display: o.display ?? displayConstantsFor({ os: "linux", browser: "chromium" }),
    displayIntervalMs: 1000 / 60,
    ...(o.probe === undefined ? {} : { probe: o.probe }),
    ...(o.sleep === undefined ? {} : { sleep: o.sleep }),
  });
  return { p, f };
}

describe("support", () => {
  it("unsupported_lists_every_missing_api", async () => {
    expect(PREVIEW_APIS).toEqual(["webgpu", "webcodecs", "crossOriginIsolated", "audioWorklet", "offscreenCanvas"]);
    expect(missingApis({})).toEqual([...PREVIEW_APIS]);
    const full = {
      navigator: { gpu: {} },
      VideoDecoder: class {},
      AudioDecoder: class {},
      EncodedVideoChunk: class {},
      crossOriginIsolated: true,
      AudioWorkletNode: class {},
      OffscreenCanvas: class {},
      HTMLCanvasElement: { prototype: { transferControlToOffscreen() {} } },
    };
    expect(missingApis(full)).toEqual([]);
    expect(missingApis({ ...full, crossOriginIsolated: false, AudioWorkletNode: undefined })).toEqual(["crossOriginIsolated", "audioWorklet"]);
    // WebCodecs is both halves (video and audio decode); OffscreenCanvas needs the transfer.
    expect(missingApis({ ...full, AudioDecoder: undefined, HTMLCanvasElement: { prototype: {} } })).toEqual(["webcodecs", "offscreenCanvas"]);
    // `mount` refuses with every one of them (Node has none of these APIs) and names the fallback.
    const err = await mount({ canvas: {} as HTMLCanvasElement, rpc: {} as never, projectId: "p1", branch: "main", timeline: "tl1" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(err).toMatchObject({ code: "PREVIEW_UNSUPPORTED", details: { missing: [...PREVIEW_APIS] } });
    expect((err as { fix: string }).fix).toContain("mountFallback");
  });
});

describe("remount and fallback", () => {
  it("compositor_draws_carry_the_plans_caption_requests", async () => {
    // The session answers each plan's caption requests (#860); only a provider that draws
    // captions itself is given them (server frames draw the server's).
    const asked: string[] = [];
    const s = fakeSession();
    const session = { ...s, current: () => ({ ...s.current(), captionRequestsJson: (planJson: string) => (asked.push(planJson), `{"for":${JSON.stringify(JSON.parse(planJson).t)}}`) }) };
    const gpu = factory("compositor");
    const server = factory("serverFrames");
    const { p } = await core({ engine: [gpu.make], serverFrames: server.make, audio: fakeAudio(), session });
    await p.seek("1");
    expect(gpu.made[0]!.draws.map((d) => d.captionsJson)).toEqual(['{"for":"1"}']);
    expect(asked).toEqual([JSON.stringify(planAt("1"))]);
    const other = await core({ engine: [server.make], serverFrames: server.make, audio: fakeAudio(), session });
    await other.p.seek("1");
    expect(server.made[0]!.draws.map((d) => d.captionsJson)).toEqual([undefined]);
    expect(asked).toHaveLength(1);
  });

  it("caption_requests_are_asked_once_per_handle_state_and_plan", async () => {
    const asked: string[] = [];
    const s = fakeSession();
    const handle = { ...s.current(), captionRequestsJson: (planJson: string) => (asked.push(JSON.parse(planJson).t), "{}") };
    let emit!: (e: SessionEvent) => void;
    const session = { ...s, current: () => handle, on: (f: (e: SessionEvent) => void) => ((emit = f), () => undefined) };
    const gpu = factory("compositor");
    const { p } = await core({ engine: [gpu.make], serverFrames: factory("serverFrames").make, audio: fakeAudio(), session });
    await p.seek("1");
    await p.seek("1");
    await p.seek("3/2");
    // A new state asks again for the same plan.
    emit({ type: "applied", epoch: 1, rev: 4 });
    await new Promise((r) => setTimeout(r, 0));
    expect(asked).toEqual(["1", "3/2", "3/2"]);
    expect(gpu.made[0]!.draws.every((d) => d.captionsJson === "{}")).toBe(true);
  });

  it("a_provider_change_redraws_a_paused_picture_only", async () => {
    // `ProviderContext.onChanged` (a late font file landed) reaches the player as `invalidate`.
    let redraw!: () => void;
    const gpu = factory("compositor");
    const f = frames();
    const p = await createPlayer({ projectId: "p1", branch: "main", timeline: "tl1", session: fakeSession(), engine: [gpu.make], serverFrames: factory("serverFrames").make, audio: fakeAudio(), video: () => fakeVideo(), ...f, display: displayConstantsFor({ os: "linux", browser: "chromium" }), displayIntervalMs: 1000 / 60, invalidate: (r) => (redraw = r) });
    await p.seek("1");
    expect(gpu.made[0]!.draws).toHaveLength(1);
    redraw();
    await new Promise((r) => setTimeout(r, 0));
    expect(gpu.made[0]!.draws.map((d) => [d.time, d.playing])).toEqual([["1", false], ["1", false]]);
    await p.close();
    redraw();
    await new Promise((r) => setTimeout(r, 0));
    expect(gpu.made[0]!.draws).toHaveLength(2);
  });

  it("a_provider_change_while_playing_asks_no_extra_draw", async () => {
    let redraw!: () => void;
    const gpu = factory("compositor");
    const f = frames();
    const p = await createPlayer({ projectId: "p1", branch: "main", timeline: "tl1", session: fakeSession(), engine: [gpu.make], serverFrames: factory("serverFrames").make, audio: fakeAudio(), video: () => fakeVideo(), ...f, display: displayConstantsFor({ os: "linux", browser: "chromium" }), displayIntervalMs: 1000 / 60, invalidate: (r) => (redraw = r) });
    p.play();
    await new Promise((r) => setTimeout(r, 0));
    const before = gpu.made[0]!.draws.length;
    // Playback draws the next frame anyway: no draw of its own.
    redraw();
    await new Promise((r) => setTimeout(r, 0));
    expect(gpu.made[0]!.draws).toHaveLength(before);
    await p.close();
  });

  it("draws_carry_the_session_state", async () => {
    // Every new state the session announces bumps the number each later draw carries; errors do not.
    let emit!: (e: SessionEvent) => void;
    const session = { ...fakeSession(), on: (f: (e: SessionEvent) => void) => ((emit = f), () => undefined) };
    const server = factory("serverFrames");
    const { p } = await core({ engine: [server.make], serverFrames: server.make, audio: fakeAudio(), session });
    await p.seek("1");
    emit({ type: "applied", epoch: 1, rev: 4 });
    await new Promise((r) => setTimeout(r, 0));
    emit({ type: "error", error: finErr("REPLAY_FAILED") } as SessionEvent);
    await p.seek("3/2");
    const states = server.made[0]!.draws.map((d) => [d.time, d.state]);
    // The seek, the redraw of the paused picture after the applied record, the next seek.
    expect(states).toEqual([["1", 0], ["1", 1], ["3/2", 1]]);
  });

  it("report_names_the_providers_proxy_codec", async () => {
    // The provider's pool asks for the probed codec (6F Task 24); the player says which, else AV1.
    const compositor = factory("compositor");
    const { p } = await core({ engine: [compositor.make], serverFrames: factory("serverFrames").make, audio: fakeAudio() });
    await p.seek("1");
    expect(p.report().codec).toBe("av1");
    compositor.made[0]!.codec = "h264";
    expect(p.report().codec).toBe("h264");
  });

  it("device_lost_remounts_once_then_fallback", async () => {
    const compositor = factory("compositor");
    const server = factory("serverFrames");
    const { p } = await core({ engine: [compositor.make], serverFrames: server.make, audio: fakeAudio() });
    await p.seek("1");
    expect(compositor.made).toHaveLength(1);
    expect(compositor.made[0]!.draws.map((d) => d.time)).toEqual(["1"]);

    // First loss: the provider is made again and the frame drawn on the new one.
    compositor.made[0]!.lose = true;
    await p.seek("3/2");
    expect(compositor.made).toHaveLength(2);
    expect(compositor.made[0]!.closed).toBe(true);
    expect(compositor.made[1]!.draws.map((d) => d.time)).toEqual(["3/2"]);
    expect(p.report()).toMatchObject({ mode: "engine", provider: "compositor", remounts: 1 });

    // Second loss: no third device; the fallback (server frames, `<video>` playback) takes over.
    compositor.made[1]!.lose = true;
    await p.seek("2");
    expect(compositor.made).toHaveLength(2);
    expect(compositor.made[1]!.closed).toBe(true);
    expect(server.made).toHaveLength(1);
    expect(server.made[0]!.draws.map((d) => d.time)).toEqual(["2"]);
    const r = p.report();
    expect(r).toMatchObject({ mode: "fallback", provider: "serverFrames", remounts: 1 });
    const lost = r.notices.filter((n) => n.code === "GPU_DEVICE_LOST");
    expect(lost.map((n) => n.details)).toEqual([
      { reason: "test", provider: "compositor", then: "remount" },
      { reason: "test", provider: "compositor", then: "fallback" },
    ]);
    await p.close();
    expect(server.made[0]!.closed).toBe(true);
  });

  it("device_lost_remount_that_fails_goes_to_the_fallback", async () => {
    // After a real device loss the new device is usually refused too: the remount fails.
    const compositor = factory("compositor");
    let made = 0;
    const make: ProviderMake = async () => {
      if (++made === 2) throw finErr("GPU_UNAVAILABLE", { reason: "deviceLost" });
      return compositor.make();
    };
    const server = factory("serverFrames");
    const { p } = await core({ engine: [make], serverFrames: server.make, audio: fakeAudio() });
    await p.seek("1");
    compositor.made[0]!.lose = true;
    await p.seek("3/2");
    expect(made).toBe(2);
    expect(server.made).toHaveLength(1);
    expect(server.made[0]!.draws.map((d) => d.time)).toEqual(["3/2"]);
    const r = p.report();
    expect(r).toMatchObject({ mode: "fallback", provider: "serverFrames", remounts: 1 });
    expect(r.notices.map((n) => n.code)).toEqual(["GPU_DEVICE_LOST", "GPU_UNAVAILABLE"]);
    // Later draws still draw.
    await p.seek("2");
    expect(server.made[0]!.draws.map((d) => d.time)).toEqual(["3/2", "2"]);
    await p.close();
  });

  it("close_during_a_failing_remount_stays_closed", async () => {
    const compositor = factory("compositor");
    let refuse!: (e: unknown) => void;
    let made = 0;
    const make: ProviderMake = () => (++made === 1 ? compositor.make() : new Promise((_, no) => (refuse = no)));
    const server = factory("serverFrames");
    const videos: Array<ReturnType<typeof trackedVideo>> = [];
    const { p } = await core({ engine: [make], serverFrames: server.make, audio: fakeAudio(), video: () => (videos.push(trackedVideo()), videos.at(-1)!) });
    p.play();
    compositor.made[0]!.lose = true;
    const seeking = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    await p.close();
    refuse(finErr("GPU_UNAVAILABLE", { reason: "deviceLost" }));
    await seeking;
    await new Promise((r) => setTimeout(r, 0));
    expect({ videos: videos.map((v) => ({ closed: v.closed, starts: v.started })), serverMade: server.made.length, state: p.report().state }).toEqual({ videos: [], serverMade: 0, state: "paused" });
  });

  it("a_device_loss_settling_after_close_starts_nothing", async () => {
    let lose!: () => void;
    let made = 0;
    const held = new FakeProvider("compositor");
    held.draw = (r) => new Promise((_, no) => (lose = () => no(finErr("GPU_DEVICE_LOST", { reason: "test" })), void r));
    const make: ProviderMake = async () => (++made === 1 ? held : new FakeProvider("compositor"));
    const server = factory("serverFrames");
    const { p } = await core({ engine: [make], serverFrames: server.make, audio: fakeAudio() });
    const seeking = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    await p.close();
    lose();
    await seeking;
    await new Promise((r) => setTimeout(r, 0));
    expect({ made, serverMade: server.made.length, lost: p.report().notices.filter((n) => n.code === "GPU_DEVICE_LOST").length }).toEqual({ made: 1, serverMade: 0, lost: 0 });
  });

  it("close_during_the_fallback_switch_stays_closed", async () => {
    const compositor = factory("compositor");
    let arrive!: () => void;
    const server = factory("serverFrames");
    const slowServer: ProviderMake = () => new Promise((ok) => (arrive = () => ok(server.make())));
    const videos: Array<ReturnType<typeof trackedVideo>> = [];
    const { p } = await core({ engine: [compositor.make], serverFrames: slowServer, audio: fakeAudio(), video: () => (videos.push(trackedVideo()), videos.at(-1)!) });
    await p.seek("1");
    compositor.made[0]!.lose = true;
    await p.seek("3/2");
    p.play();
    compositor.made[1]!.lose = true;
    const seeking = p.seek("2");
    await new Promise((r) => setTimeout(r, 0));
    await p.close();
    arrive();
    await seeking;
    await new Promise((r) => setTimeout(r, 0));
    // What arrived after the close is closed; nothing plays.
    expect(server.made.map((x) => x.closed)).toEqual([true]);
    expect(server.made[0]!.draws).toEqual([]);
    expect(videos.map((v) => ({ closed: v.closed, starts: v.started }))).toEqual(videos.length === 0 ? [] : [{ closed: true, starts: [] }]);
  });

  it("init_failure_detaches_everything_it_attached", async () => {
    const session = fakeSession();
    let listening = 0;
    session.on = () => (listening++, () => void listening--);
    const audio = fakeAudio();
    let stalls = 0;
    audio.onStall = () => (stalls++, () => void stalls--);
    let probeClosed = false;
    const failing: ProviderMake = async () => {
      throw finErr("GPU_UNAVAILABLE", { reason: "noAdapter" });
    };
    await expect(core({ engine: [failing], serverFrames: factory("serverFrames").make, audio, session, probe: () => ({ insert: () => undefined, close: () => void (probeClosed = true) }) })).rejects.toMatchObject({ code: "GPU_UNAVAILABLE" });
    expect({ listening, stalls, probeClosed }).toEqual({ listening: 0, stalls: 0, probeClosed: true });
  });

  it("fallback_reports_absent_layers", async () => {
    const server = factory("serverFrames");
    const video = fakeVideo();
    const { p, f } = await core({ serverFrames: server.make, video: () => video });
    const seen: unknown[] = [];
    p.on("notice", (n) => seen.push(n));
    expect(p.report()).toMatchObject({ mode: "fallback", provider: "serverFrames", audioPath: "videoElement" });
    p.play();
    await Promise.resolve();
    expect(video.started).toEqual(["0"]);
    video.time = "1/2";
    f.step();
    const absent = p.report().notices.filter((n) => n.code === "LAYER_UNAVAILABLE");
    // The `<video>` shows the clip itself: what it cannot draw is every other layer and the clip's effects.
    expect(absent.map((n) => n.details)).toEqual([
      { reason: "noCompositor", item: "c1", kind: "clip", part: "effects", drawn: true },
      { reason: "noCompositor", item: "img1", kind: "image" },
      { reason: "noCompositor", item: "g1", kind: "graphic" },
      { reason: "noCompositor", item: "cap1", kind: "caption" },
    ]);
    expect(seen).toHaveLength(absent.length);
    // Once per item: later ticks add nothing.
    f.step();
    expect(p.report().notices.filter((n) => n.code === "LAYER_UNAVAILABLE")).toHaveLength(4);
    // Pausing stops the element and shows its time from the server; a seek scrubs the same way.
    p.pause();
    expect(video.stopped).toBe(1);
    await p.seek("1");
    expect(server.made[0]!.draws.map((d) => d.time)).toEqual(["1/2", "1"]);
    await p.close();
  });
});

describe("engine playback", () => {
  it("plays_to_end_frames_in_order", async () => {
    const compositor = factory("compositor");
    const audio = fakeAudio();
    const { p, f } = await core({ engine: [compositor.make], serverFrames: factory("serverFrames").make, audio });
    const drawn: number[] = [];
    p.on("frame", (e) => drawn.push((e as { frame: number }).frame));
    p.play();
    await new Promise((r) => setTimeout(r, 0));
    expect(audio.starts).toEqual([0]);
    // The audio clock runs 2.2 s from context time 1: the scheduler follows it to the end.
    for (let i = 0; i <= 140; i++) {
      audio.ts.contextTime = 1 + i / 60;
      audio.ts.performanceTime = f.now();
      f.step();
      await Promise.resolve();
    }
    await new Promise((r) => setTimeout(r, 0));
    expect(drawn.length).toBeGreaterThan(30);
    expect(drawn).toEqual([...drawn].sort((a, b) => a - b));
    expect(drawn.at(-1)).toBe(59);
    expect(p.report().state).toBe("ended");
    expect(audio.stops).toBe(1);
    await p.close();
  });

  it("the_audio_sides_re_anchor_reaches_the_scheduler_until_close", async () => {
    // #810: a resume of the context or an output-device change re-anchors the audio clock.
    const audio = fakeAudio();
    const subs = new Set<() => void>();
    const out: AudioOut = { ...audio, onReanchor: (g) => (subs.add(g), () => void subs.delete(g)) };
    const reanchor = vi.spyOn(Scheduler.prototype, "reanchor");
    try {
      const { p } = await core({ engine: [factory("compositor").make], serverFrames: factory("serverFrames").make, audio: out });
      expect(subs.size).toBe(1);
      for (const g of subs) g();
      expect(reanchor).toHaveBeenCalledTimes(1);
      await p.close();
      expect(subs.size).toBe(0);
    } finally {
      reanchor.mockRestore();
    }
  });
});

describe("late frames", () => {
  it("late_frame_flagged_and_due_time_in_its_event", async () => {
    // The first playing draw waits (a provider fetching); the clock moves past its due time.
    let release: () => void = () => undefined;
    const gate = new Promise<void>((r) => (release = r));
    class Slow extends FakeProvider {
      override async draw(r: DrawRequest): Promise<Drawn> {
        if (r.playing && this.draws.filter((d) => d.playing).length === 0) await gate;
        return super.draw(r);
      }
    }
    const audio = fakeAudio();
    const { p, f } = await core({ engine: [async () => new Slow("compositor")], serverFrames: factory("serverFrames").make, audio });
    const events: Array<{ frame: number; late: boolean; due?: number; at: number }> = [];
    p.on("frame", (e) => events.push({ ...(e as { frame: number; late: boolean; due?: number }), at: f.now() }));
    p.play();
    await new Promise((r) => setTimeout(r, 0));
    const tick = async (ms?: number) => {
      audio.ts.contextTime = 1 + f.now() / 1000;
      audio.ts.performanceTime = f.now();
      f.step(ms);
      // Every draw a tick asks lands before the next tick (no fake time passes meanwhile).
      await new Promise((r) => setTimeout(r, 0));
    };
    for (let i = 0; i < 3; i++) await tick();
    await tick(200);
    release();
    await new Promise((r) => setTimeout(r, 0));
    for (let i = 0; i < 5; i++) await tick();
    await new Promise((r) => setTimeout(r, 0));
    // Every playing draw names its due time (when the scheduler put it on the glass).
    expect(events.length).toBeGreaterThan(1);
    expect(events.every((e) => typeof e.due === "number")).toBe(true);
    const [first, ...rest] = events;
    // The waited draw landed after its due time; the others by it.
    expect(first).toMatchObject({ late: true });
    expect(first!.at).toBeGreaterThan(first!.due!);
    expect(rest.every((e) => e.late === false && e.at <= e.due!)).toBe(true);
    expect(p.report().frames.late).toBe(1);
    await p.close();
  });
});

describe("the canvas hold (spec 6 §30.7)", () => {
  /**
   * macOS's row: the canvas lags the probe by a refresh, or by none when the worker drew before
   * the first vsync after rAF. A playing draw is sent so it commits just after that vsync.
   * `work(r)`: the worker's own time for a draw (`Drawn.workMs`); `pickupMs`: the reply's hop back
   * and main-thread pickup on top of it, which the fake clock also runs through.
   */
  async function held(o: { work?: (r: DrawRequest) => number; pickupMs?: number } = {}) {
    const audio = fakeAudio();
    const slept: Array<{ ms: number; go: () => void }> = [];
    let sink: Parameters<NonNullable<CoreOptions["probe"]>>[0] | undefined;
    const inserted: Array<[number, number]> = [];
    const clock = { advance: (_ms: number) => undefined as void, now: () => 0 };
    const made: FakeProvider[] = [];
    class Timed extends FakeProvider {
      override async draw(r: DrawRequest): Promise<Drawn> {
        const workMs = o.work?.(r) ?? 0;
        clock.advance(workMs + (o.pickupMs ?? 0));
        return { ...(await super.draw(r)), workMs };
      }
    }
    // A session whose plan and state the test can move (`bump`).
    let version = 0;
    let emit: ((e: SessionEvent) => void) | undefined;
    const base = fakeSession();
    const session = { ...base, current: () => ({ ...base.current(), frameJson: (_tl: string, t: string) => JSON.stringify({ ...planAt(t), version }) }), on: (f: (e: SessionEvent) => void) => ((emit = f), () => undefined) };
    const { p, f } = await core({
      engine: [async () => (made.push(new Timed("compositor")), made.at(-1)!)],
      serverFrames: factory("serverFrames").make,
      audio,
      session,
      display: displayConstantsFor({ os: "macos", browser: "chromium" }),
      sleep: (ms) => new Promise<void>((go) => slept.push({ ms, go })),
      probe: (s) => ((sink = s), { insert: (id) => void inserted.push([id, clock.now()]), close: () => undefined }),
    });
    clock.advance = (ms) => f.advance(ms);
    clock.now = () => f.now();
    const events: Array<{ frame: number; raf?: number; holdUntil?: number; due?: number }> = [];
    p.on("frame", (e) => events.push(e as (typeof events)[number]));
    const settle = () => new Promise((r) => setTimeout(r, 0));
    const tick = async (contextTime?: number) => {
      audio.ts.contextTime = contextTime ?? 1 + f.now() / 1000;
      audio.ts.performanceTime = f.now();
      f.step();
      await settle();
    };
    const draws = () => made[0]!.draws;
    /** Plays, measures the probe (23 ms after its rAF), then ticks until a playing draw is held. */
    const untilHeld = async () => {
      p.play();
      await settle();
      await tick();
      const [id, at] = inserted[0]!;
      sink!.presented(id, at + 23);
      // The next rAF that asks a new frame (30 fps on 60 Hz: every other one).
      for (let i = 0; i < 4 && slept.length === 0; i++) await tick();
      expect(slept).toHaveLength(1);
      return f.now();
    };
    const bump = () => {
      version++;
      emit!({ type: "applied", epoch: 1, rev: version + 1 });
    };
    return { p, f, slept, events, tick, settle, draws, untilHeld, bump };
  }
  const HOLD = 23 + 0.54 - 1000 / 60 + 1; // rAF + the probe's composite − one refresh + the margin

  it("a_playing_draw_waits_until_the_hold_and_a_scrub_does_not", async () => {
    const h = await held();
    await h.p.seek("1/2");
    expect(h.slept).toEqual([]);
    expect(h.draws()).toHaveLength(1);
    const raf = await h.untilHeld();
    const sent = h.draws().length;
    // Whole ms, rounded up (`setTimeout` truncates).
    expect(h.slept[0]!.ms).toBe(Math.ceil(HOLD));
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws()).toHaveLength(sent + 1);
    const e = h.events.at(-1)!;
    expect(e.raf).toBe(raf);
    expect(e.holdUntil).toBeCloseTo(raf + HOLD, 9);
    // Due two refreshes after the held vsync, plus scan-out to mid-panel and panel response.
    expect(e.due! - e.holdUntil!).toBeCloseTo((2.5 * 1000) / 60 + 5 - 1, 9);
    await h.p.close();
  });

  it("the_send_moves_ahead_by_the_workers_fastest_recent_draw_not_the_reply", async () => {
    // Playing draws take 9, 5, 7 ms in the worker, each reply picked up 6 ms later still (a busy
    // main thread): the send moves ahead by the worker's fastest, 5 ms, never by 11. A scrub's
    // 1 ms draw is not a playing one and does not count.
    const times = [9, 5, 7];
    let n = 0;
    const h = await held({ work: (r) => (r.playing ? times[n++ % times.length]! : 1), pickupMs: 6 });
    await h.p.seek("1/2");
    // Three unheld playing draws (before the probe is measured) set the estimate.
    h.p.play();
    await h.settle();
    for (let i = 0; i < 8 && n < 3; i++) await h.tick();
    expect(n).toBe(3);
    const raf = await h.untilHeld();
    expect(h.slept[0]!.ms).toBe(Math.ceil(raf + HOLD - 5 - h.f.now()));
    await h.p.close();
  });

  it("a_rAF_during_the_hold_draws_nothing_and_is_counted_busy", async () => {
    const h = await held();
    await h.untilHeld();
    const sent = h.draws().length;
    const busy = h.p.report().frames.busy;
    for (let i = 0; i < 3; i++) await h.tick();
    expect(h.slept).toHaveLength(1);
    expect(h.draws()).toHaveLength(sent);
    // At 30 fps on 60 Hz, at least one of those rAFs asked a new frame and found the draw held.
    expect(h.p.report().frames.busy).toBeGreaterThan(busy);
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws()).toHaveLength(sent + 1);
    await h.p.close();
  });

  it("the_plan_and_state_are_read_after_the_hold", async () => {
    const h = await held();
    await h.untilHeld();
    const drawn = h.draws().length;
    // An edit lands during the hold: the held draw carries the new plan and state.
    h.bump();
    const state = h.draws().at(-1)!.state ?? 0;
    h.slept[0]!.go();
    await h.settle();
    const d = h.draws().slice(drawn);
    expect(d).toHaveLength(1);
    expect(JSON.parse(d[0]!.planJson).version).toBe(1);
    expect(d[0]!.state).toBe(state + 1);
    await h.p.close();
  });

  it("a_draw_asked_during_the_hold_stands_the_held_one_down", async () => {
    const h = await held();
    await h.untilHeld();
    const drawn = h.draws().length;
    // A seek while the playing draw is held: it draws its own frame, and the held one never does.
    await h.p.seek("1");
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws().slice(drawn).map((d) => d.time)).toEqual(["1"]);
    await h.p.close();
  });

  it("the_end_during_the_hold_stands_the_held_one_down", async () => {
    const h = await held();
    await h.untilHeld();
    const drawn = h.draws().length;
    // The audio clock passes the 2 s timeline's end on a rAF during the hold: the end draws the last frame.
    await h.tick(10);
    expect(h.p.report().state).toBe("ended");
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws().slice(drawn).map((d) => [d.frame, d.playing])).toEqual([[59, false]]);
    await h.p.close();
  });

  it("a_pause_during_the_hold_lets_the_held_draw_go_out", async () => {
    // An engine pause asks no draw: the held one is still the latest asked, and goes out as a
    // playing draw, as an in-flight one lands after a pause.
    const h = await held();
    await h.untilHeld();
    const drawn = h.draws().length;
    h.p.pause();
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws().slice(drawn).map((d) => d.playing)).toEqual([true]);
    await h.p.close();
  });

  it("a_close_during_the_hold_sends_nothing", async () => {
    const h = await held();
    await h.untilHeld();
    const drawn = h.draws().length;
    await h.p.close();
    h.slept[0]!.go();
    await h.settle();
    expect(h.draws()).toHaveLength(drawn);
  });
});

describe("a draw the provider's close ends", () => {
  /** A provider whose draw of time "1", asked before any other, hangs until it is closed, then fails as a closed one's. */
  class ClosesHanging extends FakeProvider {
    #onClose: Array<() => void> = [];
    /** Every draw asked of it, the hanging one too. */
    asked = 0;
    override async draw(r: DrawRequest): Promise<Drawn> {
      this.asked++;
      if (r.time === "1" && this.draws.length === 0 && !this.closed) {
        await new Promise<void>((ok) => this.#onClose.push(ok));
        throw finErr("INTERNAL", { where: "compositorProvider" });
      }
      return super.draw(r);
    }
    override close(): void {
      super.close();
      for (const ok of this.#onClose.splice(0)) ok();
    }
  }

  it("a_close_is_no_notice", async () => {
    const made: ClosesHanging[] = [];
    const { p } = await core({ engine: [async () => (made.push(new ClosesHanging("compositor")), made.at(-1)!)], serverFrames: factory("serverFrames").make, audio: fakeAudio() });
    const seek = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    await p.close();
    await seek;
    expect(p.report().notices.filter((n) => n.code === "INTERNAL")).toEqual([]);
    // Not sent again, to it or to another.
    expect(made.map((m) => m.asked)).toEqual([1]);
  });

  it("a_seek_while_the_remount_is_pending_is_the_frame_shown_last", async () => {
    // Paused: seek("1") finds the device lost; seek("3/2") comes while the new provider is made.
    const made: FakeProvider[] = [];
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const make: ProviderMake = async () => {
      if (made.length > 0) await gate;
      made.push(new FakeProvider("compositor"));
      return made.at(-1)!;
    };
    const { p } = await core({ engine: [make], serverFrames: factory("serverFrames").make, audio: fakeAudio() });
    const shown: string[] = [];
    p.on("frame", (e) => shown.push((e as { time: string }).time));
    made[0]!.lose = true;
    const first = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    const second = p.seek("3/2");
    await new Promise((r) => setTimeout(r, 0));
    release();
    await Promise.all([first, second]);
    await new Promise((r) => setTimeout(r, 0));
    expect(made).toHaveLength(2);
    expect(made[1]!.draws.map((d) => d.time)).toEqual(["3/2"]);
    expect(shown.at(-1)).toBe("3/2");
    await p.close();
  });

  it("of_two_draws_both_lost_only_the_newer_is_sent_again", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    class LosesHeld extends FakeProvider {
      override async draw(r: DrawRequest): Promise<Drawn> {
        if (this.lose) {
          await gate;
          throw finErr("GPU_DEVICE_LOST", { reason: "test" });
        }
        return super.draw(r);
      }
    }
    const made: LosesHeld[] = [];
    const { p } = await core({ engine: [async () => (made.push(new LosesHeld("compositor")), made.at(-1)!)], serverFrames: factory("serverFrames").make, audio: fakeAudio() });
    const shown: string[] = [];
    p.on("frame", (e) => shown.push((e as { time: string }).time));
    made[0]!.lose = true;
    const first = p.seek("1");
    const second = p.seek("3/2");
    await new Promise((r) => setTimeout(r, 0));
    release();
    await Promise.all([first, second]);
    await new Promise((r) => setTimeout(r, 0));
    expect(made).toHaveLength(2);
    expect(made[1]!.draws.map((d) => d.time)).toEqual(["3/2"]);
    expect(shown.at(-1)).toBe("3/2");
    // One loss reported, though both draws met it.
    expect(p.report().notices.filter((n) => n.code === "GPU_DEVICE_LOST")).toHaveLength(1);
    await p.close();
  });

  it("a_draw_held_across_a_device_loss_never_covers_a_newer_frame", async () => {
    const made: ClosesHanging[] = [];
    const { p } = await core({ engine: [async () => (made.push(new ClosesHanging("compositor")), made.at(-1)!)], serverFrames: factory("serverFrames").make, audio: fakeAudio() });
    const shown: string[] = [];
    p.on("frame", (e) => shown.push((e as { time: string }).time));
    const held = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    // Another draw finds the device lost: the provider is closed and made again.
    made[0]!.lose = true;
    await p.seek("3/2");
    await held;
    await new Promise((r) => setTimeout(r, 0));
    expect(made).toHaveLength(2);
    // The held draw is older than the seek drawn on the new provider: it is not sent again (it
    // would cover 3/2 with 1), and its error is not logged.
    expect(made[1]!.draws.map((d) => d.time)).toEqual(["3/2"]);
    expect(shown.at(-1)).toBe("3/2");
    expect(p.report().notices.filter((n) => n.code === "INTERNAL")).toEqual([]);
    await p.close();
  });
});

describe("draws of playback", () => {
  /** A provider whose draws of a time are held until released, so a tick finds that frame not shown. */
  class Held extends FakeProvider {
    readonly gates: Array<() => void> = [];
    hold = false;
    override async draw(r: DrawRequest): Promise<Drawn> {
      if (this.hold) await new Promise<void>((ok) => this.gates.push(ok));
      return super.draw(r);
    }
  }

  it("a_seek_while_playing_and_a_waiting_tick_draw_as_playback", async () => {
    // After a seek during playback the scheduler waits for the audio (its clock is before the
    // start): those draws are playback, never a paused picture's long font wait.
    const made: Held[] = [];
    const audio = fakeAudio();
    const { p, f } = await core({ engine: [async () => (made.push(new Held("compositor")), made.at(-1)!)], serverFrames: factory("serverFrames").make, audio });
    p.play();
    await new Promise((r) => setTimeout(r, 0));
    const g = made[0]!;
    const from = g.draws.length;
    g.hold = true;
    const seek = p.seek("1");
    await new Promise((r) => setTimeout(r, 0));
    f.step();
    // Its audio clock is before the start: the scheduler waits.
    expect(p.report().state).toBe("waiting");
    g.hold = false;
    for (const ok of g.gates.splice(0)) ok();
    await seek;
    await new Promise((r) => setTimeout(r, 0));
    const after = g.draws.slice(from);
    expect(after.map((d) => d.time)).toEqual(["1", "1"]);
    expect(after.every((d) => d.playing)).toBe(true);
    await p.close();
  });

  it("a_stalled_tick_draws_as_playback", async () => {
    const made: Held[] = [];
    let stall!: (n: { code: string; message: string }) => void;
    const audio = { ...fakeAudio(), onStall: (fn: typeof stall) => ((stall = fn), () => undefined) };
    const { p, f } = await core({ engine: [async () => (made.push(new Held("compositor")), made.at(-1)!)], serverFrames: factory("serverFrames").make, audio: audio as unknown as AudioOut });
    p.play();
    await new Promise((r) => setTimeout(r, 0));
    const g = made[0]!;
    const tick = async () => {
      audio.ts.contextTime = 1 + f.now() / 1000;
      audio.ts.performanceTime = f.now();
      f.step();
      await Promise.resolve();
    };
    // One playing draw held; the ticks after it move the scheduler past the frame it draws.
    g.hold = true;
    for (let i = 0; i < 6; i++) await tick();
    g.hold = false;
    stall({ code: "AUDIO_STALLED", message: "stalled" });
    for (const ok of g.gates.splice(0)) ok();
    await new Promise((r) => setTimeout(r, 0));
    const from = g.draws.length;
    // The stalled tick shows the last frame it reached, not shown yet: drawn as playback.
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    expect(p.report().state).toBe("stalled");
    const after = g.draws.slice(from);
    expect(after.length).toBeGreaterThan(0);
    expect(after.every((d) => d.playing)).toBe(true);
    await p.close();
  });
});

describe("presentation probe", () => {
  it("probe_reaches_the_scheduler_and_closes_with_the_player", async () => {
    const inserted: number[] = [];
    let sink: Parameters<NonNullable<CoreOptions["probe"]>>[0] | undefined;
    let closed = false;
    const { p, f } = await core({
      engine: [factory("compositor").make],
      serverFrames: factory("serverFrames").make,
      audio: fakeAudio(),
      probe: (s) => {
        sink = s;
        return { insert: (id) => void inserted.push(id), close: () => void (closed = true) };
      },
    });
    f.step();
    expect(inserted).toEqual([0]);
    sink!.presented(0, f.now() + 7);
    expect(p.report().scheduler?.probes).toBe(1);
    await p.close();
    expect(closed).toBe(true);
  });

  it("page_clock_probe_wires_element_timing", () => {
    const spans: Array<{ attrs: Record<string, string>; removed: boolean }> = [];
    const document = {
      createElement: () => {
        const el = { attrs: {} as Record<string, string>, removed: false, style: {}, textContent: "", setAttribute: (k: string, v: string) => void (el.attrs[k] = v), remove: () => void (el.removed = true) };
        spans.push(el);
        return el;
      },
      body: { append: () => undefined },
    };
    let fire: ((list: { getEntries(): unknown[] }) => void) | undefined;
    let disconnected = false;
    class PerformanceObserver {
      constructor(cb: (list: { getEntries(): unknown[] }) => void) {
        fire = cb;
      }
      observe(): void {}
      disconnect(): void {
        disconnected = true;
      }
    }
    const clock = pageClock({ document, PerformanceObserver, requestAnimationFrame: () => 1, cancelAnimationFrame: () => undefined, performance: { now: () => 0 }, navigator: { userAgent: "Mozilla/5.0 (X11; Linux x86_64) Chrome/140.0" } } as never);
    const got: Array<[number, number]> = [];
    const host = clock.probe!({ presented: (id, t) => void got.push([id, t]), unusable: () => undefined });
    host.insert(3);
    expect(spans[0]!.attrs.elementtiming).toBe("fin-probe-3");
    fire!({ getEntries: () => [{ identifier: "fin-probe-3", presentationTime: 42 }] });
    expect(got).toEqual([[3, 42]]);
    host.insert(4);
    host.close();
    expect(disconnected).toBe(true);
    expect(spans.every((s) => s.removed)).toBe(true);
  });
});

describe("render worker", () => {
  it("remote_provider_draws_in_the_worker_and_calls_back", async () => {
    const { port1, port2 } = new MessageChannel();
    const made: Array<{ ctx: ProviderContext; p: FakeProvider }> = [];
    serveRenderWorker(port2 as unknown as MessagePort, {
      providers: {
        serverFrames: async (ctx) => {
          const p = new FakeProvider("serverFrames");
          made.push({ ctx, p });
          await ctx.rpc.mediaPreviewFrames({ projectId: ctx.projectId, timeline: ctx.timeline, at: ["0"] });
          return p;
        },
      },
      surface: () => ({ width: 640, height: 360, show: () => undefined }),
    });
    const calls: unknown[] = [];
    const rpc = {
      mediaPreviewFrames: async (p: unknown) => {
        calls.push(p);
        return { frames: [] };
      },
    };
    const client = new RenderWorkerClient(port1 as unknown as MessagePort, rpc as never);
    try {
      expect(await client.providers()).toEqual(["serverFrames"]);
      // A provider this worker does not have is the caller's mistake, not a missing browser API.
      await expect(client.provider("compositor", { projectId: "p1", branch: "main", timeline: "tl1", fps: "30" })).rejects.toMatchObject({ code: "INTERNAL", details: { provider: "compositor" } });
      const remote = await client.provider("serverFrames", { projectId: "p1", branch: "main", timeline: "tl1", fps: "30" });
      expect(calls).toEqual([{ projectId: "p1", timeline: "tl1", at: ["0"] }]);
      const d = await remote.draw({ seq: 1, tick: 1, time: "1", frame: 30, planJson: "{}", dragging: false, playing: false });
      // The worker times its own draw (the canvas hold's send-ahead).
      expect(d).toEqual({ seq: 1, time: "1", frame: 30, stale: false, skipped: [], workMs: expect.any(Number) });
      expect(d.workMs).toBeGreaterThanOrEqual(0);
      expect(made[0]!.p.draws).toHaveLength(1);
      made[0]!.p.lose = true;
      await expect(remote.draw({ seq: 2, tick: 2, time: "2", frame: 60, planJson: "{}", dragging: false, playing: false })).rejects.toMatchObject({ code: "GPU_DEVICE_LOST" });
      remote.close();
      await new Promise((r) => setTimeout(r, 10));
      expect(made[0]!.p.closed).toBe(true);
    } finally {
      client.close();
      port1.close();
    }
  });
});
