import { describe, expect, test } from "vitest";
import { AudioFeeder, type AudioPlanLike, type FeederNotice, type SourceReader } from "../src/audio/feeder.ts";
import { type AudioDataLike, type OpusDecoderInit, OpusProxyReader, type OpusTrack, Pcm48Reader, PCM48_CHUNK_BYTES, sourcesFor } from "../src/audio/sources.ts";
import { fillWindow, RATE } from "../src/audio/pcm-ring.ts";
import { BUDGET_MIN, BUDGET_WINDOW, MixAhead, QuantumBudget } from "../src/audio/mix-ahead.ts";
import { MixerCore, QUANTUM, type StallNotice } from "../src/audio/worklet.ts";
import { fakeMixer } from "./support/fake-mixer.ts";

// 6F Task 14, Decisions 13 and 14: the render worker's feeder keeps each asset's ring filled over
// what the plan's items read around the playhead; the Opus proxy's priming is trimmed by our code;
// an audio-only asset reads its `pcm48` entry; the copy loop counts and reports underruns.

/** Source frame `f` is `f` on L and `−f` on R (exact in f32 below 2²⁴). */
class RampReader implements SourceReader {
  readonly reads: Array<[number, number]> = [];
  readonly channels: 1 | 2;
  total: number;
  constructor(channels: 1 | 2, total: number) {
    this.channels = channels;
    this.total = total;
  }
  async read(from: number, to: number): Promise<Float32Array[]> {
    this.reads.push([from, to]);
    const end = Math.min(to, this.total);
    const n = Math.max(0, end - from);
    const l = Float32Array.from({ length: n }, (_, i) => from + i);
    return this.channels === 1 ? [l] : [l, l.map((v) => -v)];
  }
}

const item = (id: string, asset: string, from: number, to: number, sourceFrom: number, speed = "1") => ({ item: id, track: "t1", asset, from: String(from), to: String(to), sourceFrom: String(sourceFrom), speed });
const plan = (items: ReturnType<typeof item>[]): AudioPlanLike => ({ from: "0", to: "120", items });

/** Every frame `[lo, hi)` of `asset`'s ring is held and right. */
function holds(feeder: AudioFeeder, asset: string, lo: number, hi: number): boolean {
  const ring = feeder.ring(asset)!;
  const dst = new Float32Array(2 * (hi - lo));
  if (fillWindow(ring, lo, hi - lo, dst) !== hi - lo) return false;
  for (let i = 0; i < hi - lo; i++) if (dst[i] !== lo + i || dst[hi - lo + i] !== -(lo + i)) return false;
  return true;
}

function feederOver(readers: Record<string, SourceReader>, notices: unknown[] = []) {
  return new AudioFeeder({ open: async (asset) => readers[asset]!, onNotice: (n) => notices.push(n), margin: 0.5 });
}

