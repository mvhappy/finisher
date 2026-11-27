// #224's memory preflight (the owner's decision of 2026-11-26): a media job whose sources'
// sample tables need more than the job's memory rule gives it on this host is refused before it
// runs, `MEDIA_LIMIT {limit: memory, needed, allowed}`; small sources never are, and a source
// whose counts are unknown runs (the workers' own limits stay its backstop).
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import type { WaveParams } from "@finisher/core-types";
import { mediaPcmPlan } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import type { KindSpec, MemoryAllowance, MemoryRule } from "../src/jobs/kinds.ts";
import { mediaFramesKind } from "../src/jobs/kinds/media.frames.ts";
import { MEDIA_MEMORY, mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { mediaListenKind } from "../src/jobs/kinds/media.listen.ts";
import { mediaPcmKind } from "../src/jobs/kinds/media.pcm.ts";
import { mediaPreviewFramesKind } from "../src/jobs/kinds/media.previewFrames.ts";
import { mediaProbeDeepKind } from "../src/jobs/kinds/media.probeDeep.ts";
import { mediaProxyKind } from "../src/jobs/kinds/media.proxy.ts";
import { mediaRenderKind } from "../src/jobs/kinds/media.render.ts";
import { mediaThumbsKind } from "../src/jobs/kinds/media.thumbs.ts";
import { mediaWaveformKind } from "../src/jobs/kinds/media.waveform.ts";
import { memoryAllowance } from "../src/jobs/runner.ts";
import { listenReaders, type MixItem, mixItems, poolSize, renderReaders } from "../src/media/audio-readers.ts";
import { listenTables, lookTables } from "../src/media/prepared-tables.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE } from "../src/media/memory.ts";
import {
  AUDIO_DECODER_BYTES,
  FRAME_BUDGET_BYTES,
  RENDER_FRAMES_OPEN,
  type SourceTables,
  TABLE_BASE_BYTES,
  TABLE_BYTES,
  exportTables,
  memoryCheck,
  sourceTables,
  tableMemory,
  tablesHost,
  tablesOf,
} from "../src/media/table-memory.ts";
import { makeWaveService } from "../src/media/wave.ts";
import { fakeFp2 } from "./support/media.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";

afterEach(closeTestEngines);

const MiB = 1 << 20;
const GiB = 1024 * MiB;
/** The workers' sample cap (`fin_probe::WORKER_MAX_SAMPLES`). */
const CAP = 1 << 24;

/** What `rule` allows a job on a host of `ram` bytes with kernel limits, as the engine resolves it. */
const allowedOn = (rule: MemoryRule, ram: number): MemoryAllowance => {
  const env = { host: { caps: () => ({ cgroupMemory: true }) }, totalMem: ram } as never;
  return memoryAllowance(env, { priority: "normal", params: {} } as never, { memory: rule } as never, {} as never)!;
};

/** A source of `hours` at `fps` with 48 kHz audio, as an asset stores its probe facts. */
const asset = (hours: number, fps: number, audio = true) => ({
  kind: "media",
  duration: `${hours * 3600}`,
  video: { width: 3840, height: 2160, rate: `${fps}` },
  ...(audio ? { audio: { sampleRate: 48_000, channels: 2 } } : {}),
});

const atCap: SourceTables = { asset: "long", video: CAP, audio: CAP };

const none = () => undefined;
const projects = { onBranch: () => Effect.die("unused"), prepareMediaJob: () => Effect.die("unused"), dirOf: none } as never;
const deps = { serverData: "/sd", projects, cache: none, report: none } as never;

/** Every kind the preflight covers, as registered. */
const KINDS: ReadonlyArray<KindSpec<never, unknown>> = [
  mediaProxyKind(deps),
  mediaThumbsKind(deps),
  mediaFramesKind(deps),
  mediaProbeDeepKind(deps),
  mediaPcmKind(deps),
  mediaWaveformKind(deps),
  mediaListenKind(deps),
  mediaRenderKind(deps),
  mediaLookKind(deps),
  mediaPreviewFramesKind(deps),
] as never;

const kind = (name: string): KindSpec<never, unknown> => KINDS.find((k) => k.kind === name)!;
const check = (name: string, sources: ReadonlyArray<SourceTables | undefined>, allowed: MemoryAllowance) => kind(name).memoryCheck!({ params: {} as never, host: tablesHost(sources) }, allowed);
/** A look's or a preview frame's check after its `prepare`: the sources in its `extra`. */
const checkPrepared = (name: string, tables: ReadonlyArray<SourceTables>, allowed: MemoryAllowance) => kind(name).memoryCheck!({ params: {} as never, host: undefined, extra: { planSamples: [], tables } }, allowed);

describe("the estimate", () => {
  test("the per-sample costs come out a little above the measured peaks at the cap (fin-probe worker_memory)", () => {
    // A full open (a frame reader) peaked at 3,264 MiB, under WORKER_HEAP_PEAK (3.5 GiB).
    const full = tableMemory([atCap], { frames: 1 }) - TABLE_BASE_BYTES;
    expect(full).toBeGreaterThanOrEqual(3264 * MiB);
    expect(full).toBeLessThanOrEqual(3584 * MiB);
    // The audio track alone peaked at up to 1,665 MiB.
    expect(tableMemory([atCap], { audio: 1 }) - TABLE_BASE_BYTES).toBeGreaterThanOrEqual(1665 * MiB);
    // Held tables add up; the largest build counts once; the open cache's frames go on the base.
    const held = CAP * (TABLE_BYTES.videoHeld + 2 * TABLE_BYTES.audioHeld + TABLE_BYTES.copy);
    const build = CAP * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld);
    expect(tableMemory([atCap], { frames: 1, audio: 1, copies: 1 })).toBe(TABLE_BASE_BYTES + held + build);
    expect(tableMemory([atCap], { frames: 1, audio: 1, copies: 1, frameBudget: true })).toBe(TABLE_BASE_BYTES + FRAME_BUDGET_BYTES + held + build);
    // A source's own counts win over the kind's: an MP4's three decoders share one table (#788),
    // another container's hold one each; a decoder's own state either way.
    const D = AUDIO_DECODER_BYTES;
    expect(tableMemory([{ ...atCap, readers: 3, copies: 0, shared: true }], { frames: 1, audio: 1, copies: 1 })).toBe(
      TABLE_BASE_BYTES + CAP * (TABLE_BYTES.videoHeld + 2 * TABLE_BYTES.audioHeld) + 3 * D + build,
    );
    expect(tableMemory([{ ...atCap, readers: 3, copies: 0 }], { frames: 1, audio: 1, copies: 1 })).toBe(TABLE_BASE_BYTES + CAP * (TABLE_BYTES.videoHeld + 4 * TABLE_BYTES.audioHeld) + 3 * D + build);
  });

  test("counts come from the probe facts an asset stores", () => {
    expect(sourceTables(asset(2, 60), "a1")).toEqual({ asset: "a1", video: 432_000, audio: 337_500 });
    expect(sourceTables({ duration: "10", video: { rate: "30000/1001" } })).toEqual({ video: 300, audio: 0 });
    expect(sourceTables({ duration: "60", audio: { sampleRate: 44_100, channels: 1 } })).toEqual({ video: 0, audio: 2584 });
    // An MP4/MOV original's audio readers share one table (#788); the file name says which.
    for (const path of ["clips/a.mp4", "A.MOV", "b.m4a"]) expect(sourceTables({ ...asset(1, 30), location: { root: "r", path } })?.shared).toBe(true);
    for (const path of ["a.caf", "a.wav", "mp4", "a.mp4.flac"]) expect(sourceTables({ ...asset(1, 30), location: { root: "r", path } })?.shared).toBeUndefined();
    // Unknown: no duration, no track counted, not a media asset's facts.
    expect(sourceTables({ video: { rate: "30" } })).toBeUndefined();
    expect(sourceTables({ duration: "10" })).toBeUndefined();
    expect(sourceTables({ kind: "image", image: { width: 10, height: 10 } })).toBeUndefined();
    expect(sourceTables(null)).toBeUndefined();
    expect(exportTables(7200 * 30, 7200 * 48_000)).toEqual({ video: 216_000, audio: 337_500, frames: 1, readers: 1, export: true });
  });

  test("a job's host is read defensively", () => {
    expect(tablesOf(undefined)).toEqual([]);
    expect(tablesOf({ tables: "x" })).toEqual([]);
    expect(tablesOf({ tables: [{ asset: 3, video: -1, audio: 1.5, readers: -2, shared: "yes" }, null, { video: 10, frames: 0, copies: 2, shared: true }] })).toEqual([
      { video: 0, audio: 0 },
      { video: 10, audio: 0, frames: 0, copies: 2, shared: true },
    ]);
    expect(tablesHost([undefined])).toBeUndefined();
  });

  test("the allowance says whether the RAM's share or the rule's cap bound it", () => {
    expect(allowedOn(BATCH_MEMORY, 8 * GiB)).toEqual({ bytes: 2 * GiB, ramBound: true });
    expect(allowedOn(BATCH_MEMORY, 64 * GiB)).toEqual({ bytes: 6 * GiB, ramBound: false });
    expect(allowedOn(BATCH_MEMORY, 24 * GiB)).toEqual({ bytes: 6 * GiB, ramBound: false });
    expect(allowedOn(BATCH_MEMORY_LARGE, 16 * GiB).ramBound).toBe(true);
    expect(allowedOn({ fixedMiB: 64 }, 64 * GiB)).toEqual({ bytes: 64 * MiB, ramBound: false });
  });

  test("normal sources pass on an 8 GiB host's rules", () => {
    const small = 8 * GiB;
    const two = (id: string) => sourceTables(asset(2, 60), id);
    // A 2 h 4K source at 60 fps: a proxy, thumbnails, a frame feed, a deep probe, its audio.
    for (const name of ["media.proxy", "media.thumbs", "media.frames", "media.probeDeep", "media.pcm", "media.waveform", "media.listen"]) {
      expect(check(name, [two("a")], allowedOn(BATCH_MEMORY, small))).toBeUndefined();
      expect(check(name, [two("a")], allowedOn(BATCH_MEMORY_LARGE, small))).toBeUndefined();
    }
    // A 1080p render of it with its export; a 4K render of eight of them.
    const exported = exportTables(2 * 3600 * 60, 2 * 3600 * 48_000);
    expect(check("media.render", [two("a"), exported], allowedOn(BATCH_MEMORY, small))).toBeUndefined();
    const eight = Array.from({ length: 8 }, (_, i) => two(`a${i}`));
    expect(check("media.render", [...eight, exported], allowedOn(BATCH_MEMORY_LARGE, small))).toBeUndefined();
    // A look and a preview frame of eight of them, proxied or not, on its rule (half the RAM).
    for (const name of ["media.look", "media.previewFrames"]) {
      expect(checkPrepared(name, eight.map((t, i) => ({ ...t!, frames: 1, copies: i % 2 })), allowedOn(MEDIA_MEMORY, small))).toBeUndefined();
    }
  });

  test("a source at the cap is refused where the RAM's share binds, with more memory as the fix", () => {
    for (const ram of [8 * GiB, 16 * GiB]) {
      const allowed = allowedOn(BATCH_MEMORY, ram);
      const e = check("media.proxy", [atCap], allowed);
      expect(e?.code).toBe("MEDIA_LIMIT");
      expect(e?.details).toEqual({ limit: "memory", needed: tableMemory([atCap], { frames: 1, audio: 1, copies: 1 }), allowed: allowed.bytes, asset: "long" });
      expect(e?.message).toContain(`and this machine allows it ${ram === 8 * GiB ? "2,048" : "4,096"} MiB`);
      expect(e?.message).toContain("asset long is the longest");
      expect(e?.fix).toContain("more memory");
      expect(e?.fix).not.toContain("fewer long sources");
    }
  });

  test("a source at the cap is accepted where the cap binds (64 GiB), by every kind", () => {
    for (const name of ["media.proxy", "media.thumbs", "media.frames", "media.probeDeep", "media.pcm", "media.waveform", "media.listen", "media.render"]) {
      expect(check(name, [atCap], allowedOn(BATCH_MEMORY, 64 * GiB))).toBeUndefined();
      expect(check(name, [atCap], allowedOn(BATCH_MEMORY_LARGE, 64 * GiB))).toBeUndefined();
    }
    for (const name of ["media.look", "media.previewFrames"]) expect(checkPrepared(name, [{ ...atCap, frames: 1, copies: 1 }], allowedOn(MEDIA_MEMORY, 64 * GiB))).toBeUndefined();
  });

  test("past the rule's cap no machine helps: the fix is shorter sources or fewer at once", () => {
    const tenMi = (id: string): SourceTables => ({ asset: id, video: 10 << 20, audio: 10 << 20 });
    const allowed = allowedOn(BATCH_MEMORY, 64 * GiB);
    expect(check("media.render", [tenMi("a")], allowed)).toBeUndefined();
    const e = check("media.render", [tenMi("a"), tenMi("b"), tenMi("c")], allowed);
    expect(e?.code).toBe("MEDIA_LIMIT");
    expect((e?.details as { needed: number }).needed).toBeGreaterThan(allowed.bytes);
    expect(e?.message).toContain("a media.render job may use at most 6,144 MiB on any machine");
    expect(e?.fix).not.toContain("more memory");
    expect(e?.fix).toContain("trim or split the long source");
    expect(e?.fix).toContain("fewer long sources at once");
  });

  test("frame readers of those open at once, and each source's audio readers", () => {
    const src: SourceTables = { video: 1000, audio: 1000 };
    const frame = 1000 * (TABLE_BYTES.videoHeld + TABLE_BYTES.audioHeld);
    const audio = 1000 * TABLE_BYTES.audioHeld;
    const build = 1000 * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld);
    const base = TABLE_BASE_BYTES + FRAME_BUDGET_BYTES;
    const profile = { frames: 1, audio: 1, framesOpen: 9, frameBudget: true };
    // Twelve sources: nine frame readers, twelve audio readers.
    expect(tableMemory(Array.from({ length: 12 }, () => src), profile)).toBe(base + 9 * frame + 12 * audio + build);
    // A source whose mix opens three decoders counts one table and three decoders (#788); one
    // with no picture no frame reader; one the mix does not play no audio reader.
    const D = AUDIO_DECODER_BYTES;
    expect(tableMemory([{ ...src, readers: 3, shared: true }], profile)).toBe(base + frame + audio + 3 * D + build);
    expect(tableMemory([{ ...src, readers: 3 }], profile)).toBe(base + frame + 3 * (audio + D) + build);
    expect(tableMemory([{ video: 0, audio: 1000, readers: 1 }], profile)).toBe(base + audio + D + build);
    expect(tableMemory([{ ...src, readers: 0 }], profile)).toBe(base + frame + build);
  });

  test("a render's phases never overlap: the larger counts", () => {
    const VH = TABLE_BYTES.videoHeld;
    const AH = TABLE_BYTES.audioHeld;
    const AX = TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld;
    const VX = TABLE_BYTES.videoPeak - TABLE_BYTES.videoHeld;
    const profile = { frames: 1, audio: 1, framesOpen: RENDER_FRAMES_OPEN, frameBudget: true, phases: true };
    const exported = exportTables(1000, 1024 * 1000)!;
    const D = AUDIO_DECODER_BYTES;
    // The mix's pools: many decoders of one long source over its one table, no frames.
    const mix = 1000 * AH + 50 * D + 1000 * AX;
    // The pictures: its frame reader, the export's frame and audio readers, the frame budget.
    const pictures = FRAME_BUDGET_BYTES + 1000 * (VH + AH) + 1000 * (VH + AH) + 1000 * AH + D + 1000 * Math.max(VX, AX);
    expect(tableMemory([{ video: 1000, audio: 1000, readers: 50, shared: true }, exported], profile)).toBe(TABLE_BASE_BYTES + Math.max(mix, pictures));
    // Not an MP4: a table per decoder.
    expect(tableMemory([{ video: 1000, audio: 1000, readers: 50 }, exported], profile)).toBe(TABLE_BASE_BYTES + Math.max(1000 * 50 * AH + 50 * D + 1000 * AX, pictures));
    // 400 decoders are 800 MiB beside the table, still under the pictures' frame budget.
    const many = 100_000 * AH + 400 * D + 100_000 * AX;
    const manyPictures = FRAME_BUDGET_BYTES + 1000 * (VH + 2 * AH) + 100_000 * AH + 1000 * VH + D + 100_000 * AX;
    expect(many).toBeLessThan(manyPictures);
    expect(tableMemory([{ video: 1000, audio: 100_000, readers: 400, shared: true }, exported], profile)).toBe(TABLE_BASE_BYTES + manyPictures);
    expect(tableMemory([{ video: 1000, audio: 100_000, readers: 600, shared: true }, exported], profile)).toBe(TABLE_BASE_BYTES + 100_000 * AH + 600 * D + 100_000 * AX);
  });

  test("unknown counts never refuse", () => {
    for (const k of KINDS) {
      const allowed = { bytes: 1, ramBound: true };
      expect(k.memoryCheck!({ params: {} as never, host: undefined }, allowed)).toBeUndefined();
      expect(k.memoryCheck!({ params: {} as never, host: tablesHost([sourceTables({})]), extra: { planSamples: [] } }, allowed)).toBeUndefined();
    }
  });
});

