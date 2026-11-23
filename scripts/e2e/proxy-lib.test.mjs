import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { h264Guidance, h264Mode, h264Row, presentDiagnostics, task19Diagnostics, writeH264Stub } from "./proxy-lib.mjs";

const v1 = (decode, encode) => ({ codecs: { video: [{ codec: "av1", decode: "software", encode: "software", backends: ["dav1d"] }, { codec: "h264", decode, encode, backends: [] }] } });

test("the H.264 row of today's report and of a v2 one", () => {
  assert.deepEqual(h264Row(v1("none", "none")), { decode: false, encode: false, guidance: [] });
  assert.deepEqual(h264Row(v1("os", "os")), { decode: true, encode: true, guidance: [] });
  const plugin = { code: "codecPlugin", direction: "decode", fix: "Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them" };
  const v2 = { codecs: [{ codec: "h264", profile: "high", decode: "none", encode: "none", backends: [], guidance: [plugin] }] };
  assert.deepEqual(h264Row(v2), { decode: false, encode: false, guidance: [plugin] });
  assert.deepEqual(h264Row({}), { decode: false, encode: false, guidance: [] });
});

test("the H.264 mode by platform: encode where reported, refuse on Linux, skip elsewhere unless required", () => {
  const none = h264Row(v1("none", "none"));
  const os = h264Row(v1("os", "os"));
  assert.equal(h264Mode(os, "darwin", {}), "encode");
  assert.equal(h264Mode(os, "win32", {}), "encode");
  assert.equal(h264Mode(none, "linux", { FIN_REQUIRE_PLATFORM_CODECS: "1" }), "refuse");
  assert.equal(h264Mode(none, "darwin", {}), "skip");
  assert.equal(h264Mode(none, "win32", { FIN_REQUIRE_PLATFORM_CODECS: "0" }), "skip");
  assert.throws(() => h264Mode(none, "win32", { FIN_REQUIRE_PLATFORM_CODECS: "1" }), /FIN_REQUIRE_PLATFORM_CODECS=1/);
  // A decoder without an encoder cannot write the clip.
  assert.throws(() => h264Mode(h264Row(v1("os", "none")), "darwin", { FIN_REQUIRE_PLATFORM_CODECS: "1" }), /no H\.264 encoder/);
});