describe("AudioFeeder", () => {
  test("feeder_window_follows_playhead: [playhead − 1 s, playhead + 7 s] of the plan's source, then only what is new", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const feeder = feederOver({ a1 });
    await feeder.setPlan(plan([item("c1", "a1", 0, 60, 5)]));
    feeder.setPlayhead(10);
    await feeder.pump();
    // Source time = 5 + timeline time; the window ±0.5 s of margin.
    expect(feeder.cursors()).toEqual([{ asset: "a1", lo: 13.5 * RATE, hi: 22.5 * RATE }]);
    expect(holds(feeder, "a1", 13.5 * RATE, 22.5 * RATE)).toBe(true);
    const before = a1.reads.length;
    feeder.setPlayhead(10.5);
    await feeder.pump();
    expect(holds(feeder, "a1", 14 * RATE, 23 * RATE)).toBe(true);
    // Only the new half second was read.
    const fresh = a1.reads.slice(before);
    expect(fresh.reduce((s, [a, b]) => s + b - a, 0)).toBe(0.5 * RATE);
    expect(fresh[0]![0]).toBe(22.5 * RATE);
    // A jump: the span moves with the playhead.
    feeder.setPlayhead(40);
    await feeder.pump();
    expect(holds(feeder, "a1", 43.5 * RATE, 52.5 * RATE)).toBe(true);
    expect(feeder.ring("a1")!.spans).toHaveLength(1);
    // Past the item's end, nothing is wanted beyond its last source frame (+ margin).
    feeder.setPlayhead(57);
    expect(feeder.cursors()).toEqual([{ asset: "a1", lo: 60.5 * RATE, hi: 65.5 * RATE }]);
    feeder.close();
  });

  test("feeder_one_ring_span_per_cursor: two cursors 60 s apart on one asset keep two spans filled", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const feeder = feederOver({ a1 });
    await feeder.setPlan(plan([item("c1", "a1", 0, 20, 0), item("c2", "a1", 0, 20, 60)]));
    feeder.setPlayhead(2);
    await feeder.pump();
    expect(feeder.cursors()).toEqual([
      { asset: "a1", lo: 0.5 * RATE, hi: 9.5 * RATE },
      { asset: "a1", lo: 60.5 * RATE, hi: 69.5 * RATE },
    ]);
    expect(feeder.ring("a1")!.spans).toHaveLength(2);
    expect(holds(feeder, "a1", 0.5 * RATE, 9.5 * RATE)).toBe(true);
    expect(holds(feeder, "a1", 60.5 * RATE, 69.5 * RATE)).toBe(true);
    // Overlapping spans share their frames: one span.
    await feeder.setPlan(plan([item("c1", "a1", 0, 20, 0), item("c2", "a1", 0, 20, 3)]));
    feeder.setPlayhead(2);
    await feeder.pump();
    expect(feeder.cursors()).toEqual([{ asset: "a1", lo: 0.5 * RATE, hi: 12.5 * RATE }]);
    expect(holds(feeder, "a1", 0.5 * RATE, 12.5 * RATE)).toBe(true);
    feeder.close();
  });

  test("past 16 merged spans on one asset the 16 nearest are kept; the silence is the mixer's to report, not the feeder's", async () => {
    const a1 = new RampReader(2, 2000 * RATE);
    const notices: unknown[] = [];
    const feeder = feederOver({ a1 }, notices);
    // 17 cuts across the 8 s window, one after the other (never more than one read at once).
    await feeder.setPlan(plan(Array.from({ length: 17 }, (_, i) => item(`c${i}`, "a1", i * 0.4, (i + 1) * 0.4, i * 100))));
    feeder.setPlayhead(1);
    expect(feeder.cursors()).toHaveLength(16);
    expect(notices).toEqual([]);
    // Cuts whose spans overlap merge before they are counted: 20 of them are one span.
    await feeder.setPlan(plan(Array.from({ length: 20 }, (_, i) => item(`d${i}`, "a1", i * 0.3, (i + 1) * 0.3, i * 0.3))));
    feeder.setPlayhead(1);
    expect(feeder.cursors()).toHaveLength(1);
    expect(notices).toEqual([]);
    feeder.close();
  });

  test("a span that outgrows its capacity keeps its frames: a 1.5× item coming into the window, the playhead stepped 50 ms", async () => {
    const a1 = new RampReader(2, 200 * RATE);
    const published: number[][] = [];
    const feeder = new AudioFeeder({ open: async () => a1, onSpans: (_a, s) => published.push(s.map((x) => x.capacity)) });
    await feeder.setPlan(plan([item("c1", "a1", 10, 40, 0, "3/2")]));
    const dst = new Float32Array(2 * 15 * RATE);
    let checked = 0;
    let kept = 0;
    // From t ≈ 3 the item enters the window a little at a time: its first span is the 12 s
    // minimum, which its want outgrows near t = 9.5 (6.5 s × 1.5 + 2 × 1.125 s).
    for (let k = 0; k < 200; k++) {
      const t = 3.05 + k * 0.05;
      const ring = feeder.ring("a1")!;
      const held = ring.spans.length > 0 ? { lo: ring.spans[0]!.lo, hi: ring.spans[0]!.hi } : undefined;
      feeder.setPlayhead(t);
      const want = feeder.cursors()[0];
      // Every frame filled before that the want still covers is there after the layout (a
      // grown span carries them over), before any refill.
      if (held !== undefined && want !== undefined && held.hi > Math.max(held.lo, want.lo)) {
        const from = Math.max(held.lo, want.lo);
        expect(fillWindow(ring, from, held.hi - from, dst), `t ${t.toFixed(2)}: [${from}, ${held.hi})`).toBe(held.hi - from);
        expect(dst[0]).toBe(from);
        kept++;
      }
      if (t >= 10) {
        // The frame playing now.
        const at = Math.floor((t - 10) * 1.5 * RATE);
        expect(fillWindow(ring, at, QUANTUM, dst), `t ${t.toFixed(2)}: source frame ${at}`).toBe(QUANTUM);
        expect(dst[0]).toBe(at);
        checked++;
      }
      await feeder.pump();
    }
    // The span grew once: the 12 s one, then a bigger one, published.
    expect(published).toHaveLength(2);
    expect(published[0]).toEqual([12 * RATE]);
    expect(published[1]![0]!).toBeGreaterThan(12 * RATE);
    expect(kept).toBeGreaterThan(100);
    expect(checked).toBeGreaterThan(30);
    feeder.close();
  });

  test("an asset still being made never holds up the plan: it joins through onSource; close stops asking", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    let release: (r: SourceReader) => void = () => undefined;
    const late = new Promise<SourceReader>((done) => (release = done));
    const joined: unknown[] = [];
    const feeder = new AudioFeeder({ open: (asset) => (asset === "a1" ? Promise.resolve(a1) : late), onSource: (s) => joined.push(s.asset), openGraceMs: 10 });
    const sources = await feeder.setPlan(plan([item("c1", "a1", 0, 60, 0), item("c2", "a2", 0, 60, 0)]));
    expect(sources.map((s) => s.asset)).toEqual(["a1"]);
    feeder.setPlayhead(1);
    await feeder.pump();
    release(new RampReader(2, 90 * RATE));
    await new Promise((r) => setTimeout(r, 20));
    expect(joined).toEqual(["a2"]);
    await feeder.pump();
    expect(holds(feeder, "a2", 0.5 * RATE, 8.5 * RATE)).toBe(true);
    feeder.close();

    // `media.pcm` still making: the open polls until the feeder closes, then stops.
    let asked = 0;
    const making = { mediaPcm: async () => (asked++, { key: "k", state: "making" as const, job: "j" }) };
    const open = sourcesFor({ rpc: making, caps: { readAll: async () => new Uint8Array(0) }, projectId: "p", branch: "main", assets: { a3: { channels: 2, video: false } }, retryMs: 5 });
    const notices: unknown[] = [];
    const f2 = new AudioFeeder({ open, onNotice: (n) => notices.push(n), openGraceMs: 10 });
    expect(await f2.setPlan(plan([item("c1", "a3", 0, 10, 0)]))).toEqual([]);
    await new Promise((r) => setTimeout(r, 40));
    f2.close();
    const at = asked;
    await new Promise((r) => setTimeout(r, 40));
    expect(asked).toBe(at);
    expect(notices.filter((n) => (n as { details: { reason: string } }).details.reason === "source")).toEqual([]);
  });
});

