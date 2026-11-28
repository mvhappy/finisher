import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DecoderPool, type PoolEvent, type PoolOptions } from "../src/decode/pool.ts";
import { FakeCaps, FakeDecodeRpc, FakeDecoder, FakeDemux, FakeFrame, FakeFrames, GOP, log, resetFakes, SAMPLES, settle } from "./support/fake-decode.ts";

const T = (frame: number) => ({ num: frame, den: 30 });

function setup(extra: Partial<PoolOptions> = {}) {
  const rpc = new FakeDecodeRpc();
  const caps = new FakeCaps();
  const events: PoolEvent[] = [];
  const clock = { t: 1_000 };
  const supported = new Set<string>(["av01.0.08M.08", "avc1.640028"]);
  const pool = new DecoderPool({
    rpc,
    caps,
    projectId: "p1",
    codec: "av1",
    now: () => clock.t,
    onEvent: (e) => events.push(e),
    createDecoder: (init) => new FakeDecoder(init),
    createChunk: (init) => ({ timestamp: init.timestamp, type: init.type }),
    createDemux: (len, key) => new FakeDemux(len, key),
    createSourceFrames: () => new FakeFrames(),
    isConfigSupported: async (c) => ({ supported: supported.has(c.codec) }),
    ...extra,
  });
  return { rpc, caps, pool, events, clock, supported };
}

beforeEach(() => resetFakes());
afterEach(() => vi.useRealTimers());

