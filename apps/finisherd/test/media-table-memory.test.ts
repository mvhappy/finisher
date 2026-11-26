// #224's memory preflight (the owner's decision of 2026-11-26): a batch media job whose sources'
// sample tables need more than the job's memory rule gives it on this host is refused before it
// runs, `MEDIA_LIMIT {limit: memory, needed, allowed}`; small sources never are, and a source
// whose counts are unknown runs (the workers' own limits stay its backstop).
import { existsSync } from "node:fs";
import { join } from "node:path";
import { resolveMemoryRule } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { KindSpec, MemoryRule } from "../src/jobs/kinds.ts";
import { mediaFramesKind } from "../src/jobs/kinds/media.frames.ts";
import { mediaListenKind } from "../src/jobs/kinds/media.listen.ts";
import { mediaPcmKind } from "../src/jobs/kinds/media.pcm.ts";
import { mediaProbeDeepKind } from "../src/jobs/kinds/media.probeDeep.ts";
import { mediaProxyKind } from "../src/jobs/kinds/media.proxy.ts";
import { mediaRenderKind } from "../src/jobs/kinds/media.render.ts";
import { mediaThumbsKind } from "../src/jobs/kinds/media.thumbs.ts";
import { mediaWaveformKind } from "../src/jobs/kinds/media.waveform.ts";
import { clipAssets } from "../src/media/listen.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE } from "../src/media/memory.ts";
import {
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
import { closeTestEngines, testEngine } from "./support/jobs.ts";

afterEach(closeTestEngines);

const MiB = 1 << 20;
const GiB = 1024 * MiB;
/** The workers' sample cap (`fin_probe::WORKER_MAX_SAMPLES`). */
const CAP = 1 << 24;

/** The bytes `rule` gives a job on a host of `ram` bytes (fin-node, as the runner resolves it). */
const allowedOn = (rule: MemoryRule, ram: number): number => resolveMemoryRule(rule, ram)!;

/** A source of `hours` at `fps` with 48 kHz audio, as an asset stores its probe facts. */
const asset = (hours: number, fps: number, audio = true) => ({
  kind: "media",
  duration: `${hours * 3600}`,
  video: { width: 3840, height: 2160, rate: `${fps}` },
  ...(audio ? { audio: { sampleRate: 48_000, channels: 2 } } : {}),
});

const atCap: SourceTables = { asset: "long", video: CAP, audio: CAP };

const none = () => undefined;
const projects = { onBranch: () => Effect.die("unused") } as never;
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
] as never;

const kind = (name: string): KindSpec<never, unknown> => KINDS.find((k) => k.kind === name)!;
const check = (name: string, sources: ReadonlyArray<SourceTables | undefined>, allowed: number) => kind(name).memoryCheck!({ params: {} as never, host: tablesHost(sources) }, allowed);

