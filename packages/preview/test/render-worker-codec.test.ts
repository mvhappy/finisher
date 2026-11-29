// 6F Task 24 (Decision 8): the render worker opens the compositor provider with the probed proxy
// codec, and its proxy-audio source asks `media.proxy` for no codec (the Opus track is the same in
// either proxy, so the server's own is ready soonest).
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CompositorGlue } from "../src/compositor-provider.ts";
import { PROBE_CODECS } from "../src/probe.ts";
import { compositorOptions, proxyAudio } from "../src/render-worker.ts";

const g = globalThis as { VideoDecoder?: unknown };
const before = g.VideoDecoder;
afterEach(() => {
  g.VideoDecoder = before;
  vi.useRealTimers();
});

/** A `VideoDecoder` whose `isConfigSupported` answers AV1 always and H.264 with `prefer-hardware` when `h264Hw`. */
function decoderWith(h264Hw: boolean) {
  return { isConfigSupported: async (c: VideoDecoderConfig) => ({ supported: c.codec === PROBE_CODECS.av1 || (h264Hw && c.hardwareAcceleration === "prefer-hardware") }) };
}

describe("render worker codec", () => {
  it("compositor_options_carry_the_probed_codec", async () => {
    const canvas = {} as OffscreenCanvas;
    const glue = {} as CompositorGlue;
    g.VideoDecoder = decoderWith(true);
    expect((await compositorOptions({}, canvas, "bgra8unorm", glue)).codec).toBe("h264");
    g.VideoDecoder = decoderWith(false);
    expect((await compositorOptions({}, canvas, "bgra8unorm", glue)).codec).toBe("av1");
  });

  it("proxy_audio_names_no_codec", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout"] });
    const asked: unknown[] = [];
    const stop = new AbortController();
    const rpc = {
      mediaProxy: async (p: unknown) => {
        asked.push(p);
        stop.abort();
        return { asset: "a1", tier: "540", codec: "h264", key: "k", state: "making", job: "j1" } as never;
      },
    };
    const caps = { readRangeSized: async () => ({ bytes: new Uint8Array(), total: 0 }), readRange: async () => new Uint8Array() };
    const making: unknown[] = [];
    const done = proxyAudio(rpc, caps as never, { projectId: "p1", branch: "main" } as never, "a1", stop.signal, (job) => making.push(job));
    const settled = expect(done).rejects.toMatchObject({ name: "AbortError" });
    await vi.advanceTimersByTimeAsync(1_000);
    await settled;
    expect(asked).toEqual([{ projectId: "p1", asset: "a1", branch: "main", tier: "540", wait: false }]);
    // Still being made: the feeder is told (it stops waiting for this source, #966).
    expect(making).toEqual(["j1"]);
  });
});
