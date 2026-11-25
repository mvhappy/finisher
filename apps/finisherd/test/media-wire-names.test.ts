// #771: a media job's result is stored as its worker wrote it, and only the answer renames the
// keys that broke one type per key. Each case is a literal stored result, with the old names, as
// a job row or the capability cache holds it: read through the answer's renames, and unchanged
// itself.
import type { HdrInfo, ListenResult, LookResult, MediaCapabilities, RenderResult } from "@finisher/core-types";
import { FinRpcs } from "@finisher/contracts";
import { Schema } from "effect";
import { describe, expect, it } from "vitest";
import { capsAnswer } from "../src/media/caps.ts";
import { capsWire, hdrWire, listenWire, lookWire, renameKeys, renderWire } from "../src/media/wire-names.ts";

/** `media.render`'s answer type, as the RPC encodes it. */
const MediaRenderSuccess = (FinRpcs.requests.get("media.render") as unknown as { successSchema: Schema.Codec<unknown> }).successSchema;

const frozen = <T>(v: T): T => {
  if (v !== null && typeof v === "object") {
    for (const x of Object.values(v)) frozen(x);
    Object.freeze(v);
  }
  return v;
};

describe("the media answers' names (#771)", () => {
  it("a stored look result reads with the wire names, in its key order", () => {
    const stored = frozen({
      frames: [{ at: "1", file: "/p/workspace/shared/look/f1.png", width: 960, height: 540, plan: "ab12", source: "proxy" }],
      skipped: [{ at: "1", item: "c2", kind: "caption", code: "LAYER_UNAVAILABLE", details: { reason: "notYet" } }],
      adapter: { backend: "vulkan", deviceType: "discreteGpu", name: "GPU", vendor: 4318, device: 7937, software: false, adaptersSeen: 2, pick: "preferredType", pinned: false, pinSource: "none" },
      stats: { deviceReused: true, sourcesOpened: 1, sourcesReused: 0, workerJobs: 2, media: { codec: "h264", backend: "dav1d", hw: false, resolution: "hd1080", frames: 1, rtFactorMilli: 1, cacheHit: false, copyPath: "copy" } },
    } satisfies LookResult);
    const wire = lookWire(stored) as Record<string, any>;
    expect(Object.keys(wire)).toEqual(["stills", "skipped", "adapter", "stats"]);
    expect(wire.stills[0]).toEqual({ at: "1", path: "/p/workspace/shared/look/f1.png", width: 960, height: 540, planDigest: "ab12", source: "proxy" });
    expect(Object.keys(wire.stills[0])).toEqual(["at", "path", "width", "height", "planDigest", "source"]);
    expect(wire.skipped).toBe(stored.skipped);
    expect(wire.adapter.deviceId).toBe(7937);
    expect("device" in wire.adapter).toBe(false);
    expect(wire.stats.media.resolutionClass).toBe("hd1080");
    expect(stored.frames[0]!.file).toBe("/p/workspace/shared/look/f1.png");
    // an answer already in its wire form passes unchanged
    expect(lookWire(wire)).toEqual(wire);
  });

  it("a stored listen result reads with the wire names", () => {
    const stats = { integrated: -16, range: 0.4, clipped: { samples: 3, firstAt: "3/2" }, silences: [], loudest: [] };
    const stored = frozen({
      timeline: "t1",
      rev: 3,
      from: "0",
      to: "10",
      mix: stats,
      tracks: [{ track: "t2", stats }],
      notes: [{ code: "STRETCH_EXTREME", item: "c1", speed: "8" }, { code: "missingSource", asset: "a2", reason: "ORIGINALS_MISSING" }],
      stats: { sourcesFromCache: 1, sourcesDecoded: 0 },
    } satisfies ListenResult);
    const wire = listenWire(stored) as Record<string, any>;
    const w = { integrated: -16, loudnessRange: 0.4, clipped: { samples: 3, firstPosition: "3/2" }, silences: [], loudest: [] };
    expect(wire).toEqual({ ...stored, mix: w, tracks: [{ track: "t2", stats: w }], notes: [{ code: "STRETCH_EXTREME", item: "c1", itemSpeed: "8" }, stored.notes[1]] });
    expect(stored.mix.range).toBe(0.4);
  });

  it("a cached capability report reads with the wire names", () => {
    const stored = frozen({
      codecs: [{ codec: "h264", profile: "high", bitDepth: 8, decode: "sw", encode: "hw", backends: [] }],
      audio: [{ codec: "aac", profile: "heAac", decode: "sw", encode: "none", backends: [] }],
      encoders: [{ backend: "vaapi", class: "gpu", codec: "h264", hw: true, intraOnly: true, exportQuality: { pass: false, psnr: 30, ssim: 0.9, at: "2026-11-25T00:00:00Z", guidance: { code: "gpuDriver", fix: "update" } } }],
      gpu: { adaptersSeen: 1, backend: "vulkan", deviceType: "integratedGpu", name: "G", pick: "preferredType", pinSource: "none", pinned: false, software: false, vendor: 1, device: 2 },
      worker: { renderVersion: 1, sandbox: "none", version: "0" },
    } satisfies MediaCapabilities);
    const wire = capsAnswer(stored) as Record<string, any>;
    expect(wire.codecs[0]).toEqual({ codec: "h264", codecProfile: "high", bitDepth: 8, decode: "sw", encode: "hw", backends: [] });
    expect(wire.audioCodecs[0].codecProfile).toBe("heAac");
    expect("audio" in wire).toBe(false);
    expect(wire.encoders[0].exportQuality).toEqual({ pass: false, psnr: 30, ssim: 0.9, at: "2026-11-25T00:00:00Z", qualityGuidance: { code: "gpuDriver", fix: "update" } });
    expect(wire.gpu).toEqual({ adaptersSeen: 1, backend: "vulkan", deviceType: "integratedGpu", name: "G", pick: "preferredType", pinSource: "none", pinned: false, software: false, vendor: 1, deviceId: 2 });
    // #571: `worker` is a sandbox profile's state elsewhere; the answer names it `workerInfo`, as `fin media caps` does
    expect(wire.workerInfo).toBe(stored.worker);
    expect("worker" in wire).toBe(false);
    expect(capsWire(capsWire(stored))).toEqual(capsWire(stored));
  });

  it("a stored deep probe's HDR reads with the wire names", () => {
    const stored = frozen({ mastering: { primaries: [[1, 2], [3, 4], [5, 6]], whitePoint: [7, 8], maxLuminance: 1, minLuminance: 0 }, dolbyVision: { profile: 8, level: 6, rpu: true, enhancementLayer: false, baseLayer: true, compatibility: 1 } } satisfies HdrInfo);
    expect(hdrWire(stored)).toEqual({ ...stored, mastering: { displayPrimaries: [[1, 2], [3, 4], [5, 6]], whitePoint: [7, 8], maxLuminance: 1, minLuminance: 0 } });
    expect(hdrWire(undefined)).toBeUndefined();
  });

  it("a stored export report reads with the wire names, as fin render --json names it (#740 review B1)", () => {
    const m = { integrated: -14, range: 3.5 };
    const stored = frozen({
      report: {
        file: { external: false, name: "export.mp4" },
        bytes: 10,
        blake3: "b3",
        duration: "2",
        frames: 60,
        rate: "30",
        size: { width: 1920, height: 1080 },
        range: { from: "0", to: "2" },
        template: { name: "youtube-1080p", version: 2 },
        purpose: "export",
        video: { codec: "h264", profile: "high", encoder: "x264", class: "software", hw: false, bitrate: 8_000_000, level: 42 },
        audio: { codec: "aac", encoder: "fdk", rate: 48_000, channels: 2, bitrate: 192_000, priming: 1024, loudness: { before: m, after: m, gainDb: 0, limited: false, target: { integrated: -14 } } },
        avOffsetSamples: 0,
        fellBack: [],
        verify: { frames: 60, samples: 96_000, first: { ssim: 1 }, last: { ssim: 1 } },
        digests: { plan: "p", render: "r", mix: "x" },
        warnings: [],
        renderVersion: 1,
        audioVersion: 1,
        planSamples: [],
        rev: 3,
        branch: "main",
      },
      media: { codec: "h264", backend: "x264", hw: false, resolution: "hd1080", frames: 60, rtFactorMilli: 900, cacheHit: false, copyPath: "copy" },
    } satisfies RenderResult);
    const wire = renderWire(stored) as Record<string, any>;
    const w = { integrated: -14, loudnessRange: 3.5 };
    const r = wire.report;
    expect(Object.keys(r)).toEqual(["file", "bytes", "blake3", "duration", "frames", "rate", "dimensions", "range", "templateRef", "purpose", "video", "audio", "avOffsetSamples", "fellBack", "verify", "digests", "warnings", "renderVersion", "audioVersion", "planSamples", "rev", "branch"]);
    expect(r.dimensions).toEqual({ width: 1920, height: 1080 });
    expect(r.templateRef).toEqual({ name: "youtube-1080p", templateVersion: 2 });
    expect(r.video).toEqual({ codec: "h264", codecProfile: "high", encoderName: "x264", class: "software", hw: false, bitrate: 8_000_000, level: 42 });
    expect(r.audio).toEqual({ codec: "aac", encoderName: "fdk", sampleRate: 48_000, channels: 2, bitrate: 192_000, priming: 1024, loudness: { measuredBefore: w, measuredAfter: w, gainDb: 0, limited: false, loudnessTarget: { integrated: -14 } } });
    expect(r.digests).toEqual({ planDigest: "p", render: "r", mixDigest: "x" });
    expect(wire.media.resolutionClass).toBe("hd1080");
    expect(stored.report.size).toEqual({ width: 1920, height: 1080 });
    // the contract's type is the wire's: the answer passes its strict check, the stored form does not
    expect(JSON.stringify(Schema.encodeUnknownSync(MediaRenderSuccess)(wire))).toBe(JSON.stringify(wire));
    expect(() => Schema.decodeUnknownSync(MediaRenderSuccess)(stored)).toThrow();
    expect(renderWire(wire)).toEqual(wire);
    expect(renderWire({ job: "j1", state: "queued" })).toEqual({ job: "j1", state: "queued" });
  });

  it("renames keep the key order and leave other values as they are", () => {
    expect(Object.keys(renameKeys({ a: 1, b: 2, c: 3 }, { b: "bee" }) as object)).toEqual(["a", "bee", "c"]);
    const same = { a: 1 };
    expect(renameKeys(same, { b: "bee" })).toBe(same);
    expect(renameKeys([1], { 0: "x" })).toEqual([1]);
    expect(renameKeys(null, { a: "b" })).toBeNull();
  });
});
