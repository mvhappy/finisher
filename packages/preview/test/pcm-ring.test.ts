import { Worker } from "node:worker_threads";
import { describe, expect, test } from "vitest";
import { fillWindow, MAX_SPANS, PcmRing, PcmSpan } from "../src/audio/pcm-ring.ts";

// 6F Task 14, Decision 14: the shared PCM ring the feeder writes and the worklet reads. Its
// seqlock is checked across two real threads (`node:worker_threads` over one
// `SharedArrayBuffer`, no browser): every frame a reader is served is the frame it asked for.

function run(role: "writer" | "reader" | "behind", span: PcmSpan, done: SharedArrayBuffer, frames: number): Promise<Record<string, number>> {
  const w = new Worker(new URL("./fixtures/ring-thread.ts", import.meta.url), { workerData: { role, span: span.buffer, done, frames } });
  return new Promise((resolve, reject) => {
    w.once("message", (m: Record<string, number>) => {
      resolve(m);
      void w.terminate();
    });
    w.once("error", reject);
  });
}

const ramp = (from: number, n: number, sign = 1) => Float32Array.from({ length: n }, (_, i) => sign * (from + i));

describe("PcmRing", () => {
  test("ring_seqlock_writer_reader: a reader racing the writer is never served a torn or wrong frame", { timeout: 120_000 }, async () => {
    const span = PcmSpan.create(2, 4800);
    const done = new SharedArrayBuffer(4);
    const frames = 4_000_000;
    const [reader, writer] = await Promise.all([run("reader", span, done, frames), run("writer", span, done, frames)]);
    expect(writer.frames).toBe(frames);
    expect(span.hi).toBe(frames);
    expect(span.lo).toBe(frames - 4800);
    expect(reader.wrong, JSON.stringify(reader)).toBe(0);
    expect(reader.reads).toBeGreaterThan(0);
    expect(reader.served).toBeGreaterThan(0);
    console.log(`ring_seqlock_writer_reader: ${writer.blocks} writes of ${frames} frames; ${reader.reads} reads, ${reader.served} frames served, ${reader.short} short (raced or evicted), 0 wrong`);
  });

  test("appends never refuse a reader of frames they do not touch: 2 s behind the head while half-second blocks land back to back", { timeout: 120_000 }, async () => {
    const span = PcmSpan.create(2, 12 * 48_000);
    const done = new SharedArrayBuffer(4);
    const [reader, writer] = await Promise.all([run("behind", span, done, 0), run("writer", span, done, -3000)]);
    expect(writer.blocks).toBeGreaterThan(10);
    // A read the writer outran (its frames evicted before the copy) is a correct refusal and is
    // left out; every other short read fails the test. Evictions stay rare, so a runaway `lo`
    // cannot turn the test into a pass.
    expect(reader.reads! - reader.evicted!, JSON.stringify(reader)).toBeGreaterThan(100);
    expect(reader.evicted!, JSON.stringify(reader)).toBeLessThan(reader.reads! / 10);
    expect(reader.wrong).toBe(0);
    expect(reader.refused, JSON.stringify(reader)).toBe(0);
  });

  test("a span wraps, keeps its last `capacity` frames and serves only those", () => {
    const span = PcmSpan.create(2, 10, 1000);
    span.reset(100);
    span.append([ramp(100, 25), ramp(100, 25, -1)], 25);
    expect([span.lo, span.hi]).toEqual([115, 125]);
    const dst = new Float32Array(2 * 8);
    expect(fillWindow({ channels: 2, spans: [span] }, 117, 8, dst)).toBe(8);
    expect(Array.from(dst.subarray(0, 8))).toEqual([117, 118, 119, 120, 121, 122, 123, 124]);
    expect(Array.from(dst.subarray(8))).toEqual([-117, -118, -119, -120, -121, -122, -123, -124]);
    // Evicted frames and frames not written yet are not served: the prefix stops there.
    expect(fillWindow({ channels: 2, spans: [span] }, 110, 8, dst)).toBe(0);
    expect(fillWindow({ channels: 2, spans: [span] }, 120, 8, dst)).toBe(5);
  });

  test("before frame 0 and from the source's end on is known silence; an unknown end is not", () => {
    const span = PcmSpan.create(1, 100, 50);
    span.reset(0);
    span.append([ramp(1, 50)], 50);
    const dst = new Float32Array(20).fill(9);
    expect(fillWindow({ channels: 1, spans: [span] }, -5, 20, dst)).toBe(20);
    expect(Array.from(dst)).toEqual([0, 0, 0, 0, 0, ...Array.from(ramp(1, 15))]);
    dst.fill(9);
    expect(fillWindow({ channels: 1, spans: [span] }, 40, 20, dst)).toBe(20);
    expect(Array.from(dst)).toEqual([...Array.from(ramp(41, 10)), ...Array(10).fill(0)]);
    span.setTotal(-1);
    expect(fillWindow({ channels: 1, spans: [span] }, 40, 20, dst)).toBe(10);
  });

  test("a held span that outgrows its interval is replaced by a bigger buffer holding its frames", () => {
    const S = 48_000;
    const ring = new PcmRing("a1", 2, S);
    const a = ring.layout([{ lo: S, hi: 2 * S }]).spans[0]!;
    expect(a.capacity).toBe(2 * S); // one second, half again, in whole seconds
    a.append([ramp(S, S), ramp(S, S, -1)], S);
    const grown = ring.layout([{ lo: S + 100, hi: 4 * S }]);
    expect(grown.changed).toBe(true);
    const big = grown.spans[0]!;
    expect(big).not.toBe(a);
    expect(big.capacity).toBeGreaterThanOrEqual(3 * S);
    expect(ring.spans).toEqual([big]);
    // The frames of the interval it held are in the new buffer, read through the ring.
    expect([big.lo, big.hi]).toEqual([S + 100, 2 * S]);
    const n = S - 100;
    const dst = new Float32Array(2 * n);
    expect(fillWindow(ring, S + 100, n, dst)).toBe(n);
    expect(dst[0]).toBe(S + 100);
    expect(dst[n - 1]).toBe(2 * S - 1);
    expect(dst[2 * n - 1]).toBe(-(2 * S - 1));
  });

  test("layout keeps a span holding frames of its interval, reuses free ones and grows small ones", () => {
    const ring = new PcmRing("a1", 2, 1000);
    const a = ring.layout([{ lo: 0, hi: 800 }]);
    expect(a.changed).toBe(true);
    a.spans[0]!.append([ramp(0, 500), ramp(0, 500)], 500);
    // The same cursor moved on, and a second one far away.
    const b = ring.layout([{ lo: 300, hi: 1100 }, { lo: 60_000, hi: 60_900 }]);
    expect(b.spans[0]).toBe(a.spans[0]);
    expect([b.spans[0]!.lo, b.spans[0]!.hi]).toEqual([0, 500]);
    expect(b.changed).toBe(true);
    expect(ring.spans).toHaveLength(2);
    // An interval bigger than every span: a bigger buffer replaces the smallest free one.
    const c = ring.layout([{ lo: 300, hi: 1100 }, { lo: 0, hi: 96_000 }]);
    expect(c.spans[0]).toBe(a.spans[0]);
    expect(c.spans[1]!.capacity).toBe(144_000); // the interval and half again, for growth
    expect(ring.spans).toHaveLength(2);
    expect(() => ring.layout(Array.from({ length: MAX_SPANS + 1 }, (_, i) => ({ lo: i * 10_000, hi: i * 10_000 + 10 })))).toThrow(/at most 16/);
  });
});