test("the container-only H.264 file: an avc1 entry and a chunk offset at the mdat payload", () => {
  const dir = mkdtempSync(join(tmpdir(), "proxy-lib-"));
  try {
    const path = join(dir, "h.mp4");
    writeH264Stub(path, { frames: 3 });
    const b = readFileSync(path);
    const at = (kind) => b.indexOf(Buffer.from(kind, "latin1"));
    assert.ok(at("avc1") > 0 && at("avcC") > at("avc1"));
    const stco = at("stco");
    const offset = b.readUInt32BE(stco + 12);
    assert.equal(b.toString("latin1", offset - 4, offset), "mdat");
    assert.equal(b.length - offset, 3 * 8);
    // Box sizes add up to the file.
    let pos = 0;
    while (pos < b.length) pos += b.readUInt32BE(pos);
    assert.equal(pos, b.length);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

const done = (kind, extra = {}) => ({ kind: "job.done", kv: 2, payload: { kind, outcome: "succeeded", ...extra } });
const media = (frames) => ({ codec: "av1", backend: "svt-av1", hw: false, resolution: "960x540", frames, rtFactorMilli: 4000, cacheHit: false, copyPath: "copy" });

test("today's diagnostics: capabilities, proxy and thumbs jobs, no path", () => {
  const caps = { kind: "media.capabilities", kv: 1, payload: {} };
  const ok = [caps, done("media.proxy"), done("media.proxy"), done("media.thumbs")];
  assert.equal(presentDiagnostics(ok, { proxyJobs: 2 }).length, 2);
  assert.throws(() => presentDiagnostics(ok, { proxyJobs: 3 }), /expected at least 3/);
  assert.throws(() => presentDiagnostics(ok.slice(1), { proxyJobs: 2 }), /no media.capabilities/);
  assert.throws(() => presentDiagnostics([...ok, done("media.proxy", { note: "/home/x/a.mp4" })], { proxyJobs: 2 }), /names an adapter or a path/);
});

test("the Task 19 assertions hold on the shape the plan names and fail on today's", () => {
  // The journal keeps each line's code (and batch) only.
  const caps = { kind: "media.capabilities", kv: 2, payload: { sandbox: "landlock", codecs: [{ codec: "h264", guidance: [{ code: "codecPlugin" }, { code: "codecPlugin" }] }] } };
  const good = [caps, done("media.proxy", { media: media(90) }), done("media.proxy", { media: media(60) }), done("media.thumbs", { media: media(3) })];
  task19Diagnostics(good, { platform: "linux", proxyFrames: [90, 60] });
  task19Diagnostics([{ ...caps, kv: 3 }, ...good.slice(1)], { platform: "linux", proxyFrames: [90, 60] }); // 6D: v3 is a superset
  assert.throws(() => task19Diagnostics([{ ...caps, kv: 1 }, ...good.slice(1)], { platform: "linux", proxyFrames: [90] }), /no media.capabilities v2/);
  assert.throws(() => task19Diagnostics([caps, done("media.proxy")], { platform: "linux", proxyFrames: [90] }), /no media object/);
  assert.throws(() => task19Diagnostics(good, { platform: "linux", proxyFrames: [30] }), /with 30 frames/);
  // A journal still naming 6B-2 for Linux's H.264 decoder is a regression (6B-2 Task 10).
  const stale = { ...caps, payload: { ...caps.payload, codecs: [{ codec: "h264", guidance: [{ code: "laterBatch", batch: "6B-2" }, { code: "codecPlugin" }] }] } };
  assert.throws(() => task19Diagnostics([stale, ...good.slice(1)], { platform: "linux", proxyFrames: [90, 60] }), /laterBatch/);
  assert.throws(() => task19Diagnostics([{ ...caps, payload: { ...caps.payload, codecs: [{ codec: "h264", guidance: [] }] } }, ...good.slice(1)], { platform: "linux", proxyFrames: [90, 60] }), /no codecPlugin/);
});

test("linux_h264_points_to_plugin: the report's H.264 row and the refusal carry the codec plugin's decode line (6B-2 Task 10)", () => {
  const plugin = { code: "codecPlugin", direction: "decode", fix: "Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them" };
  const exportLine = { code: "codecPlugin", direction: "encode", fix: "Linux has no OS H.264 encoder: the codec plugin exports H.264" };
  // As finisherd's `withGuidance` makes it: the refusal names the direction once, its lines are the
  // row's decode lines without their own `direction`.
  const line = { code: plugin.code, fix: plugin.fix };
  const refusal = { error: { code: "CODEC_UNAVAILABLE", details: { codec: "h264", direction: "decode", guidance: [line] }, fix: plugin.fix } };
  h264Guidance({ guidance: [plugin, exportLine] }, refusal);
  // The export line's words on a decode refusal, or a refusal for the encode side, do not count.
  const exportOnly = { code: exportLine.code, fix: exportLine.fix };
  assert.throws(() => h264Guidance({ guidance: [plugin, exportLine] }, { error: { ...refusal.error, details: { ...refusal.error.details, guidance: [exportOnly] } } }), /CODEC_UNAVAILABLE without/);
  assert.throws(() => h264Guidance({ guidance: [plugin, exportLine] }, { error: { ...refusal.error, details: { ...refusal.error.details, direction: "encode" } } }), /CODEC_UNAVAILABLE without/);
  assert.throws(() => h264Guidance({ guidance: [] }, refusal), /no codecPlugin decode/);
  // The export line alone does not say how to decode.
  assert.throws(() => h264Guidance({ guidance: [exportLine] }, refusal), /no codecPlugin decode/);
  assert.throws(() => h264Guidance({ guidance: [plugin] }, { error: { details: { codec: "h264" } } }), /CODEC_UNAVAILABLE without/);
  assert.throws(() => h264Guidance({ guidance: [plugin] }, { error: { code: "CODEC_UNAVAILABLE", details: { direction: "decode", guidance: [exportLine] } } }), /CODEC_UNAVAILABLE without/);
  // Guidance must be structured, not words in a message.
  assert.throws(() => h264Guidance({ guidance: [plugin] }, { error: { code: "CODEC_UNAVAILABLE", message: "codecPlugin", details: {} } }), /CODEC_UNAVAILABLE without/);
  // The 6B-1 shape is gone: a laterBatch 6B-2 row fails.
  const later = { code: "laterBatch", batch: "6B-2", direction: "decode", fix: "Linux decodes this codec from sub-project 6B-2" };
  assert.throws(() => h264Guidance({ guidance: [later] }, { error: { code: "CODEC_UNAVAILABLE", details: { guidance: [later] } } }), /no codecPlugin decode/);
});

test("thumbnails may report rtFactorMilli 0; a proxy may not", () => {
  const caps = { kind: "media.capabilities", kv: 2, payload: { sandbox: "landlock", codecs: [{ codec: "h264", guidance: [{ code: "codecPlugin" }] }] } };
  const thumbs = done("media.thumbs", { media: { ...media(3), rtFactorMilli: 0 } });
  task19Diagnostics([caps, done("media.proxy", { media: media(90) }), thumbs], { platform: "linux", proxyFrames: [90] });
  assert.throws(() => task19Diagnostics([caps, done("media.proxy", { media: { ...media(90), rtFactorMilli: 0 } })], { platform: "linux", proxyFrames: [90] }), /rtFactorMilli 0/);
});