describe("DecoderPool", () => {
  it("decodes from the keyframe at or before the target and answers the target's frame", async () => {
    const { pool, rpc } = setup();
    const a = await pool.seek("a1", T(20));
    expect(a.index).toBe(20);
    expect(a.stale).toBe(false);
    expect((a.frame as FakeFrame).timestamp).toBe(20);
    expect(rpc.proxyCalls).toEqual([{ projectId: "p1", asset: "a1", tier: "1080", codec: "av1", wait: false }]);
    const d = FakeDecoder.all[0]!;
    // The GOP of frame 20 starts at 15: decoding starts there, as a key chunk.
    expect(d.decoded[0]).toBe(15);
    expect(log).toContain("d0:decode 15k");
    expect(d.decoded).toContain(20);
    expect(d.config).toMatchObject({ codec: "av01.0.08M.08", codedWidth: 960, codedHeight: 540, optimizeForLatency: false });
    // Frame 21 was decoded ahead and comes from the ring: no reset, no second decode of it.
    const b = await pool.seek("a1", T(21));
    expect((b.frame as FakeFrame).timestamp).toBe(21);
    expect(log.filter((l) => l === "d0:reset" || l === "d0:configure")).toEqual(["d0:configure"]);
    expect(d.decoded.filter((x) => x === 21)).toHaveLength(1);
    pool.close();
  });

  it("seek_cancels_older_decodes", async () => {
    const { pool, caps } = setup();
    await pool.seek("a1", T(0)); // opens the lane: moov and table read
    FakeDecoder.hold = true;
    const first = pool.seek("a1", T(50));
    await settle();
    const d = FakeDecoder.all[0]!;
    expect(d.decoded).toContain(50); // the older seek is queued in the decoder
    // The newer seek's GOP is fetched slowly: the older decode is not reset before it is queued.
    let open!: () => void;
    caps.gate = () => new Promise<void>((r) => (open = r));
    const second = pool.seek("a1", T(100));
    await settle();
    expect(log.at(-1)).not.toBe("d0:reset");
    open();
    caps.gate = undefined;
    await settle();
    const i = log.lastIndexOf("d0:reset");
    expect(i).toBeGreaterThan(log.indexOf("d0:decode 50"));
    expect(log.slice(i + 1, i + 3)).toEqual(["d0:configure", "d0:decode 90k"]);
    d.release();
    const [a, b] = await Promise.all([first, second]);
    // The older seek gives no frame of its own: it was cancelled, and says so.
    expect(a.stale).toBe(true);
    expect(a.reason).toBe("superseded");
    expect((b.frame as FakeFrame).timestamp).toBe(100);
    expect(b.stale).toBe(false);
    // Frame 50 was never output: the reset dropped it.
    expect(d.decoded.filter((x) => x === 50)).toHaveLength(1);
    pool.close();
  });

  it("fast_drag_uses_540", async () => {
    const { pool, rpc, clock } = setup();
    const tiers: string[] = [];
    // A drag at 10 s of timeline per second: the 540 proxy.
    await pool.seek("a1", T(0), { dragging: true });
    clock.t += 100;
    tiers.push((await pool.seek("a1", T(30), { dragging: true })).tier!);
    clock.t += 100;
    tiers.push((await pool.seek("a1", T(60), { dragging: true })).tier!);
    // Slow (1 s per second): back to 1080.
    clock.t += 1000;
    tiers.push((await pool.seek("a1", T(90), { dragging: true })).tier!);
    // Not dragging: 1080.
    clock.t += 10;
    tiers.push((await pool.seek("a1", T(10))).tier!);
    expect(tiers).toEqual(["540", "540", "1080", "1080"]);
    expect(rpc.proxyCalls.filter((c) => c.tier === "540")).toHaveLength(1);
    // While dragging the decoder is configured for latency.
    const d540 = FakeDecoder.all.find((d) => d.configs.some((c) => c.optimizeForLatency === true));
    expect(d540).toBeDefined();
    pool.close();
  });

  it("fast_drag_uses_540 when 1080 is not ready", async () => {
    const { pool, rpc } = setup();
    rpc.answer = (p) => (p.tier === "1080" ? { making: "job-1080" } : "ready");
    const a = await pool.seek("a1", T(40));
    expect(a.tier).toBe("540");
    expect(a.index).toBe(40);
    expect(a.stale).toBe(false);
    pool.close();
  });

  it("last_good_frame_kept", async () => {
    const { pool, events } = setup();
    const good = await pool.seek("a1", T(10));
    const shown = good.frame as FakeFrame;
    expect(shown.timestamp).toBe(10);
    // Seeks far ahead: frame 10 stays pinned while shown, then goes back to its ring.
    for (const f of [40, 70, 100]) await pool.seek("a1", T(f));
    // A decode that fails keeps the last good frame up and reports it.
    FakeDecoder.failDecodeOf = "av01";
    const bad = await pool.seek("a1", T(5));
    expect(bad.stale).toBe(true);
    expect(bad.reason).toBe("error");
    expect((bad.frame as FakeFrame).timestamp).toBe(100);
    expect((bad.frame as FakeFrame).closed).toBe(false);
    expect(events.some((e) => e.type === "notice" && e.notice.code === "DECODE_FAILED")).toBe(true);
    // The earlier shown frame was released when a newer one replaced it.
    expect(shown.closed).toBe(true);
    // A new decoder takes over at the next seek.
    FakeDecoder.failDecodeOf = undefined;
    const again = await pool.seek("a1", T(6));
    expect((again.frame as FakeFrame).timestamp).toBe(6);
    expect(again.stale).toBe(false);
    pool.close();
    expect((again.frame as FakeFrame).closed).toBe(true);
  });

  it("last_good_frame_kept while the proxy is being made, then retried on the job's end", async () => {
    const { pool, rpc, events } = setup();
    const first = await pool.seek("a1", T(3));
    expect(first.stale).toBe(false);
    // Another asset whose proxies are both being made: no frame, a notice, the job watched.
    rpc.answer = (p) => (p.asset === "a2" ? { making: `job-${p.tier}` } : "ready");
    const waiting = await pool.seek("a2", T(3));
    expect(waiting).toMatchObject({ frame: null, stale: true, reason: "proxyUnavailable" });
    const notice = events.find((e) => e.type === "notice");
    expect(notice).toMatchObject({ type: "notice", notice: { code: "PROXY_UNAVAILABLE", details: { asset: "a2" } } });
    await settle();
    expect(rpc.watchCalls.flat().sort()).toEqual(["job-1080", "job-540"]);
    // The 1080 job ends: the pool asks again and says the asset is ready.
    rpc.answer = () => "ready";
    rpc.jobState("job-1080", "running");
    rpc.jobState("job-1080", "succeeded");
    await settle();
    expect(events.some((e) => e.type === "proxyReady" && e.asset === "a2" && e.tier === "1080")).toBe(true);
    const ready = await pool.seek("a2", T(3));
    expect(ready.stale).toBe(false);
    expect(ready.tier).toBe("1080");
    // The first asset's last good frame is untouched by the second's wait.
    expect((first.frame as FakeFrame).closed).toBe(false);
    pool.close();
  });

  it("h264_configure_or_decode_failure_falls_back_to_av1", async () => {
    // Configure: the browser does not take the H.264 config.
    {
      const { pool, rpc, supported, events } = setup({ codec: "h264" });
      rpc.serverCodec = "h264";
      supported.delete("avc1.640028");
      const a = await pool.seek("a1", T(12));
      expect(a.stale).toBe(false);
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined, "av1"]);
      expect(pool.report().codecFallback).toEqual([{ asset: "a1", tier: "1080", from: "h264", reason: "configure" }]);
      expect(events.some((e) => e.type === "codecFallback")).toBe(true);
      // The asset stays on AV1 for every tier from then on (a fast drag opens the 540 one).
      await pool.seek("a1", T(13), { dragging: true });
      expect(rpc.proxyCalls.at(-1)).toMatchObject({ tier: "540", codec: "av1" });
      pool.close();
    }
    resetFakes();
    // Decode: it configures, but the first decode fails before any output.
    {
      const { pool, rpc } = setup({ codec: "h264" });
      rpc.serverCodec = "h264";
      FakeDecoder.failDecodeOf = "avc1";
      const a = await pool.seek("a1", T(12));
      expect(a.stale).toBe(false);
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined, "av1"]);
      // The report names the open entries' codec, not the preference.
      expect(pool.report()).toMatchObject({ codec: "av1", codecFallback: [{ asset: "a1", from: "h264", reason: "decode" }] });
      pool.close();
    }
  });

  it("h264_with_no_server_encoder_falls_back_to_av1", async () => {
    // A client that decodes H.264 in hardware, on a server with no H.264 encoder (a Linux server):
    // it names no codec, so the server's own AV1 proxy is taken and nothing falls back. A server
    // that still refuses H.264 for the request (`encodeRefusal`) sends the asset to AV1 (6F Task 24).
    {
      const { pool, rpc } = setup({ codec: "h264" });
      rpc.answer = (p) => (p.codec === "h264" ? { error: { code: "CODEC_UNAVAILABLE", message: "no h264 encoder on this machine", details: { codec: "h264", direction: "encode" } } } : "ready");
      const a = await pool.seek("a1", T(12));
      expect(a.stale).toBe(false);
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined]);
      expect(pool.report().codecFallback).toEqual([]);
      pool.close();
    }
    resetFakes();
    {
      const { pool, rpc } = setup({ codec: "h264" });
      rpc.answer = (p) => (p.codec === undefined ? { error: { code: "CODEC_UNAVAILABLE", message: "no h264 encoder on this machine", details: { codec: "h264", direction: "encode" } } } : "ready");
      const a = await pool.seek("a1", T(12));
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined, "av1"]);
      expect(pool.report().codecFallback).toEqual([{ asset: "a1", tier: "1080", from: "h264", reason: "encode" }]);
      pool.close();
    }
  });

  it("h264_preference_takes_the_servers_own_proxy", async () => {
    // Windows (6F Task 25, spec §31.1): the server's own proxy is AV1 (its only H.264 encoder is a
    // software, intra-only one), and a request for H.264 would only start making one. A pool that
    // prefers H.264 takes the server's own: an AV1 entry at once, no notice, no fallback.
    const { pool, rpc, events } = setup({ codec: "h264" });
    rpc.answer = (p) => (p.codec === "h264" ? { making: "job-h264" } : "ready");
    const a = await pool.seek("a1", T(12));
    expect(a.stale).toBe(false);
    expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
    expect(rpc.proxyCalls).toHaveLength(1);
    expect("codec" in rpc.proxyCalls[0]!).toBe(false);
    expect(events.some((e) => e.type === "notice" && e.notice.code === "PROXY_UNAVAILABLE")).toBe(false);
    expect(events.some((e) => e.type === "codecFallback")).toBe(false);
    expect(pool.report()).toMatchObject({ codec: "av1", codecFallback: [] });
    pool.close();
  });

  it("source_decode_refusal_is_not_an_h264_fallback", async () => {
    // `CODEC_UNAVAILABLE` also names a source no backend decodes (`direction: decode`): asking for
    // AV1 cannot help, so the entry fails with that error as any other (a notice, no frame) and no
    // fallback is recorded.
    const { pool, rpc, events } = setup({ codec: "h264" });
    rpc.answer = () => ({ error: { code: "CODEC_UNAVAILABLE", message: "no decoder for prores", details: { codec: "prores", direction: "decode" } } });
    expect(await pool.seek("a1", T(12))).toMatchObject({ frame: null, stale: true, reason: "error" });
    expect(events.some((e) => e.type === "notice" && e.notice.code === "CODEC_UNAVAILABLE")).toBe(true);
    expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined, undefined]); // 1080, then 540: never AV1
    expect(pool.report().codecFallback).toEqual([]);
    pool.close();
  });

  it("decoder_idle_close_5s", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    await pool.seek("a1", T(1));
    const d = FakeDecoder.all[0]!;
    vi.advanceTimersByTime(4_000);
    await pool.seek("a1", T(2)); // a use: the 5 s start again
    vi.advanceTimersByTime(4_999);
    expect(d.state).not.toBe("closed");
    vi.advanceTimersByTime(1);
    expect(d.state).toBe("closed");
    expect(pool.report().decoders).toBe(0);
    // The next use opens a new decoder (the fetched bytes are kept: no new moov read).
    const reads = FakeDemux.all.length;
    const a = await pool.seek("a1", T(3));
    expect(a.stale).toBe(false);
    expect(FakeDecoder.all).toHaveLength(2);
    expect(FakeDemux.all.length).toBe(reads);
    pool.close();
    expect(FakeDecoder.all[1]!.state).toBe("closed");
  });

  it("an entry that failed to open is asked for again after a while", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool, rpc, events } = setup();
    rpc.answer = () => ({ error: { code: "MEDIA_FETCH_FAILED", message: "down" } });
    expect(await pool.seek("a1", T(1))).toMatchObject({ frame: null, stale: true, reason: "error" });
    expect(events.some((e) => e.type === "notice" && e.notice.code === "MEDIA_FETCH_FAILED")).toBe(true);
    expect(rpc.proxyCalls).toHaveLength(2); // 1080, then 540
    rpc.answer = () => "ready";
    expect((await pool.seek("a1", T(1))).stale).toBe(true);
    expect(rpc.proxyCalls).toHaveLength(2); // not yet
    vi.advanceTimersByTime(2_000);
    expect((await pool.seek("a1", T(1))).stale).toBe(false);
    pool.close();
  });

  it("ring_bound_8_per_decoder in the pool", async () => {
    const { pool } = setup();
    await pool.seek("a1", T(29)); // GOP 15..29: 15 frames decoded
    await pool.seek("a1", T(2), { dragging: true });
    expect(pool.report().ringFrames.every((n) => n <= 8)).toBe(true);
    expect(pool.report().ringFrames.length).toBe(2);
    pool.close();
  });

  it("sequential_playback_never_redecodes_a_gop", async () => {
    const { pool } = setup();
    const answers = [];
    // 60 Hz requests of 30 fps content: each frame asked for twice, as rAF does.
    for (let f = 0; f < SAMPLES; f++) for (let k = 0; k < 2; k++) answers.push(await pool.seek("a1", T(f)));
    const d = FakeDecoder.all[0]!;
    expect(FakeDecoder.all).toHaveLength(1);
    // One configure, no reset: every chunk queued once, in order, each GOP from its keyframe once.
    expect(log.filter((l) => l.endsWith(":reset"))).toEqual([]);
    expect(log.filter((l) => l.endsWith(":configure"))).toEqual(["d0:configure"]);
    expect(d.decoded).toEqual([...Array(SAMPLES).keys()]);
    expect(log.filter((l) => /decode \d+k$/.test(l))).toHaveLength(SAMPLES / GOP);
    // Never a stale frame once warmed (the first request opens the lane).
    expect(answers.filter((a) => a.stale)).toEqual([]);
    expect(answers.map((a) => a.index)).toEqual([...Array(SAMPLES).keys()].flatMap((f) => [f, f]));
    expect(pool.report().ringFrames.every((n) => n <= 8)).toBe(true);
    pool.close();
  });

  it("two_readers_far_apart_do_not_supersede", async () => {
    const { pool, rpc } = setup();
    // Two clips of one recording, at 0 s and 3 s, drawn in the same frame, each request in turn.
    for (let f = 0; f < 20; f++) {
      const [a, b] = await Promise.all([pool.seek("a1", T(f), { reader: "clipA" }), pool.seek("a1", T(90 + f), { reader: "clipB" })]);
      expect([a.stale, b.stale], `step ${f}`).toEqual([false, false]);
      expect([(a.frame as FakeFrame).timestamp, (b.frame as FakeFrame).timestamp]).toEqual([f, 90 + f]);
      expect((a.frame as FakeFrame).closed || (b.frame as FakeFrame).closed).toBe(false);
    }
    // One entry per tier is shared; each reader has its own decoder and ring, each within 8.
    expect(rpc.proxyCalls).toHaveLength(1);
    expect(FakeDemux.all).toHaveLength(1);
    expect(pool.report().decoders).toBe(2);
    expect(pool.report().ringFrames.every((n) => n <= 8)).toBe(true);
    expect(log.filter((l) => l.endsWith(":reset"))).toEqual([]);
    pool.close();
  });

  it("every frame is closed after close(), the ring bound counting handed-out frames", async () => {
    const { pool } = setup();
    for (const f of [3, 4, 40, 41, 100, 2]) await pool.seek("a1", T(f));
    await pool.seek("a1", T(60), { dragging: true }); // a fast drag: the 540 lane too
    await pool.seek("a1", T(7), { reader: "other" });
    expect(pool.report().ringFrames.every((n) => n <= 8)).toBe(true);
    pool.close();
    expect(FakeFrame.all.length).toBeGreaterThan(0);
    expect(FakeFrame.all.filter((f) => !f.closed).map((f) => f.timestamp)).toEqual([]);
  });

  it("close() while a frame is on its way leaks nothing", async () => {
    const { pool } = setup();
    await pool.seek("a1", T(0));
    FakeDecoder.hold = true;
    const pending = pool.seek("a1", T(50));
    await settle();
    FakeDecoder.all[0]!.release(); // outputs: the waiter resolves, its seek resumes after close
    pool.close();
    expect((await pending).stale).toBe(true);
    await settle();
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
  });

  it("an H.264 failure after a first output does not fall back", async () => {
    const { pool, rpc, events } = setup({ codec: "h264" });
    rpc.serverCodec = "h264";
    expect((await pool.seek("a1", T(2))).stale).toBe(false);
    FakeDecoder.failDecodeOf = "avc1";
    FakeDecoder.failAfter = 1;
    const bad = await pool.seek("a1", T(80));
    expect(bad).toMatchObject({ stale: true, reason: "error", index: 2 });
    expect(rpc.proxyCalls.map((c) => c.codec)).toEqual([undefined]);
    expect(pool.report().codecFallback).toEqual([]);
    expect(events.some((e) => e.type === "notice" && e.notice.code === "DECODE_FAILED")).toBe(true);
    pool.close();
  });

  it("a refused AV1 config is CODEC_UNAVAILABLE, not DECODE_FAILED", async () => {
    const { pool, events } = setup({
      createDecoder: (init) => {
        const d = new FakeDecoder(init);
        d.configure = () => {
          throw new TypeError("unsupported config");
        };
        return d;
      },
    });
    expect(await pool.seek("a1", T(2))).toMatchObject({ stale: true, reason: "error" });
    const codes = events.flatMap((e) => (e.type === "notice" ? [e.notice] : []));
    expect(codes).toMatchObject([{ code: "CODEC_UNAVAILABLE", details: { direction: "decode", where: "client" } }]);
    pool.close();
  });

  it("the idle close waits for a seek in flight", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool, caps } = setup();
    await pool.seek("a1", T(1));
    const d = FakeDecoder.all[0]!;
    let open!: () => void;
    caps.gate = () => new Promise<void>((r) => (open = r));
    const slow = pool.seek("a1", T(100)); // its GOP takes longer than the idle time to fetch
    await settle();
    vi.advanceTimersByTime(6_000);
    expect(d.state).toBe("configured");
    caps.gate = undefined;
    open();
    const a = await slow;
    expect(a.stale).toBe(false);
    expect(a.index).toBe(100);
    pool.close();
  });

  it("concurrent seeks on the 540 and 1080 lanes: the older answer is dropped", async () => {
    const { pool, clock, caps } = setup();
    await pool.seek("a1", T(0));
    await pool.seek("a1", T(1), { dragging: true }); // opens the 540 entry too (dt 0: fast)
    // A fast drag to 50 (540) whose fetch is slow, then a slow seek to 52 (1080) that answers first.
    let open!: () => void;
    caps.gate = (t) => ("key" in t && t.key.includes("540") ? new Promise<void>((r) => (open = r)) : Promise.resolve());
    const older = pool.seek("a1", T(50), { dragging: true });
    await settle();
    clock.t += 10_000;
    const newer = await pool.seek("a1", T(52));
    expect(newer).toMatchObject({ stale: false, tier: "1080", index: 52 });
    caps.gate = undefined;
    open();
    const o = await older;
    expect(o).toMatchObject({ stale: true, reason: "superseded", index: 52 });
    // The 540 lane's frame went back to its ring (unpinned), and nothing outlives close().
    pool.close();
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
  });

  it("newest_request_wins_over_an_older_seek_waiting_on_its_fetch", async () => {
    const { pool, caps } = setup();
    await pool.seek("a1", T(0)); // warm: 0..6 queued and out
    FakeDecoder.hold = true;
    let open!: () => void;
    caps.gate = () => new Promise<void>((r) => (open = r));
    const far = pool.seek("a1", T(100)); // a seek, its GOP's fetch held
    await settle();
    const near = pool.seek("a1", T(8)); // newer: continues the queue (its bytes are held already)
    await settle();
    caps.gate = undefined;
    open();
    await settle();
    // The older seek gave way: no reset after the newer request.
    expect(log.filter((l) => l.endsWith(":reset"))).toEqual([]);
    FakeDecoder.all[0]!.release();
    expect(await far).toMatchObject({ stale: true, reason: "superseded" });
    expect(await near).toMatchObject({ stale: false, index: 8 });
    pool.close();
  });

  it("fifth_reader_shares_nearest_lane_and_notices", async () => {
    const { pool, events } = setup();
    for (const [k, f] of [0, 20, 40, 80].entries()) expect((await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 })).stale).toBe(false);
    expect(pool.report().lanes).toBe(4);
    // The fifth reader at 82 shares r3's lane (playhead 80, the nearest): 82 is already queued there.
    expect(await pool.seek("a1", T(82), { reader: "r4", tick: 1 })).toMatchObject({ stale: false, index: 82 });
    expect(pool.report().lanes).toBe(4);
    // A target only a reset reaches, while the owner uses the lane this tick: not taken from it.
    expect(await pool.seek("a1", T(110), { reader: "r4", tick: 1 })).toMatchObject({ stale: true, reason: "stalled", index: 82 });
    expect(await pool.seek("a1", T(81), { reader: "r3", tick: 1 })).toMatchObject({ stale: false, index: 81 });
    expect(log.filter((l) => l.endsWith(":reset"))).toEqual([]);
    const stalls = () => events.flatMap((e) => (e.type === "notice" && e.notice.code === "PREVIEW_STALLED" ? [e.notice] : []));
    expect(stalls()).toMatchObject([{ details: { what: "video", asset: "a1", reason: "decoders", millis: 0 } }]);
    // A lane frees up: the fifth reader gets its own (its episode ends) ...
    pool.release("r0");
    expect(await pool.seek("a1", T(110), { reader: "r4", tick: 2 })).toMatchObject({ stale: false, index: 110 });
    expect(stalls()).toHaveLength(1);
    // ... and a new reader over the cap is a second episode, noticed again.
    expect((await pool.seek("a1", T(21), { reader: "r5", tick: 2 })).stale).toBe(false);
    expect(stalls()).toHaveLength(2);
    pool.close();
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
  });

  it("capped_reader_borrows_once_the_owner_is_idle_this_tick", async () => {
    const { pool } = setup();
    const firsts = [];
    for (const [k, f] of [0, 20, 40, 60].entries()) firsts.push(await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 }));
    // Far from every lane, in the owners' tick: stalled, no frame yet.
    expect(await pool.seek("a1", T(110), { reader: "r4", tick: 1 })).toMatchObject({ frame: null, stale: true, reason: "stalled" });
    // Next tick, before the owners: it borrows the nearest lane (r3's) with one reset.
    expect(await pool.seek("a1", T(110), { reader: "r4", tick: 2 })).toMatchObject({ stale: false, index: 110 });
    expect(log.filter((l) => l.endsWith(":reset"))).toHaveLength(1);
    // The owner's shown frame stayed pinned through the reset.
    expect((firsts[3]!.frame as FakeFrame).closed).toBe(false);
    // The owner takes it back the same way; its last good frame survived the borrow.
    const owner = await pool.seek("a1", T(61), { reader: "r3", tick: 2 });
    expect(owner).toMatchObject({ stale: false, index: 61 });
    pool.close();
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
  });

  it("owner_and_borrower_alternating_both_get_fresh_frames", async () => {
    const { pool } = setup();
    for (const [k, f] of [0, 20, 40, 60].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 0 });
    const answers = [];
    for (let n = 0; n < 10; n++) {
      answers.push(await pool.seek("a1", T(60 + n), { reader: "r3", tick: 2 * n + 1 }));
      answers.push(await pool.seek("a1", T(110 + n), { reader: "r4", tick: 2 * n + 2 }));
    }
    expect(answers.filter((a) => a.stale)).toEqual([]);
    expect(answers.map((a) => a.index)).toEqual([...Array(10).keys()].flatMap((n) => [60 + n, 110 + n]));
    expect(log.filter((l) => l.endsWith(":reset")).length).toBeGreaterThan(0);
    pool.close();
  });

  it("a frame two readers hold survives the release of one (release, eviction, rebase)", async () => {
    // Release: r3 owns the lane, r4 shares it; both show frame 82.
    {
      const { pool } = setup();
      for (const [k, f] of [0, 20, 40, 80].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 });
      const a = await pool.seek("a1", T(82), { reader: "r3", tick: 1 });
      const b = await pool.seek("a1", T(82), { reader: "r4", tick: 1 });
      expect(b.frame).toBe(a.frame);
      pool.release("r3");
      expect((b.frame as FakeFrame).closed).toBe(false);
      pool.release("r4");
      expect((b.frame as FakeFrame).closed).toBe(true);
      pool.close();
    }
    resetFakes();
    // Eviction at the pool's cap: the shared frame stays with both readers until each lets go.
    {
      const { pool } = setup();
      for (const [k, f] of [0, 20, 40, 80].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 });
      const a = await pool.seek("a1", T(82), { reader: "r3", tick: 1 });
      await pool.seek("a1", T(82), { reader: "r4", tick: 1 });
      for (let k = 2; k <= 5; k++) await pool.seek(`a${k}`, T(1), { tick: 1 });
      for (const [k, f] of [0, 20, 40].entries()) await pool.seek("a1", T(f + 1), { reader: `r${k}`, tick: 2 });
      for (let k = 2; k <= 5; k++) await pool.seek(`a${k}`, T(2), { tick: 2 });
      expect((await pool.seek("a6", T(1), { tick: 2 })).stale).toBe(false); // r3's lane, least recently used, goes
      expect(pool.report().lanes).toBe(8);
      expect((a.frame as FakeFrame).closed).toBe(false);
      pool.release("r3");
      expect((a.frame as FakeFrame).closed).toBe(false);
      pool.release("r4");
      expect((a.frame as FakeFrame).closed).toBe(true);
      pool.close();
    }
    resetFakes();
    // Rebase: another reader's H.264 failure moves the asset to AV1; the shown H.264 frame stays until replaced.
    {
      const { pool, rpc } = setup({ codec: "h264" });
      rpc.serverCodec = "h264";
      const a = await pool.seek("a1", T(2), { reader: "a" });
      expect((a.frame as FakeFrame).codec).toBe("avc1.640028");
      FakeDecoder.failDecodeOf = "avc1";
      expect((await pool.seek("a1", T(70), { reader: "b" })).stale).toBe(false); // falls back to AV1
      expect((a.frame as FakeFrame).closed).toBe(false);
      const again = await pool.seek("a1", T(3), { reader: "a" });
      expect((again.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect((a.frame as FakeFrame).closed).toBe(true);
      pool.close();
      expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
    }
  });

  it("release during a seek in flight leaves no decoder open", async () => {
    const { pool, caps } = setup();
    await pool.seek("a1", T(0), { reader: "x" });
    let open!: () => void;
    caps.gate = () => new Promise<void>((r) => (open = r));
    const p = pool.seek("a1", T(100), { reader: "x" });
    await settle();
    pool.release("x");
    caps.gate = undefined;
    open();
    expect((await p).stale).toBe(true);
    await settle();
    pool.close();
    expect(FakeDecoder.all.map((d) => d.state)).toEqual(FakeDecoder.all.map(() => "closed"));
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
  });

  it("after a flush, a jump then a step back decodes the frame (no stale output mark)", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool, events } = setup();
    FakeDecoder.holdBack = 8;
    const p26 = pool.seek("a1", T(26));
    await settle();
    vi.advanceTimersByTime(500);
    await settle();
    expect(await p26).toMatchObject({ stale: false, index: 26 });
    FakeDecoder.hold = true;
    const p50 = pool.seek("a1", T(50)); // continues at 45 after the flush
    await settle();
    const p38 = pool.seek("a1", T(38)); // back: a seek, not a wait for a frame never queued
    await settle();
    FakeDecoder.all[0]!.release();
    await settle();
    expect(await p38).toMatchObject({ stale: false, index: 38 });
    expect((await p50).stale).toBe(true);
    expect(events.filter((e) => e.type === "notice" && e.notice.code === "DECODE_FAILED")).toEqual([]);
    pool.close();
  });

  it("global_cap_evicts_idle_lane_first and never a lane with a request in flight", async () => {
    const { pool, caps } = setup();
    for (let k = 1; k <= 8; k++) await pool.seek(`a${k}`, T(1), { tick: 1 });
    // a1's lane is the least recently used, but a request is in flight on it.
    let open!: () => void;
    caps.gate = (t) => ("key" in t && t.key.startsWith("k-a1-") ? new Promise<void>((r) => (open = r)) : Promise.resolve());
    const inFlight = pool.seek("a1", T(100), { tick: 1 });
    await settle();
    expect((await pool.seek("a9", T(1), { tick: 2 })).stale).toBe(false);
    expect(FakeDecoder.all[0]!.state).not.toBe("closed"); // a1 kept
    expect(FakeDecoder.all[1]!.state).toBe("closed"); // a2, the next least recently used, went
    caps.gate = undefined;
    open();
    expect(await inFlight).toMatchObject({ stale: false, index: 100 });
    pool.close();
  });

  it("global_cap_evicts_idle_lane_first", async () => {
    const { pool, events } = setup();
    for (let k = 1; k <= 8; k++) await pool.seek(`a${k}`, T(k), { tick: 1 });
    expect(pool.report().lanes).toBe(8);
    const first = FakeDecoder.all[0]!;
    // A ninth asset in tick 2: a1's lane (least recently used, not used in tick 2) is closed for it.
    for (let k = 2; k <= 8; k++) await pool.seek(`a${k}`, T(k + 1), { tick: 2 });
    expect((await pool.seek("a9", T(3), { tick: 2 })).stale).toBe(false);
    expect(first.state).toBe("closed");
    expect(pool.report().lanes).toBe(8);
    // Every lane is in use in tick 2 now: a tenth asset has no lane to close or share.
    expect(await pool.seek("a10", T(3), { tick: 2 })).toMatchObject({ frame: null, stale: true, reason: "stalled" });
    expect(events.some((e) => e.type === "notice" && e.notice.code === "PREVIEW_STALLED")).toBe(true);
    expect(pool.report().decoders).toBeLessThanOrEqual(8);
    // a1 comes back in tick 3 and gets a lane again.
    expect((await pool.seek("a1", T(4), { tick: 3 })).stale).toBe(false);
    pool.close();
  });

  it("release_closes_decoder_and_frames", async () => {
    const { pool } = setup();
    await pool.seek("a1", T(5), { reader: "x" });
    await pool.seek("a1", T(60), { reader: "x", dragging: true }); // a 540 lane too
    await pool.seek("a1", T(5), { reader: "y" });
    expect(pool.report().lanes).toBe(3);
    pool.release("x");
    expect(pool.report().lanes).toBe(1);
    expect(FakeDecoder.all.slice(0, 2).map((d) => d.state)).toEqual(["closed", "closed"]);
    const open = FakeFrame.all.filter((f) => !f.closed);
    expect(open.length).toBeGreaterThan(0);
    expect(open.every((f) => FakeDecoder.all[2]!.decoded.includes(f.timestamp))).toBe(true); // y's only
    pool.release("y");
    expect(pool.report().lanes).toBe(0);
    expect(FakeFrame.all.filter((f) => !f.closed)).toEqual([]);
    pool.close();
  });

  it("a reader whose lanes idled out is forgotten, its frame closed", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    const a = await pool.seek("a1", T(5), { reader: "x" });
    vi.advanceTimersByTime(5_000);
    expect(pool.report().lanes).toBe(0);
    expect((a.frame as FakeFrame).closed).toBe(true);
    // Seeking again starts afresh.
    expect((await pool.seek("a1", T(6), { reader: "x" })).stale).toBe(false);
    pool.close();
  });

  it("a decoder holding frames back is flushed after 500 ms, then continues at the next keyframe", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    FakeDecoder.holdBack = 8; // more than is queued past any target
    let done = false;
    const p = pool.seek("a1", T(26)).then((x) => ((done = true), x));
    await settle();
    expect(done).toBe(false);
    vi.advanceTimersByTime(499);
    await settle();
    expect(done).toBe(false);
    vi.advanceTimersByTime(1);
    await settle();
    expect(log.filter((l) => l.endsWith(":flush"))).toHaveLength(1);
    expect(await p).toMatchObject({ stale: false, index: 26 });
    // The next GOP follows from its keyframe: no reset, no re-decode.
    const next = pool.seek("a1", T(50));
    await settle();
    vi.advanceTimersByTime(500);
    await settle();
    expect(await next).toMatchObject({ stale: false, index: 50 });
    expect(log.filter((l) => l.endsWith(":reset"))).toEqual([]);
    expect(log).toContain("d0:decode 45k");
    pool.close();
  });

  it("a decoder that is only slow is not flushed", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    FakeDecoder.hold = true; // nothing comes out: its queue stays full
    const p = pool.seek("a1", T(20));
    await settle();
    vi.advanceTimersByTime(3_000);
    await settle();
    expect(log.filter((l) => l.endsWith(":flush"))).toEqual([]);
    FakeDecoder.all[0]!.release();
    expect(await p).toMatchObject({ stale: false, index: 20 });
    pool.close();
  });

  it("queueing ahead waits while the decoder's queue is longer than the ring", async () => {
    const { pool } = setup();
    FakeDecoder.hold = true;
    void pool.seek("a1", T(0)); // queues 0..6
    await settle();
    const d = FakeDecoder.all[0]!;
    expect(d.decoded).toEqual([0, 1, 2, 3, 4, 5, 6]);
    void pool.seek("a1", T(5)); // queued, not out: tops up to 11 (queue of 7 ≤ 8)
    await settle();
    expect(d.decodeQueueSize).toBe(12);
    void pool.seek("a1", T(6)); // the queue is 12 > 8 and the playhead is queued: nothing more
    await settle();
    expect(d.decoded.at(-1)).toBe(11);
    d.release();
    await settle();
    pool.close();
  });

  it("a proxy job that fails twice is not asked for a third time", async () => {
    const { pool, rpc, events } = setup();
    let n = 0;
    rpc.answer = () => ({ making: `job-${++n}` });
    expect(await pool.seek("a1", T(1))).toMatchObject({ reason: "proxyUnavailable" });
    await settle();
    rpc.jobState("job-1", "failed"); // 1080's first job
    await settle();
    rpc.jobState("job-3", "failed"); // its second
    await settle();
    const calls1080 = rpc.proxyCalls.filter((c) => c.tier === "1080").length;
    expect(calls1080).toBe(2);
    const unavailable = events.flatMap((e) => (e.type === "notice" && e.notice.code === "PROXY_UNAVAILABLE" ? [e.notice] : []));
    expect(unavailable.at(-1)).toMatchObject({ details: { asset: "a1", tier: "1080", state: "failed" } });
    await pool.seek("a1", T(1));
    expect(rpc.proxyCalls.filter((c) => c.tier === "1080").length).toBe(2);
    pool.close();
  });

  it("a borrow on a lane removed meanwhile opens no decoder (any microtask delay)", async () => {
    for (let delay = 0; delay <= 12; delay++) {
      resetFakes();
      const { pool } = setup();
      for (const [k, f] of [0, 20, 40, 60].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 });
      expect((await pool.seek("a1", T(110), { reader: "r4", tick: 1 })).reason).toBe("stalled");
      const p = pool.seek("a1", T(110), { reader: "r4", tick: 2 });
      for (let i = 0; i < delay; i++) await Promise.resolve();
      pool.release("r3");
      await p;
      await settle();
      await pool.seek("a1", T(111), { reader: "r4", tick: 3 });
      expect(pool.report().decoders, `delay ${delay}`).toBe(FakeDecoder.all.filter((d) => d.state !== "closed").length);
      pool.close();
      expect(FakeDecoder.all.filter((d) => d.state !== "closed").map((d) => d.n), `delay ${delay}`).toEqual([]);
      expect(FakeFrame.all.filter((f) => !f.closed), `delay ${delay}`).toEqual([]);
    }
  });

  it("overlapping seeks of a shared-only reader never forget it mid-use", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    for (const [k, f] of [0, 20, 40, 80].entries()) await pool.seek("a1", T(f), { reader: `r${k}` });
    FakeDecoder.hold = true;
    const p1 = pool.seek("a1", T(88), { reader: "r4" }); // shares r3's lane; queued, held
    await settle();
    expect(await pool.seek("a1", T(82), { reader: "r4" })).toMatchObject({ stale: false, index: 82 }); // ends first
    vi.advanceTimersByTime(3_000);
    const d = FakeDecoder.all[3]!;
    d.release();
    expect((await p1).index).toBe(82); // superseded by the newer one: the last good frame
    vi.advanceTimersByTime(1_000);
    const p3 = pool.seek("a1", T(89), { reader: "r4" }); // in flight past 5 s after the first end
    await settle();
    vi.advanceTimersByTime(2_000);
    d.release();
    expect(await p3).toMatchObject({ stale: false, index: 89 });
    pool.close();
  });

  it("a stall-only reader is forgotten 5 s after its last request", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool, events } = setup();
    for (let k = 1; k <= 8; k++) await pool.seek(`a${k}`, T(1), { tick: 1 });
    const stalls = () => events.filter((e) => e.type === "notice" && e.notice.code === "PREVIEW_STALLED").length;
    expect((await pool.seek("a9", T(1), { tick: 1 })).reason).toBe("stalled");
    expect((await pool.seek("a9", T(2), { tick: 1 })).reason).toBe("stalled");
    expect(stalls()).toBe(1); // one episode
    vi.advanceTimersByTime(4_000);
    for (let k = 1; k <= 8; k++) await pool.seek(`a${k}`, T(2), { tick: 2 }); // the 8 lanes stay in use
    vi.advanceTimersByTime(1_000);
    // Forgotten: its next request is a new reader, a new episode.
    expect((await pool.seek("a9", T(3), { tick: 2 })).reason).toBe("stalled");
    expect(stalls()).toBe(2);
    pool.close();
  });

  it("an owner waiting on a borrower's request in flight goes after it; neither is cancelled", async () => {
    const { pool, caps } = setup();
    for (const [k, f] of [0, 20, 40, 60].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 });
    let open!: () => void;
    caps.gate = () => new Promise<void>((r) => (open = r));
    const borrower = pool.seek("a1", T(110), { reader: "r4", tick: 2 }); // borrows r3's lane; its fetch held
    await settle();
    let ownerDone = false;
    const owner = pool.seek("a1", T(100), { reader: "r3", tick: 2 }).then((a) => ((ownerDone = true), a));
    await settle();
    expect(ownerDone).toBe(false);
    caps.gate = undefined;
    open();
    expect(await borrower).toMatchObject({ stale: false, index: 110 });
    expect(await owner).toMatchObject({ stale: false, index: 100 });
    pool.close();
  });

  it("an omitted tick does not erase the owner's use of the lane this tick", async () => {
    const { pool } = setup();
    for (const [k, f] of [0, 20, 40, 60].entries()) await pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 });
    await pool.seek("a1", T(61), { reader: "r3", tick: 2 });
    await pool.seek("a1", T(62), { reader: "r3" }); // no tick
    // The owner used the lane in tick 2: no borrow in tick 2.
    expect(await pool.seek("a1", T(110), { reader: "r4", tick: 2 })).toMatchObject({ stale: true, reason: "stalled" });
    pool.close();
  });

  it("PREVIEW_STALLED reports how long the reader went without a fresh frame", async () => {
    const { pool, events, clock } = setup();
    for (const r of ["p", "q", "r", "x"]) await pool.seek("a1", T(r === "x" ? 90 : 10 * r.charCodeAt(0) - 1110), { reader: r, tick: 1 });
    for (let k = 2; k <= 5; k++) await pool.seek(`a${k}`, T(1), { tick: 1 });
    clock.t += 250;
    for (const r of ["p", "q", "r"]) await pool.seek("a1", T(5), { reader: r, tick: 2 });
    for (let k = 2; k <= 5; k++) await pool.seek(`a${k}`, T(2), { tick: 2 });
    expect((await pool.seek("a6", T(1), { tick: 2 })).stale).toBe(false); // x's lane, idle this tick, closes
    await pool.seek("a1", T(91), { reader: "x", tick: 2 }); // over the pool's cap: shares
    const n = events.flatMap((e) => (e.type === "notice" && e.notice.code === "PREVIEW_STALLED" ? [e.notice] : []));
    expect(n).toMatchObject([{ details: { reason: "decoders", millis: 250 } }]);
    pool.close();
  });

  it("only the owner or a borrower makes the after-flush jump", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool } = setup();
    FakeDecoder.holdBack = 8; // every target is flushed out
    const drive = async <A>(p: Promise<A>): Promise<A> => {
      let done = false;
      void p.then(() => (done = true), () => (done = true));
      for (let i = 0; i < 20 && !done; i++) {
        await settle();
        vi.advanceTimersByTime(500);
      }
      return p;
    };
    for (const [k, f] of [0, 4, 8, 26].entries()) expect((await drive(pool.seek("a1", T(f), { reader: `r${k}`, tick: 1 }))).stale).toBe(false);
    // r3's lane is flushed (queued to 32); 50 is in a later GOP. A sharer may not jump the owner's lane there.
    expect(await drive(pool.seek("a1", T(50), { reader: "r4", tick: 1 }))).toMatchObject({ stale: true, reason: "stalled" });
    expect(log.filter((l) => l.startsWith("d3:decode 45"))).toEqual([]);
    pool.close();
  });

  it("a lane idling out leaves alone a reader whose seek is in flight on another tier", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { pool, caps, clock } = setup();
    const shown = await pool.seek("a1", T(5), { reader: "x" }); // the 1080 lane, used at t0
    vi.advanceTimersByTime(4_900);
    let open!: () => void;
    caps.gate = (t) => ("key" in t && t.key.includes("-540-") ? new Promise<void>((r) => (open = r)) : Promise.resolve());
    clock.t += 100;
    const drag = pool.seek("a1", T(60), { reader: "x", dragging: true }); // fast: waits on the 540 entry opening
    await settle();
    vi.advanceTimersByTime(100); // the 1080 lane idles out now
    await settle();
    expect(pool.report().lanes).toBe(0);
    expect((shown.frame as FakeFrame).closed).toBe(false);
    caps.gate = undefined;
    open();
    expect(await drag).toMatchObject({ stale: false, tier: "540", index: 60 });
    pool.close();
  });
});