/** A fake Opus track: packet `k` decodes to 960 frames whose samples are their decoded index. */
function opusTrack(priming: number, segment: number): OpusTrack & { asked: number[] } {
  const per = 960;
  const packets = Math.ceil((priming + segment) / per);
  const asked: number[] = [];
  return {
    asked,
    codec: "opus",
    description: new Uint8Array(19),
    sampleRate: 48_000,
    channels: 2,
    priming,
    segment,
    packets,
    async packet(k) {
      asked.push(k);
      return { data: Uint8Array.of(k & 255, k >> 8), ptsUs: (k * per * 1e6) / 48_000, durUs: (per * 1e6) / 48_000 };
    },
  };
}

/** A fake `AudioDecoder`: each chunk's output is its 960 decoded frames, `f32-planar`. */
function fakeDecoder(log: string[]) {
  return (init: OpusDecoderInit) => {
    let pending: AudioDataLike[] = [];
    return {
      decodeQueueSize: 0,
      configure: (c: { codec: string; description?: unknown }) => void log.push(`configure ${c.codec}`),
      decode(chunk: { data: Uint8Array }) {
        const k = chunk.data[0]! | (chunk.data[1]! << 8);
        const at = k * 960;
        pending.push({
          numberOfFrames: 960,
          numberOfChannels: 2,
          copyTo(dst: Float32Array, o: { planeIndex: number }) {
            for (let i = 0; i < 960; i++) dst[i] = (o.planeIndex === 0 ? 1 : -1) * (at + i);
          },
          close: () => undefined,
        });
        // Outputs come later, as a real decoder's do.
        queueMicrotask(() => {
          for (const d of pending.splice(0)) init.output(d);
        });
      },
      async flush() {
        await Promise.resolve();
        for (const d of pending.splice(0)) init.output(d);
      },
      reset: () => void (pending = []),
      close: () => undefined,
    };
  };
}

