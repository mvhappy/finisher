import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DecoderPool, type PoolEvent, type PoolOptions } from "../src/decode/pool.ts";
import { FakeCaps, FakeDecodeRpc, FakeDecoder, FakeDemux, type FakeFrame, FakeFrames, log, resetFakes, settle } from "./support/fake-decode.ts";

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
    // Frame 21 was decoded ahead and comes from the ring without another decode.
    const before = d.decoded.length;
    const b = await pool.seek("a1", T(21));
    expect((b.frame as FakeFrame).timestamp).toBe(21);
    expect(d.decoded.length).toBe(before);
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
    // The ring may drop frame 10 (many seeks ahead): the shown frame is the pool's own copy.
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
      supported.delete("avc1.640028");
      const a = await pool.seek("a1", T(12));
      expect(a.stale).toBe(false);
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual(["h264", "av1"]);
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
      FakeDecoder.failDecodeOf = "avc1";
      const a = await pool.seek("a1", T(12));
      expect(a.stale).toBe(false);
      expect((a.frame as FakeFrame).codec).toBe("av01.0.08M.08");
      expect(rpc.proxyCalls.map((c) => c.codec)).toEqual(["h264", "av1"]);
      expect(pool.report()).toMatchObject({ codec: "h264", codecFallback: [{ asset: "a1", from: "h264", reason: "decode" }] });
      pool.close();
    }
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
});
