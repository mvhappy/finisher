import { describe, expect, it } from "vitest";
import { lottieUpload, writeLottieFrame } from "../src/lottie/upload.ts";
import type { FrameReply } from "../src/lottie/worker.ts";

// What Task 9's compositor provider does with a Lottie frame (6F Task 17 re-check, blocker 1): the
// worker's straight RGBA8 goes into an `rgba8unorm` texture as it is (`queue.writeTexture`: no
// bitmap, no colour conversion, no alpha conversion), and the picture says `premultiplied: false`,
// so the ingest premultiplies it in the shader, as Task 9's `src/ingest.rs` does.

const frame = (width: number, height: number, n = width * height * 4): FrameReply => ({
  width,
  height,
  display: { width: 200, height: 120 },
  frame: 7,
  rgba: Uint8Array.from({ length: n }, (_, i) => i % 251),
});

describe("a Lottie frame's upload", () => {
  it("lottie_frame_uploads_straight", () => {
    const f = frame(3, 2);
    const u = lottieUpload(f);
    expect(u.texture).toEqual({ size: { width: 3, height: 2 }, format: "rgba8unorm", usage: 0x02 | 0x04 });
    // Tight rows: writeTexture needs no 256-byte row alignment.
    expect(u.layout).toEqual({ offset: 0, bytesPerRow: 12, rowsPerImage: 2 });
    // The worker's bytes, not a copy and not premultiplied.
    expect(u.data).toBe(f.rgba);
    expect(u.picture).toEqual({ size: { width: 3, height: 2 }, display: { width: 200, height: 120 }, colour: "rec709Encoded", premultiplied: false });
  });

  it("lottie_frame_written_with_writeTexture", () => {
    const calls: unknown[][] = [];
    const queue = { writeTexture: (...a: unknown[]) => void calls.push(a) };
    const texture = { label: "lottie" };
    const f = frame(4, 1);
    expect(writeLottieFrame(queue, texture, f)).toEqual(lottieUpload(f).picture);
    expect(calls).toEqual([[{ texture }, f.rgba, { offset: 0, bytesPerRow: 16, rowsPerImage: 1 }, { width: 4, height: 1 }]]);
  });

  it("lottie_frame_of_the_wrong_length_is_refused", () => {
    expect(() => lottieUpload(frame(3, 2, 20))).toThrow(/3 × 2 frame needs 24 bytes, it has 20/);
    expect(() => lottieUpload(frame(0, 2, 0))).toThrow(/at least 1 px/);
  });
});