describe("sources", () => {
  test("edit_list_trims_priming_exactly: the decoded proxy's first sample is the source's sample 0, its length the source's", async () => {
    const priming = 312;
    const segment = 48_000 * 3 + 17;
    const log: string[] = [];
    const track = opusTrack(priming, segment);
    const r = new OpusProxyReader(track, { decoder: fakeDecoder(log), chunk: (c) => c });
    expect([r.channels, r.total]).toEqual([2, segment]);
    const head = await r.read(0, 1000, new AbortController().signal);
    // Source sample s is decoded sample s + priming.
    expect(head[0]![0]).toBe(priming);
    expect(head[1]![999]).toBe(-(priming + 999));
    const tail = await r.read(segment - 100, segment + 500, new AbortController().signal);
    expect(tail[0]!.length).toBe(100);
    expect(tail[0]![99]).toBe(priming + segment - 1);
    // A read in the middle starts a few packets early (the decoder's pre-roll) and is exact too.
    const mid = await r.read(100_000, 100_010, new AbortController().signal);
    expect(Array.from(mid[0]!)).toEqual(Array.from({ length: 10 }, (_, i) => priming + 100_000 + i));
    expect(log[0]).toBe("configure opus");
  });

  test("audio_only_asset_reads_pcm48: media.pcm {wait: false}, then media.url per chunk; interleaved chunks read planar; the end found", async () => {
    const frames = 2 * (PCM48_CHUNK_BYTES / 8) + 1000;
    const calls: unknown[] = [];
    const chunk = (i: number): Uint8Array => {
      const first = i * (PCM48_CHUNK_BYTES / 8);
      const n = Math.min(PCM48_CHUNK_BYTES / 8, frames - first);
      const f = new Float32Array(2 * n);
      for (let k = 0; k < n; k++) {
        f[2 * k] = first + k;
        f[2 * k + 1] = -(first + k);
      }
      return new Uint8Array(f.buffer);
    };
    let making = 1;
    const rpc = {
      mediaPcm: async (p: unknown) => {
        calls.push(["media.pcm", p]);
        // Still making once, then a cache hit (no `result`: the length is found from the chunks).
        return making-- > 0 ? { asset: "a2", recipe: "pcm48", key: "k".repeat(64), state: "making" as const, cached: false, job: "j1" } : { asset: "a2", recipe: "pcm48", key: "k".repeat(64), state: "ready" as const, cached: true, job: null };
      },
    };
    const caps = {
      readAll: async (t: { key: string; file: string }) => {
        calls.push(["read", t.file]);
        const i = Number(/chunk-(\d{6})\.f32/.exec(t.file)![1]);
        if (i > 2) throw { code: "NOT_FOUND", message: "no such media file" };
        return chunk(i);
      },
    };
    const notices: unknown[] = [];
    const open = sourcesFor({ rpc, caps, projectId: "p1", branch: "main", assets: { a2: { channels: 2, video: false } }, retryMs: 1, onNotice: (n) => notices.push(n) });
    const r = await open("a2");
    expect(r).toBeInstanceOf(Pcm48Reader);
    expect(calls.slice(0, 2)).toEqual([
      ["media.pcm", { projectId: "p1", asset: "a2", branch: "main", wait: false }],
      ["media.pcm", { projectId: "p1", asset: "a2", branch: "main", wait: false }],
    ]);
    expect(notices).toContainEqual(expect.objectContaining({ code: "PREVIEW_STALLED", details: expect.objectContaining({ what: "audio", asset: "a2", reason: "making" }) }));
    const across = await r.read(PCM48_CHUNK_BYTES / 8 - 2, PCM48_CHUNK_BYTES / 8 + 2, new AbortController().signal);
    expect(Array.from(across[0]!)).toEqual([0, 1, 2, 3].map((k) => PCM48_CHUNK_BYTES / 8 - 2 + k));
    expect(Array.from(across[1]!)).toEqual([0, 1, 2, 3].map((k) => -(PCM48_CHUNK_BYTES / 8 - 2 + k)));
    expect(calls.filter((c) => (c as string[])[0] === "read").map((c) => (c as string[])[1])).toEqual(["chunk-000000.f32", "chunk-000001.f32"]);
    expect(r.total).toBe(-1);
    // The last chunk is short: the source ends there.
    const end = await r.read(frames - 10, frames + 10, new AbortController().signal);
    expect(end[0]!.length).toBe(10);
    expect(r.total).toBe(frames);
    // A chunk that is not there is an error, never the end of the source.
    const known = new Pcm48Reader({ readAll: async () => Promise.reject({ code: "NOT_FOUND", message: "no such media file" }) }, "k", 2, frames);
    await expect(known.read(PCM48_CHUNK_BYTES / 8, PCM48_CHUNK_BYTES / 8 + 10, new AbortController().signal)).rejects.toMatchObject({ code: "NOT_FOUND" });
    expect(known.total).toBe(frames);
    // A video asset is not read from pcm48 (its Opus proxy is).
    await expect(sourcesFor({ rpc, caps, projectId: "p1", branch: "main", assets: { v1: { channels: 2, video: true } } })("v1")).rejects.toMatchObject({ code: "PROXY_UNAVAILABLE" });
  });
});

