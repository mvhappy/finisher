import { describe, expect, it } from "vitest";
import { FrameRing, RING_MAX } from "../src/decode/frame-ring.ts";

/** A decoded frame as far as the ring sees it: closed or not. */
class Frame {
  closed = false;
  readonly tag: string;
  constructor(tag: string) {
    this.tag = tag;
  }
  close(): void {
    if (this.closed) throw new Error(`${this.tag} closed twice`);
    this.closed = true;
  }
}

describe("FrameRing", () => {
  it("ring_keyed_by_original_index", () => {
    const ring = new FrameRing<Frame>();
    // Frames arrive in any order; each is found by the original frame index it shows.
    const f7 = new Frame("7");
    const f3 = new Frame("3");
    ring.put(7, f7);
    ring.put(3, f3);
    expect(ring.get(7)).toBe(f7);
    expect(ring.get(3)).toBe(f3);
    expect(ring.get(4)).toBeUndefined();
    expect(ring.has(3)).toBe(true);
    // The same index decoded again (a re-decode after a seek) replaces the old frame and closes it.
    const again = new Frame("3'");
    ring.put(3, again);
    expect(ring.get(3)).toBe(again);
    expect(f3.closed).toBe(true);
    expect(ring.size).toBe(2);
    expect(ring.indices()).toEqual([3, 7]);
  });

  it("ring_closes_behind_playhead_first", () => {
    const ring = new FrameRing<Frame>(4);
    const frames = [10, 11, 12, 13].map((i) => new Frame(String(i)));
    frames.forEach((f, k) => ring.put(10 + k, f));
    ring.setPlayhead(12);
    // Full: the next frame (ahead) pushes out the frame farthest behind the playhead, 10.
    const f14 = new Frame("14");
    ring.put(14, f14);
    expect(frames[0]!.closed).toBe(true);
    expect(ring.indices()).toEqual([11, 12, 13, 14]);
    // Then 11, the last one behind; the playhead's own frame and those ahead stay.
    ring.put(15, new Frame("15"));
    expect(frames[1]!.closed).toBe(true);
    expect(ring.indices()).toEqual([12, 13, 14, 15]);
    // Nothing behind any more: the frame farthest ahead goes, never the playhead's.
    ring.put(16, new Frame("16"));
    expect(ring.indices()).toEqual([12, 13, 14, 15]);
    expect(ring.get(12)?.closed).toBe(false);
    // Moving the playhead back makes the frames past it "ahead": the farthest ahead goes first.
    ring.setPlayhead(5);
    ring.put(5, new Frame("5"));
    expect(ring.indices()).toEqual([5, 12, 13, 14]);
    // `clear` closes everything it holds.
    const held = ring.indices().map((i) => ring.get(i)!);
    ring.clear();
    expect(ring.size).toBe(0);
    expect(held.every((f) => f.closed)).toBe(true);
  });

  it("ring_bound_8_per_decoder", () => {
    expect(RING_MAX).toBe(8);
    const ring = new FrameRing<Frame>();
    const all: Frame[] = [];
    ring.setPlayhead(0);
    for (let i = 0; i < 30; i++) {
      const f = new Frame(String(i));
      all.push(f);
      ring.put(i, f);
      ring.setPlayhead(i);
      expect(ring.size).toBeLessThanOrEqual(8);
    }
    // Exactly the 8 newest are open: every other frame was closed (a hardware decoder stalls otherwise).
    expect(all.filter((f) => !f.closed).map((f) => f.tag)).toEqual(["22", "23", "24", "25", "26", "27", "28", "29"]);
    expect(() => new FrameRing<Frame>(0)).toThrow();
  });

  it("ring_pinned_frames_count_in_the_bound_and_are_never_evicted", () => {
    const ring = new FrameRing<Frame>(4);
    const f0 = new Frame("0");
    ring.put(0, f0, 1); // handed out: a reader's last good frame
    ring.setPlayhead(10);
    for (let i = 10; i < 20; i++) ring.put(i, new Frame(String(i)));
    // Frame 0 is the farthest behind but pinned: it stays, and it is one of the 4.
    expect(ring.size).toBe(4);
    expect(ring.indices()).toEqual([0, 10, 11, 12]);
    expect(f0.closed).toBe(false);
    // A re-decode of a pinned index keeps the pinned frame (the reader holds it) and closes the new one.
    const again = new Frame("0'");
    expect(ring.put(0, again)).toBe(f0);
    expect(again.closed).toBe(true);
    // Unpinned, it is the first to go.
    ring.unpin(0);
    ring.put(13, new Frame("13"));
    expect(f0.closed).toBe(true);
    expect(ring.indices()).toEqual([10, 11, 12, 13]);
    // `clear` closes the unpinned frames and hands the pinned ones over, unclosed.
    ring.pin(11);
    ring.pin(11);
    const kept = ring.clear();
    expect(kept.map((k) => [k.frame.tag, k.pins])).toEqual([["11", 2]]);
    expect(kept[0]!.frame.closed).toBe(false);
    expect(ring.size).toBe(0);
  });
});
