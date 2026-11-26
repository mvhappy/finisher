import { describe, expect, it } from "vitest";
import { type CodecProbe, PROBE_CODECS, preferredCodec, probeCodecs, type Shell } from "../src/probe.ts";

const support = (h264Hw: boolean, h264Sw: boolean, av1Hw = false, av1Sw = true): CodecProbe => ({
  av1: { preferHardware: av1Hw, preferSoftware: av1Sw },
  h264: { preferHardware: h264Hw, preferSoftware: h264Sw },
});

describe("probe", () => {
  it("preferred_codec_rule", () => {
    // Decision 8 (spec §12, owner decision 2, provisional): H.264 only where `prefer-hardware`
    // is supported, in every shell; AV1 everywhere else. The answers are hints: the pool proves
    // the choice by an actual decode and falls back to AV1.
    const rows: Array<[Shell, CodecProbe, "av1" | "h264"]> = [
      ["browser", support(true, true), "h264"],
      ["browser", support(false, true), "av1"], // software H.264 alone never picks H.264
      ["browser", support(false, false), "av1"],
      ["electron", support(true, true), "h264"],
      ["electron", support(false, true), "av1"],
      // The open-codecs ffmpeg has no software H.264: hardware or AV1.
      ["electron-open-codecs", support(true, false), "h264"],
      ["electron-open-codecs", support(false, false), "av1"],
      ["electron-open-codecs", support(false, true), "av1"],
      // AV1 in hardware changes nothing: the default is AV1 anyway.
      ["browser", support(false, false, true, true), "av1"],
      // Even with no AV1 answer at all, AV1 is asked for: the server makes AV1 everywhere today.
      ["browser", support(false, false, false, false), "av1"],
      ["electron-open-codecs", support(true, false, false, false), "h264"],
    ];
    for (const [shell, probe, want] of rows) expect(preferredCodec(probe, shell), `${shell} ${JSON.stringify(probe)}`).toBe(want);
  });

  it("probe asks isConfigSupported with both preferences and treats a throw as unsupported", async () => {
    const asked: VideoDecoderConfig[] = [];
    const probe = await probeCodecs(async (c) => {
      asked.push(c);
      if (c.codec === PROBE_CODECS.h264 && c.hardwareAcceleration === "prefer-software") throw new TypeError("no");
      return { supported: c.codec === PROBE_CODECS.av1 || c.hardwareAcceleration === "prefer-hardware" };
    });
    expect(PROBE_CODECS).toEqual({ av1: "av01.0.08M.08", h264: "avc1.640028" });
    expect(asked.map((c) => `${c.codec}/${c.hardwareAcceleration}`).sort()).toEqual([
      "av01.0.08M.08/prefer-hardware",
      "av01.0.08M.08/prefer-software",
      "avc1.640028/prefer-hardware",
      "avc1.640028/prefer-software",
    ]);
    expect(probe).toEqual(support(true, false, true, true));
    // Without WebCodecs at all, nothing is supported (and AV1 is still the choice).
    const none = await probeCodecs(undefined);
    expect(none).toEqual(support(false, false, false, false));
  });
});