describe("a pcm48 entry of whole chunks with no known length", () => {
  test("ends at the missing chunk after the last; nothing missing below that is ever the end", async () => {
    const per = PCM48_CHUNK_BYTES / 8;
    const reads: string[] = [];
    const caps = {
      readAll: async (t: { key: string; file: string }) => {
        reads.push(t.file);
        const i = Number(/chunk-(\d{6})\.f32/.exec(t.file)![1]);
        if (i > 1) throw { code: "NOT_FOUND", message: "no such media file" };
        return new Uint8Array(PCM48_CHUNK_BYTES);
      },
    };
    const r = new Pcm48Reader(caps, "k", 2);
    const tail = await r.read(2 * per - 5, 2 * per + 5, new AbortController().signal);
    expect(tail[0]!.length).toBe(5);
    expect(r.total).toBe(2 * per);
    // Known now: nothing past it is asked for again.
    expect((await r.read(2 * per, 2 * per + 5, new AbortController().signal))[0]!.length).toBe(0);
    expect(reads.filter((f) => f === "chunk-000002.f32")).toHaveLength(1);
  });
});

describe("the copy loop", () => {
  test("underrun_counts_and_stalls: frames the ring does not hold are zeros, counted, and stall the clock once per 100 ms", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const feeder = feederOver({ a1 });
    const p = plan([item("c1", "a1", 0, 60, 0)]);
    const sources = await feeder.setPlan(p);
    feeder.setPlayhead(0);
    await feeder.pump();
    const core = new MixerCore(fakeMixer());
    const stalls: StallNotice[] = [];
    core.onStall = (n) => stalls.push(n);
    core.load(JSON.stringify(p), sources);
    const l = new Float32Array(QUANTUM);
    const r = new Float32Array(QUANTUM);
    // Filled: exact samples, no underrun.
    expect(core.quantum(l, r)).toBe(0);
    expect(l[5]).toBe(5);
    expect(r[5]).toBe(-5);
    expect(core.stats()[2]).toBe(0);
    expect(stalls).toEqual([]);
    // Far past what the ring holds (the feeder was not told): zeros, counted, a stall.
    core.seek(20 * RATE);
    expect(core.quantum(l, r)).toBe(0);
    expect(Array.from(l).every((v) => v === 0)).toBe(true);
    expect(core.stats()[2]).toBe(QUANTUM);
    expect(stalls).toEqual([{ code: "PREVIEW_STALLED", message: expect.any(String), details: { what: "audio", reason: "underrun", millis: QUANTUM / 48 } }]);
    // Starved for 100 ms: one more notice, not one per quantum.
    for (let i = 0; i < 37; i++) core.quantum(l, r);
    expect(stalls).toHaveLength(1);
    core.quantum(l, r);
    expect(stalls).toHaveLength(2);
    // A ring that holds only part of a want: the served prefix plays, the rest is counted.
    feeder.setPlayhead(0);
    await feeder.pump();
    const span = feeder.ring("a1")!.spans[0]!;
    core.seek(span.hi - 100);
    const before = core.stats()[2]!;
    core.quantum(l, r);
    expect(l[99]).toBe(span.hi - 1);
    expect(l[100]).toBe(0);
    expect(core.stats()[2]! - before).toBe(28);
    feeder.close();
  });
});