describe("a mix's audio readers", () => {
  const item = (asset: string, start: number, end: number, sourceIn: number, track = "t"): MixItem => ({ asset, track, start, end, sourceIn, sourceOut: sourceIn + end - start });

  test("cuts forward walk one decoder; overlaps and cuts back add one each", () => {
    expect(poolSize([item("a", 0, 10, 0), item("a", 10, 20, 30), item("a", 20, 30, 60)])).toBe(1);
    // An item's decoder is freed at the end of the 1 s block it ended in: a cut inside one opens another.
    expect(poolSize([item("a", 0, 10.5, 0), item("a", 10.5, 20, 30)])).toBe(2);
    expect(poolSize([item("a", 0, 10.5, 0), item("a", 10.5, 20, 30), item("a", 20, 30, 60)])).toBe(2);
    expect(poolSize([item("a", 0.25, 10.25, 0), item("a", 10.25, 20, 30)], 0.25)).toBe(1);
    expect(poolSize([item("a", 0, 10, 0), item("a", 5, 15, 100)])).toBe(2);
    expect(poolSize([item("a", 0, 10, 50), item("a", 10, 20, 0)])).toBe(2);
    // A freed decoder past the read point is not reused; one at or before it is.
    expect(poolSize([item("a", 0, 10, 50), item("a", 10, 20, 0), item("a", 20, 30, 70)])).toBe(2);
  });

  test("a listen keeps the whole mix and each outer track's pass alive; a render one pass", () => {
    const its = [item("a", 0, 10, 0, "v1"), item("a", 10, 20, 10, "v2"), item("b", 0, 5, 0, "v1")];
    expect(renderReaders(its)).toEqual(new Map([["a", 1], ["b", 1]]));
    expect(listenReaders(its)).toEqual(new Map([["a", 3], ["b", 2]]));
  });

  test("the timeline's clips in range, nested ones through their window", () => {
    const clip = (asset: string, start: string, duration: string, sourceIn = "0") => ({ kind: "clip", asset, start, duration, sourceIn, id: `${asset}${start}` });
    const inner = { id: "t2", tracks: [{ id: "i1", kind: "audio", items: [clip("deep", "0", "100", "7")] }] };
    const tl = {
      id: "t1",
      // A nested timeline sounds on any track; a clip only on an audio track.
      tracks: [
        { id: "v1", kind: "audio", items: [clip("a", "0", "10"), clip("b", "10", "10", "5")] },
        { id: "v2", kind: "video", items: [clip("pic", "0", "30"), { kind: "nested", timeline: "t2", start: "20", duration: "5", sourceIn: "30", id: "n" }] },
      ],
    };
    expect(mixItems([tl, inner], tl, 0, 10)).toEqual([{ asset: "a", track: "v1", start: 0, end: 10, sourceIn: 0, sourceOut: 10 }]);
    expect(mixItems([tl, inner], tl, 15, 25)).toEqual([
      { asset: "b", track: "v1", start: 15, end: 20, sourceIn: 10, sourceOut: 15 },
      { asset: "deep", track: "v2", start: 20, end: 25, sourceIn: 37, sourceOut: 42 },
    ]);
  });

  test("only what the mix plays: linked video clips, muted and unsoloed tracks are not read", () => {
    const clip = (asset: string, start: string) => ({ kind: "clip", asset, start, duration: "10", sourceIn: start, id: `${asset}${start}` });
    const cuts = (id: string, kind: string, extra: object = {}) => ({ id, kind, items: [clip("a", "0"), clip("a", "10")], ...extra });
    const linked = { id: "t", tracks: [cuts("V1", "video"), cuts("A1", "audio")] };
    expect(renderReaders(mixItems([linked], linked, 0, 20))).toEqual(new Map([["a", 1]]));
    expect(listenReaders(mixItems([linked], linked, 0, 20))).toEqual(new Map([["a", 2]]));
    const muted = { id: "t", tracks: [cuts("A1", "audio", { mute: true }), cuts("A2", "audio")] };
    expect(mixItems([muted], muted, 0, 20).map((i) => i.track)).toEqual(["A2", "A2"]);
    const soloed = { id: "t", tracks: [cuts("A1", "audio"), cuts("A2", "audio", { solo: true }), cuts("A3", "audio", { solo: true, mute: true })] };
    expect(mixItems([soloed], soloed, 0, 20).map((i) => i.track)).toEqual(["A2", "A2"]);
  });

  test("an interview edit of one 2 h MP4 source passes an 8 GiB host's rules (review of e425fa4f0, #788)", () => {
    // 300 cuts of 24 s of one 25 fps source with 48 kHz audio, linked or not, straight or jumping.
    const facts = { duration: "7200", video: { rate: "25" }, audio: { sampleRate: 48_000 }, location: { root: "r", path: "interview.mp4" } };
    const listened: number[] = [];
    let seed = 7;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648), seed / 2147483648);
    const render = allowedOn(BATCH_MEMORY, 8 * GiB);
    for (const jump of [0, 0.1, 0.2, 1]) {
      const at: Array<{ si: number; t: number }> = [];
      let s = 0;
      for (let i = 0; i < 300; i++) {
        const si = rnd() < jump ? Math.floor(rnd() * (7200 - 24)) : s + 24 <= 7200 ? s : 0;
        s = si + 24;
        at.push({ si, t: i * 24 });
      }
      const mk = (pre: string) => at.map((x, i) => ({ id: `${pre}${i}`, kind: "clip", asset: "a", start: `${x.t}`, duration: "24", sourceIn: `${x.si}` }));
      for (const av of [false, true]) {
        const tl = { id: "t", tracks: [...(av ? [{ id: "V1", kind: "video", items: mk("v") }] : []), { id: "A1", kind: "audio", items: mk("a") }] };
        const items = mixItems([tl], tl, 0, 7200);
        const src = (n: number) => ({ ...sourceTables(facts, "a")!, readers: n });
        expect(check("media.render", [src(renderReaders(items).get("a")!), exportTables(7200 * 25, 7200 * 48_000)], render), `render jump ${jump} av ${av}`).toBeUndefined();
        expect(checkPrepared("media.listen", [src(listenReaders(items).get("a")!)], render), `listen jump ${jump} av ${av}`).toBeUndefined();
        if (!av) listened.push(Math.round(tableMemory([src(listenReaders(items).get("a")!)], { audio: 1 }) / MiB));
      }
    }
    // The spec's figures: straight cuts on whole seconds (one decoder in the mix and one in the
    // track's pass) 550 MiB, every cut random (64 decoders) 674 MiB, one table between them.
    expect(listened).toEqual([550, 578, 594, 674]);
    // A source at the cap is still refused there.
    expect(check("media.render", [{ ...atCap, readers: 1 }], render)?.code).toBe("MEDIA_LIMIT");
    expect(checkPrepared("media.listen", [{ ...atCap, readers: 2 }], render)?.code).toBe("MEDIA_LIMIT");
  });

  test("frame-aligned cuts, which end inside the mixes' 1 s blocks, on two tracks: a render passes, a listen of an MP4 too, of a CAF as its pools grow (review of 6153dc8cb, #788)", () => {
    // 300 cuts of 601 frames (24.04 s) at 25 fps, starting and cut on frames, on A1 and A2 alike.
    const SRC = 7200 * 25;
    const DUR = 601;
    const render = allowedOn(BATCH_MEMORY, 8 * GiB);
    const mib = (b: number) => Math.round(b / MiB);
    const listened: Record<string, Array<[number, string]>> = {};
    for (const path of ["a.mp4", "a.caf"]) {
      const facts = { duration: "7200", video: { rate: "25" }, audio: { sampleRate: 48_000 }, location: { root: "r", path } };
      let seed = 7;
      const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648), seed / 2147483648);
      listened[path] = [];
      for (const jump of [0, 0.1, 0.2, 1]) {
        const at: Array<{ si: number; t: number }> = [];
        let s = 0;
        for (let i = 0; i < 300; i++) {
          const si = rnd() < jump ? Math.floor(rnd() * (SRC - DUR)) : s + DUR <= SRC ? s : 0;
          s = si + DUR;
          at.push({ si, t: i * DUR });
        }
        const mk = (pre: string) => at.map((x, i) => ({ id: `${pre}${i}`, kind: "clip", asset: "a", start: `${x.t}/25`, duration: `${DUR}/25`, sourceIn: `${x.si}/25` }));
        const tl = { id: "t", tracks: [{ id: "V1", kind: "video", items: mk("v") }, { id: "A1", kind: "audio", items: mk("a") }, { id: "A2", kind: "audio", items: mk("b") }] };
        const items = mixItems([tl], tl, 0, (300 * DUR) / 25);
        // Straight cuts end inside a block: the next one takes a second decoder (the cuts before the
        // last, which wraps back to the source's start: a cut back, a third).
        if (jump === 0) {
          const a1 = items.filter((i) => i.track === "A1");
          expect(poolSize(a1.slice(0, 299))).toBe(2);
          expect(poolSize(a1)).toBe(3);
          // The spec's figure for frame-aligned cuts on one track of an MP4: three decoders in
          // the mix and three in the track's pass, 558 MiB.
          if (path === "a.mp4") expect(Math.round(tableMemory([{ ...sourceTables(facts, "a")!, readers: listenReaders(a1).get("a")! }], { audio: 1 }) / MiB)).toBe(558);
        }
        const src = (n: number) => ({ ...sourceTables(facts, "a")!, readers: n });
        const profile = { frames: 1, audio: 1, framesOpen: RENDER_FRAMES_OPEN, frameBudget: true, phases: true };
        const needed = tableMemory([src(renderReaders(items).get("a")!), exportTables(300 * DUR, 300 * DUR * 1920)!], profile);
        // The pictures phase: the export's audio reader is a table and a decoder (+2 MiB).
        expect(mib(needed), `render jump ${jump}`).toBe(1633);
        expect(check("media.render", [src(renderReaders(items).get("a")!), exportTables(300 * DUR, 300 * DUR * 1920)], render)).toBeUndefined();
        const heard = tableMemory([src(listenReaders(items).get("a")!)], { audio: 1 });
        const refused = checkPrepared("media.listen", [src(listenReaders(items).get("a")!)], render);
        listened[path]!.push([mib(heard), refused?.code ?? "runs"]);
      }
    }
    // Every cut random with both tracks cut alike: the whole mix holds two of the asset's items
    // at every moment and each pass its own pool, 132 decoders with no pcm48 entry (a listen's
    // usual case reads the entry instead). They share the asset's one table (#788): 512 MiB base,
    // 12.9 MiB held and 20.9 MiB built (337,500 packets at 40 and 65 bytes), 2 MiB a decoder, so
    // 810 MiB where a table each was 2,232 MiB (refused on this host); 20 % jumps 730, not 1,717.
    expect(listened["a.mp4"]).toEqual([
      [570, "runs"],
      [666, "runs"],
      [730, "runs"],
      [810, "runs"],
    ]);
    // A CAF's decoders each parse their own table (symphonia's reader), as before #788, and add
    // their own state: 512 + 132 × (12.9 + 2) + 20.9 MiB, refused here.
    expect(listened["a.caf"]).toEqual([
      [711, "runs"],
      [1425, "runs"],
      [1901, "runs"],
      [2496, "MEDIA_LIMIT"],
    ]);
    expect(Math.round(512 + 132 * ((337_500 * 40) / MiB + 2) + (337_500 * 65) / MiB)).toBe(2496);
    expect(Math.round(512 + (337_500 * 105) / MiB + 132 * 2)).toBe(810);
  });

  test("a thousand cuts of one 2 h MP4 source in random order: its decoders share one table, so a listen passes an 8 GiB host (#788)", () => {
    const facts = { duration: "7200", video: { rate: "25" }, audio: { sampleRate: 48_000 }, location: { root: "r", path: "a.mp4" } };
    let seed = 7;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648), seed / 2147483648);
    // 1,000 cuts of 7.2 s, each from a random second of the source.
    const items = Array.from({ length: 1000 }, (_, i) => ({ id: `a${i}`, kind: "clip", asset: "a", start: `${i * 36}/5`, duration: "36/5", sourceIn: `${Math.floor(rnd() * 7192)}` }));
    const tl = { id: "t", tracks: [{ id: "A1", kind: "audio", items }] };
    const readers = listenReaders(mixItems([tl], tl, 0, 7200)).get("a")!;
    expect(readers).toBe(118);
    const needed = tableMemory([{ ...sourceTables(facts, "a")!, readers }], { audio: 1 });
    // 512 MiB base, the table's 337,500 packets at 105 bytes built, 2 MiB a decoder: 782 MiB, where
    // a table each was 2,052 MiB, over the 2,048 MiB this host allows.
    expect(Math.round(needed / MiB)).toBe(782);
    expect(Math.round((TABLE_BASE_BYTES + readers * 337_500 * TABLE_BYTES.audioHeld + 337_500 * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld)) / MiB)).toBe(2052);
    expect(checkPrepared("media.listen", [{ ...sourceTables(facts, "a")!, readers }], allowedOn(BATCH_MEMORY, 8 * GiB))).toBeUndefined();
  });

  test("eight 2 h 60 fps MP4 sources in one 1080p render stay refused on an 8 GiB host: the pictures' phase, not the pools (#788)", () => {
    const facts = (i: number) => ({ ...asset(2, 60), location: { root: "r", path: `cam${i}.mov` } });
    const cams = Array.from({ length: 8 }, (_, i) => ({ ...sourceTables(facts(i), `cam${i}`)!, readers: 1 }));
    expect(cams.every((c) => c.shared === true && c.video === 432_000 && c.audio === 337_500)).toBe(true);
    const exported = exportTables(7200 * 60, 7200 * 48_000)!;
    const profile = { frames: 1, audio: 1, framesOpen: RENDER_FRAMES_OPEN, frameBudget: true, phases: true };
    expect(Math.round(tableMemory([...cams, exported], profile) / MiB)).toBe(2077);
    expect(check("media.render", [...cams, exported], allowedOn(BATCH_MEMORY, 8 * GiB))?.code).toBe("MEDIA_LIMIT");
  });
});

