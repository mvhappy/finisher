// #771: a media job's result is stored as its worker wrote it, and only the answer renames the
// keys that broke one type per key. Each case is a literal stored result, with the old names, as
// a job row or the capability cache holds it: read through the answer's renames, and unchanged
// itself.
import { describe, expect, it } from "vitest";
import { capsAnswer } from "../src/media/caps.ts";
import { capsWire, hdrWire, listenWire, lookWire, renameKeys } from "../src/media/wire-names.ts";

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
    });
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
    });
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
      gpu: { backend: "vulkan", vendor: 1, device: 2 },
      worker: { renderVersion: 1, sandbox: "none", version: "0" },
    });
    const wire = capsAnswer(stored) as Record<string, any>;
    expect(wire.codecs[0]).toEqual({ codec: "h264", codecProfile: "high", bitDepth: 8, decode: "sw", encode: "hw", backends: [] });
    expect(wire.audioCodecs[0].codecProfile).toBe("heAac");
    expect("audio" in wire).toBe(false);
    expect(wire.encoders[0].exportQuality).toEqual({ pass: false, psnr: 30, ssim: 0.9, at: "2026-11-25T00:00:00Z", qualityGuidance: { code: "gpuDriver", fix: "update" } });
    expect(wire.gpu).toEqual({ backend: "vulkan", vendor: 1, deviceId: 2 });
    expect(wire.worker).toBe(stored.worker);
    expect(capsWire(capsWire(stored))).toEqual(capsWire(stored));
  });

  it("a stored deep probe's HDR reads with the wire names", () => {
    const stored = frozen({ mastering: { primaries: [[1, 2], [3, 4], [5, 6]], whitePoint: [7, 8], maxLuminance: 1, minLuminance: 0 }, dolbyVision: { profile: 8 } });
    expect(hdrWire(stored)).toEqual({ ...stored, mastering: { displayPrimaries: [[1, 2], [3, 4], [5, 6]], whitePoint: [7, 8], maxLuminance: 1, minLuminance: 0 } });
    expect(hdrWire(undefined)).toBeUndefined();
  });

  it("renames keep the key order and leave other values as they are", () => {
    expect(Object.keys(renameKeys({ a: 1, b: 2, c: 3 }, { b: "bee" }) as object)).toEqual(["a", "bee", "c"]);
    const same = { a: 1 };
    expect(renameKeys(same, { b: "bee" })).toBe(same);
    expect(renameKeys([1], { 0: "x" })).toEqual([1]);
    expect(renameKeys(null, { a: "b" })).toBeNull();
  });
});