describe("a source that opens late", () => {
  test("late_source_joins_filled: it reaches the mixer with its window already in its ring, so its first quantum is no underrun (#966)", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    let release: (r: SourceReader) => void = () => undefined;
    const late = new Promise<SourceReader>((done) => (release = done));
    const core = new MixerCore(fakeMixer());
    const stalls: StallNotice[] = [];
    core.onStall = (n) => stalls.push(n);
    let heldAtJoin: boolean | undefined;
    const feeder = new AudioFeeder({
      open: (asset) => (asset === "a1" ? Promise.resolve(a1) : late),
      // What the worklet does with the message: the source is added, the next quantum reads it.
      onSource: (s) => {
        heldAtJoin = holds(feeder, "a2", 0, RATE / 2);
        core.addSource(s);
      },
      openGraceMs: 10,
      margin: 0.5,
    });
    const p = plan([item("c1", "a1", 0, 60, 0), item("c2", "a2", 0, 60, 0)]);
    const sources = await feeder.setPlan(p);
    expect(sources.map((s) => s.asset)).toEqual(["a1"]);
    feeder.setPlayhead(0);
    await feeder.pump();
    core.load(JSON.stringify(p), sources);
    const l = new Float32Array(QUANTUM);
    const r = new Float32Array(QUANTUM);
    // a2 is missing from the mix until it opens (by design): a1 alone, no underrun.
    expect(core.quantum(l, r)).toBe(0);
    expect(l[5]).toBe(5);
    expect(core.stats()[2]).toBe(0);
    release(new RampReader(2, 90 * RATE));
    await expect.poll(() => heldAtJoin, { timeout: 1000 }).toBeDefined();
    expect(heldAtJoin).toBe(true);
    // The quanta after the join mix both items from their rings: no frame is an underrun.
    for (let i = 0; i < 40; i++) core.quantum(l, r);
    expect(core.stats()[2]).toBe(0);
    expect(stalls).toEqual([]);
    feeder.close();
  });

  test("slow_open_holds_the_plan: a ready source that opens slowly is waited for (up to the grace); one being made is not", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const notices: FeederNotice[] = [];
    // a2 opens in 400 ms (past the old 200 ms grace; a loaded host took up to 0.7 s, #966), a3 is
    // still being made: the answer waits for a2 only, well within the 2 s grace.
    const open = (asset: string, _signal: AbortSignal, making: () => void): Promise<SourceReader> => {
      if (asset === "a1") return Promise.resolve(a1);
      if (asset === "a2") return new Promise((done) => setTimeout(() => done(new RampReader(2, 90 * RATE)), 400));
      making();
      return new Promise(() => undefined);
    };
    const feeder = new AudioFeeder({ open, onNotice: (n) => notices.push(n) });
    const t0 = Date.now();
    const sources = await feeder.setPlan(plan([item("c1", "a1", 0, 60, 0), item("c2", "a2", 0, 60, 0), item("c3", "a3", 0, 60, 0)]));
    expect(sources.map((s) => s.asset)).toEqual(["a1", "a2"]);
    expect(Date.now() - t0).toBeLessThan(1500);
    expect(notices).toEqual([]);
    feeder.close();
  });

  test("past the grace a source still opening is a notice, and joins later", async () => {
    const notices: FeederNotice[] = [];
    let release: (r: SourceReader) => void = () => undefined;
    const joined: string[] = [];
    const feeder = new AudioFeeder({ open: () => new Promise<SourceReader>((done) => (release = done)), onNotice: (n) => notices.push(n), onSource: (s) => joined.push(s.asset), openGraceMs: 10 });
    expect(await feeder.setPlan(plan([item("c1", "a1", 0, 60, 0)]))).toEqual([]);
    expect(notices).toEqual([{ code: "PREVIEW_STALLED", message: expect.any(String), details: { what: "audio", asset: "a1", reason: "source", millis: 10 } }]);
    feeder.setPlayhead(0);
    release(new RampReader(2, 90 * RATE));
    await expect.poll(() => joined, { timeout: 1000 }).toEqual(["a1"]);
    expect(holds(feeder, "a1", 0, RATE)).toBe(true);
    feeder.close();
  });

  test("a late source joins once its own window is filled, while the playhead ticks and the shared pump never rests", async () => {
    // Every read takes 30 ms: one steady pass over both assets' spans is longer than a 50 ms tick.
    const slow = (r: RampReader): SourceReader => ({ channels: r.channels, get total() { return r.total; }, read: async (from, to) => (await new Promise((d) => setTimeout(d, 30)), r.read(from, to)) });
    let release: (r: SourceReader) => void = () => undefined;
    const late = new Promise<SourceReader>((done) => (release = done));
    const joined: string[] = [];
    const feeder = new AudioFeeder({ open: (asset) => (asset === "a1" ? Promise.resolve(slow(new RampReader(2, 90 * RATE))) : late), onSource: (s) => joined.push(s.asset), openGraceMs: 10, margin: 0.5 });
    await feeder.setPlan(plan([item("c1", "a1", 0, 60, 0), item("c2", "a2", 0, 60, 0)]));
    let t = 0;
    feeder.setPlayhead(t);
    const tick = setInterval(() => {
      t += 0.05;
      feeder.setPlayhead(t);
      void feeder.pump();
    }, 50);
    try {
      release(slow(new RampReader(2, 90 * RATE)));
      await expect.poll(() => joined, { timeout: 5000 }).toEqual(["a2"]);
      expect(holds(feeder, "a2", Math.ceil(t * RATE), Math.ceil((t + 5) * RATE))).toBe(true);
    } finally {
      clearInterval(tick);
      feeder.close();
    }
  });

  test("a newer plan answered while the late source filled: that plan hands it over, onSource does not", async () => {
    const slow = (r: RampReader): SourceReader => ({ channels: r.channels, get total() { return r.total; }, read: async (from, to) => (await new Promise((d) => setTimeout(d, 5)), r.read(from, to)) });
    let release: (r: SourceReader) => void = () => undefined;
    const late = new Promise<SourceReader>((done) => (release = done));
    const joined: string[] = [];
    const feeder = new AudioFeeder({ open: (asset) => (asset === "a1" ? Promise.resolve(new RampReader(2, 90 * RATE)) : late), onSource: (s) => joined.push(s.asset), openGraceMs: 10 });
    const p = plan([item("c1", "a1", 0, 60, 0), item("c2", "a2", 0, 60, 0)]);
    await feeder.setPlan(p);
    feeder.setPlayhead(0);
    release(slow(new RampReader(2, 90 * RATE)));
    await new Promise((r) => setTimeout(r, 0));
    // A seek's plan while a2's own fill runs: a2 is open now, so this answer has it.
    expect((await feeder.setPlan(p)).map((s) => s.asset)).toEqual(["a1", "a2"]);
    await new Promise((r) => setTimeout(r, 300));
    expect(joined).toEqual([]);
    feeder.close();
  });

  test("a late source that then fails says both, once each; a later plan does not wait for it again", async () => {
    const notices: FeederNotice[] = [];
    let fail: (e: unknown) => void = () => undefined;
    const feeder = new AudioFeeder({ open: () => new Promise<SourceReader>((_, no) => (fail = no)), onNotice: (n) => notices.push(n), openGraceMs: 50 });
    const p = plan([item("c1", "a1", 0, 60, 0)]);
    await feeder.setPlan(p);
    const t0 = Date.now();
    expect(await feeder.setPlan(p)).toEqual([]);
    expect(Date.now() - t0).toBeLessThan(40);
    fail({ code: "PROXY_UNAVAILABLE" });
    await new Promise((r) => setTimeout(r, 0));
    expect(notices.map((n) => [n.details.reason, n.details.cause])).toEqual([
      ["source", undefined],
      ["source", "PROXY_UNAVAILABLE"],
    ]);
    feeder.close();
  });

  test("a proxy still being made says so once and stops the wait", async () => {
    const notices: FeederNotice[] = [];
    let made = 0;
    const open = sourcesFor({
      rpc: { mediaPcm: async () => ({ key: "k", state: "ready" as const }) },
      caps: { readAll: async () => new Uint8Array(0) },
      projectId: "p",
      branch: "main",
      assets: { v1: { channels: 2, video: true } },
      onNotice: (n) => notices.push(n),
      proxyAudio: (_asset, making) => {
        making("j1");
        making("j1");
        return new Promise(() => undefined);
      },
    });
    void open("v1", undefined, () => made++);
    await new Promise((r) => setTimeout(r, 0));
    expect(made).toBe(1);
    expect(notices).toEqual([{ code: "PREVIEW_STALLED", message: "the audio of asset v1 is still being made", details: { what: "audio", asset: "v1", reason: "making", millis: 0, job: "j1" } }]);
  });
});