describe("the estimate", () => {
  test("the per-sample costs reproduce the measured peaks at the cap (fin-probe worker_memory)", () => {
    // A full open (a frame reader) peaked at 3,264 MiB, under WORKER_HEAP_PEAK (3.5 GiB).
    const full = tableMemory([atCap], { frames: 1 }) - TABLE_BASE_BYTES;
    expect(full).toBeGreaterThanOrEqual(3264 * MiB);
    expect(full).toBeLessThanOrEqual(3584 * MiB);
    // The audio track alone peaked at up to 1,665 MiB.
    expect(tableMemory([atCap], { audio: 1 }) - TABLE_BASE_BYTES).toBeGreaterThanOrEqual(1665 * MiB);
    // Held tables add up; the largest build counts once.
    const held = CAP * (TABLE_BYTES.videoHeld + 2 * TABLE_BYTES.audioHeld + TABLE_BYTES.copy);
    const build = CAP * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld);
    expect(tableMemory([atCap], { frames: 1, audio: 1, copies: 1 })).toBe(TABLE_BASE_BYTES + held + build);
  });

  test("counts come from the probe facts an asset stores", () => {
    expect(sourceTables(asset(2, 60), "a1")).toEqual({ asset: "a1", video: 432_000, audio: 360_000 });
    expect(sourceTables({ duration: "10", video: { rate: "30000/1001" } })).toEqual({ video: 300, audio: 0 });
    expect(sourceTables({ duration: "60", audio: { sampleRate: 44_100, channels: 1 } })).toEqual({ video: 0, audio: 2757 });
    // Unknown: no duration, no track counted, not a media asset's facts.
    expect(sourceTables({ video: { rate: "30" } })).toBeUndefined();
    expect(sourceTables({ duration: "10" })).toBeUndefined();
    expect(sourceTables({ kind: "image", image: { width: 10, height: 10 } })).toBeUndefined();
    expect(sourceTables(null)).toBeUndefined();
    expect(exportTables(7200 * 30, 7200 * 48_000)).toEqual({ video: 216_000, audio: 360_000 });
  });

  test("a job's host is read defensively", () => {
    expect(tablesOf(undefined)).toEqual([]);
    expect(tablesOf({ tables: "x" })).toEqual([]);
    expect(tablesOf({ tables: [{ asset: 3, video: -1, audio: 1.5 }, null, { video: 10 }] })).toEqual([
      { video: 0, audio: 0 },
      { video: 10, audio: 0 },
    ]);
    expect(tablesHost([undefined])).toBeUndefined();
  });

  test("normal sources pass on an 8 GiB host's rules", () => {
    const small = 8 * GiB;
    // A 2 h 4K source at 60 fps: a proxy, thumbnails, a frame feed, a deep probe (above 1080p).
    for (const name of ["media.proxy", "media.thumbs", "media.frames", "media.probeDeep"]) {
      expect(check(name, [sourceTables(asset(2, 60), "a")], allowedOn(BATCH_MEMORY_LARGE, small))).toBeUndefined();
      expect(check(name, [sourceTables(asset(2, 60), "a")], allowedOn(BATCH_MEMORY, small))).toBeUndefined();
    }
    // Its audio feeds, and a 1080p render of eight 2 h sources with their export.
    for (const name of ["media.pcm", "media.waveform", "media.listen"]) expect(check(name, [sourceTables(asset(2, 60), "a")], allowedOn(BATCH_MEMORY, small))).toBeUndefined();
    const eight = Array.from({ length: 8 }, (_, i) => sourceTables(asset(2, 60), `a${i}`));
    expect(check("media.render", [...eight, exportTables(2 * 3600 * 60, 2 * 3600 * 48_000)], allowedOn(BATCH_MEMORY, small))).toBeUndefined();
  });

  test("a source at the cap is refused on 8 and 16 GiB hosts and accepted on 64 GiB", () => {
    for (const ram of [8 * GiB, 16 * GiB]) {
      const allowed = allowedOn(BATCH_MEMORY, ram);
      const e = check("media.proxy", [atCap], allowed);
      expect(e?.code).toBe("MEDIA_LIMIT");
      expect(e?.details).toEqual({ limit: "memory", needed: tableMemory([atCap], { frames: 1, audio: 1, copies: 1 }), allowed, asset: "long" });
      expect(e?.message).toContain(`and this machine allows it ${allowed / MiB === 2048 ? "2,048" : "4,096"} MiB`);
      expect(e?.message).toContain("asset long is the longest");
      expect(e?.fix).toContain("more memory");
    }
    // 1080p and below (6 GiB) and above it (8 GiB).
    for (const name of ["media.proxy", "media.thumbs", "media.frames", "media.probeDeep", "media.pcm", "media.waveform", "media.listen", "media.render"]) {
      expect(check(name, [atCap], allowedOn(BATCH_MEMORY, 64 * GiB))).toBeUndefined();
      expect(check(name, [atCap], allowedOn(BATCH_MEMORY_LARGE, 64 * GiB))).toBeUndefined();
    }
  });

  test("a render sums its sources: frame readers of those open at once, an audio reader of each", () => {
    const tenMi = (id: string): SourceTables => ({ asset: id, video: 10 << 20, audio: 10 << 20 });
    const allowed = allowedOn(BATCH_MEMORY, 64 * GiB);
    expect(check("media.render", [tenMi("a")], allowed)).toBeUndefined();
    const e = check("media.render", [tenMi("a"), tenMi("b"), tenMi("c")], allowed);
    expect(e?.code).toBe("MEDIA_LIMIT");
    expect((e?.details as { needed: number }).needed).toBeGreaterThan(allowed);
    // Twelve sources: nine frame readers (eight open and the export's), twelve audio readers.
    const src: SourceTables = { video: 1000, audio: 1000 };
    const frame = 1000 * (TABLE_BYTES.videoHeld + TABLE_BYTES.audioHeld);
    const audio = 1000 * TABLE_BYTES.audioHeld;
    const build = 1000 * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld);
    expect(tableMemory(Array.from({ length: 12 }, () => src), { frames: 1, audio: 1, framesOpen: RENDER_FRAMES_OPEN })).toBe(TABLE_BASE_BYTES + 9 * frame + 12 * audio + build);
  });

  test("unknown counts never refuse", () => {
    for (const k of KINDS) {
      expect(k.memoryCheck!({ params: {} as never, host: undefined }, 1)).toBeUndefined();
      expect(k.memoryCheck!({ params: {} as never, host: tablesHost([sourceTables({})]) }, 1)).toBeUndefined();
    }
  });

  test("a listen counts the clips overlapping its range and nested timelines' clips", () => {
    const clip = (asset: string, start: string, duration: string) => ({ kind: "clip", asset, start, duration, sourceIn: "0", id: asset });
    const inner = { id: "t2", tracks: [{ items: [clip("deep", "0", "5")] }] };
    const tl = { id: "t1", tracks: [{ items: [clip("a", "0", "10"), clip("b", "10", "10"), { kind: "nested", timeline: "t2", start: "20", duration: "5", id: "n" }] }] };
    const r = (n: bigint) => ({ n, d: 1n });
    expect(clipAssets([tl, inner], tl, r(0n), r(10n))).toEqual(["a"]);
    expect(clipAssets([tl, inner], tl, r(5n), r(25n))).toEqual(["a", "b", "deep"]);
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
    expect(v.error?.message).toMatch(/^this test\.sleep job needs about 3,8\d\d MiB of memory .* allows it 2,048 MiB$/);
    expect(t.sink.exits).toEqual([]);
    expect(existsSync(join(t.serverData, "jobs", v.id))).toBe(false);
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