describe("a listen's sources, after prepare", () => {
  test("decoded assets with their pools; one its pcm48 entry gives holds no table", async () => {
    const dir = mkdtempSync(join(tmpdir(), "fin-listen-tables-"));
    try {
      const clip = (asset: string, start: string, sourceIn: string) => ({ kind: "clip", asset, start, duration: "10", sourceIn, id: `${asset}${start}` });
      const tl = { id: "t", tracks: [{ id: "A1", kind: "audio", items: [clip("a", "0", "50"), clip("a", "10", "0"), clip("b", "0", "0")] }, { id: "A2", kind: "audio", items: [clip("c", "0", "0")] }] };
      const snapshot = { branch: "main", rev: 1, project: { timelines: [tl], assets: { a: asset(1, 30), b: asset(1, 30), c: asset(1, 30) } } };
      writeFileSync(join(dir, "snapshot.json"), JSON.stringify(snapshot));
      writeFileSync(join(dir, "manifest.json"), JSON.stringify({ version: 1, assets: [], pcm: { b: { key: "k", input: "cache:k" } } }));
      const counted = (id: string, readers: number) => ({ asset: id, video: 108_000, audio: 168_750, readers });
      // `a` cuts back: two decoders in the mix and two in A1's pass; `c` one in each.
      expect(await listenTables(dir, "t", "0", "20")).toEqual({ tables: [counted("a", 4), counted("c", 2)] });
      expect(await listenTables(dir, "nope", "0", "20")).toEqual({});
      writeFileSync(join(dir, "snapshot.json"), "{");
      expect(await listenTables(dir, "t", "0", "20")).toEqual({});
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("a look's and a preview frame's sources, after prepare", () => {
  test("the manifest's media assets with their facts: a proxied one's table copied", async () => {
    const dir = mkdtempSync(join(tmpdir(), "fin-look-tables-"));
    try {
      const manifest = { version: 1, assets: [{ asset: "a", kind: "media", proxies: [{ tier: "1080" }] }, { asset: "b", kind: "media" }, { asset: "img", kind: "image" }, { asset: "c", kind: "media" }] };
      const snapshot = { branch: "main", rev: 1, project: { assets: { a: asset(1, 30), b: asset(2, 60, false), img: { kind: "image" }, c: { kind: "media" } } } };
      writeFileSync(join(dir, "manifest.json"), JSON.stringify(manifest));
      writeFileSync(join(dir, "snapshot.json"), JSON.stringify(snapshot));
      expect(await lookTables(dir)).toEqual({
        tables: [
          { asset: "a", video: 108_000, audio: 168_750, frames: 1, copies: 1 },
          { asset: "b", video: 432_000, audio: 0, frames: 1, copies: 0 },
        ],
      });
      writeFileSync(join(dir, "manifest.json"), JSON.stringify({ version: 1, assets: [] }));
      expect(await lookTables(dir)).toEqual({});
      // Files it cannot read count nothing; they never fail the look.
      writeFileSync(join(dir, "snapshot.json"), "{");
      expect(await lookTables(dir)).toEqual({});
      expect(await lookTables(join(dir, "missing"))).toEqual({});
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("eight sources at the cap pass a look's rule nowhere; one passes at 64 GiB", () => {
    const eight = Array.from({ length: 8 }, (_, i) => ({ ...atCap, asset: `s${i}`, frames: 1, copies: 1 }));
    const e = checkPrepared("media.look", eight, allowedOn(MEDIA_MEMORY, 64 * GiB));
    expect(e?.code).toBe("MEDIA_LIMIT");
    expect(e?.message).toContain("a media.look job may use at most 6,144 MiB on any machine");
    expect(checkPrepared("media.previewFrames", eight.slice(0, 1), allowedOn(MEDIA_MEMORY, 64 * GiB))).toBeUndefined();
    expect(checkPrepared("media.previewFrames", eight.slice(0, 1), allowedOn(MEDIA_MEMORY, 8 * GiB))?.fix).toContain("more memory");
  });
});

describe("a waveform decoded from the original", () => {
  test("carries its source's counts; a count that cannot be read leaves them out, not the job", async () => {
    const fp = fakeFp2("w");
    const pcm = { ...mediaPcmPlan({ fingerprint: fp, recipe: "pcm48", channels: 2 }), fingerprint: fp, asset: "a1", projectId: "p1", branch: "main" };
    const submitted: Array<{ params: WaveParams; host?: unknown }> = [];
    const engine = {
      submit: (_owner: unknown, req: { params: WaveParams; host?: unknown }) => Effect.sync(() => (submitted.push(req), { id: `w${submitted.length}`, state: "queued" } as unknown as JobView)),
      wait: (ids: string[]) => Effect.succeed([{ id: ids[0], state: "succeeded", result: { items: {} } } as unknown as JobView]),
      get: () => Effect.die("unused"),
      failQueued: () => Effect.die("unused"),
      promote: () => {},
    };
    const cache = { lookup: async () => null, serve: async () => undefined } as never;
    const registry = { ensure: () => Effect.void, resolveBranch: (_: string, b: string) => Effect.succeed(b) };
    const counted = sourceTables(asset(2, 60), "a1");
    for (const tablesOf of [() => Effect.succeed(counted), () => Effect.fail(finError("ENGINE_BUSY", "busy", { operation: "rebuild", sinceMs: 0 }))]) {
      const wave = makeWaveService({ registry: registry as never, pcm: { planFeed: () => Effect.succeed(pcm as never), tablesOf }, engine: engine as never, cache: () => cache });
      await Effect.runPromise(wave.request({ kind: "person", id: "p" }, { projectId: "p1", asset: "a1", wait: false }));
    }
    expect(submitted.map((s) => s.host)).toEqual([{ tables: [counted] }, undefined]);
  });
});

describe("the refusal in the engine", () => {
  /** `test.sleep` as a media kind: a 2 GiB rule and a frame and audio reader of each source. */
  const overrides = { "test.sleep": { memory: { fixedMiB: 2048 }, memoryCheck: memoryCheck("test.sleep", { frames: 1, audio: 1 }) } };

  test("a job over its rule fails before its job directory or a process, never retried", async () => {
    const t = await testEngine({ testKinds: { overrides } });
    const v = await t.runJob("test.sleep", { ms: 10 }, { host: tablesHost([atCap]), maxAttempts: 3 });
    expect(v.state).toBe("failed");
    expect(v.attempts).toBe(1);
    expect(v.error?.code).toBe("MEDIA_LIMIT");
    expect(v.error?.details).toEqual({ limit: "memory", needed: tableMemory([atCap], { frames: 1, audio: 1 }), allowed: 2048 * MiB, asset: "long" });
    // A fixed rule is the same on every machine.
    expect(v.error?.message).toMatch(/^this test\.sleep job needs about 4,496 MiB of memory .* a test\.sleep job may use at most 2,048 MiB on any machine$/);
    expect(t.sink.exits).toEqual([]);
    expect(existsSync(join(t.serverData, "jobs", v.id))).toBe(false);
  });

  test("a job whose prepare finds sources over its rule fails before its process, never retried", async () => {
    const prepare = () => Effect.succeed({ extra: { tables: [atCap] } });
    const t = await testEngine({ testKinds: { overrides: { "test.sleep": { ...overrides["test.sleep"], prepare } } } });
    const v = await t.runJob("test.sleep", { ms: 10 }, { maxAttempts: 3 });
    expect(v.state).toBe("failed");
    expect(v.attempts).toBe(1);
    expect(v.error?.code).toBe("MEDIA_LIMIT");
    expect(v.error?.details).toMatchObject({ limit: "memory", allowed: 2048 * MiB, asset: "long" });
    expect(t.sink.exits).toEqual([]);
  });

  test("a job within its rule, or of sources not counted, runs", async () => {
    const t = await testEngine({ testKinds: { overrides } });
    const small = await t.runJob("test.sleep", { ms: 10 }, { host: tablesHost([sourceTables(asset(2, 60), "a")]) });
    expect(small.state).toBe("succeeded");
    const unknown = await t.runJob("test.sleep", { ms: 10 });
    expect(unknown.state).toBe("succeeded");
    expect(t.sink.exits.length).toBe(2);
  });
});