describe("a failing mixer", () => {
  test("is reported once with the mixer's own code, then left alone (no render, no error text) until a seek", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const feeder = feederOver({ a1 });
    const p = plan([item("c1", "a1", 0, 60, 0)]);
    const sources = await feeder.setPlan(p);
    feeder.setPlayhead(0);
    await feeder.pump();
    const x = fakeMixer();
    const core = new MixerCore(x);
    core.load(JSON.stringify(p), sources);
    const l = new Float32Array(QUANTUM).fill(1);
    const r = new Float32Array(QUANTUM).fill(1);
    x.control.fail = 1000;
    expect(() => core.quantum(l, r)).toThrow(expect.objectContaining({ code: "AUDIO_NON_FINITE" }));
    expect(l.every((v) => v === 0)).toBe(true);
    for (let i = 0; i < 100; i++) expect(core.quantum(l, r)).toBe(1);
    expect([x.control.renders, x.control.errors]).toEqual([1, 1]);
    x.control.fail = 0;
    core.seek(0);
    expect(core.quantum(l, r)).toBe(0);
    expect(l[3]).toBe(3);
    feeder.close();
  });
});

describe("mix-ahead", () => {
  test("the render worker mixes ahead into the output span the worklet plays; the budget picks the path", async () => {
    const a1 = new RampReader(2, 90 * RATE);
    const feeder = feederOver({ a1 });
    const p = plan([item("c1", "a1", 0, 60, 0)]);
    const sources = await feeder.setPlan(p);
    feeder.setPlayhead(0);
    await feeder.pump();
    const ahead = new MixAhead(fakeMixer(), 4800);
    ahead.load(JSON.stringify(p), sources, 1000);
    expect(ahead.pump(1000)).toBe(Math.ceil(4800 / QUANTUM));
    expect([ahead.out.lo, ahead.out.hi]).toEqual([1000, 1000 + Math.ceil(4800 / QUANTUM) * QUANTUM]);
    // Nothing more until the worklet plays on.
    expect(ahead.pump(1000)).toBe(0);
    const dst = new Float32Array(2 * 10);
    expect(fillWindow({ channels: 2, spans: [ahead.out] }, 1500, 10, dst)).toBe(10);
    expect(dst[0]).toBe(1500);
    expect(dst[10]).toBe(-1500);
    const budget = new QuantumBudget();
    for (let i = 0; i < BUDGET_MIN - 1; i++) budget.add(900);
    expect(budget.path()).toBe("worklet"); // too few quanta to judge
    budget.add(900);
    expect(budget.path()).toBe("mixAhead");
    for (let i = 0; i < BUDGET_WINDOW; i++) budget.add(i % 200 === 0 ? 2000 : 100);
    expect(budget.p99()).toBe(100);
    expect(budget.path()).toBe("worklet");
    feeder.close();
  });
});
