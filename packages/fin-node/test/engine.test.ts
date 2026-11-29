import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { Engine, type FinNodeError, probe, testHooks } from "../index.js";
// @ts-expect-error: the loader module is internal and untyped; the test spies on its native class.
import { native } from "../native.js";
import { minted, Tag } from "./tagged.ts";

let tmp: string;
let serverData: string;
let projectDir: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-"));
  serverData = join(tmp, "server-data");
  projectDir = join(tmp, "My Project");
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

function tx(txId: string, baseRev: number, ops: unknown[]): string {
  return JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
}

const addAsset = {
  op: "asset.add",
  id: "$a",
  location: { root: { kind: "project" }, path: "media/a.mov" },
  duration: "600",
  video: { width: 1920, height: 1080, rate: "30" },
  audio: null,
  fingerprint: `fp2:${"f".repeat(64)}`,
};

/** `asset`: the whole id `addAsset` was minted as (`a1_<tag>`, spec 4 §4.9.1). */
function insert(asset: string, at: number, duration = 1): object {
  return { op: "clip.insert", id: "$c", track: "t1", at: String(at), asset, sourceIn: "0", duration: String(duration) };
}

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

describe("Engine", () => {
  test("create, commit, snapshot and opsSince round-trip; reopen sees the same state", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30000/1001");
    expect(engine.projectId).toMatch(/^[0-9a-z]{26}$/);
    expect(await engine.head("main")).toBe(0);

    const c1 = JSON.parse(await engine.commit(tx("tx-1", 0, [addAsset])));
    expect(c1.rev).toBe(1);
    // Minted ids carry the project's device tag; every later one carries the same tag.
    expect(c1.bindings).toEqual({ $a: minted("a1") });
    const tag = Tag.of(c1.bindings.$a);
    const c2 = JSON.parse(await engine.commit(tx("tx-2", 1, [insert(c1.bindings.$a, 0, 5)])));
    expect(c2.bindings).toEqual({ $c: tag.id("c1") });

    const snap = JSON.parse(await engine.snapshot("main"));
    expect(snap.rev).toBe(2);
    expect(snap.project.rate).toBe("30000/1001");
    expect(snap.project.timelines[0].tracks[0].items).toMatchObject([{ id: tag.id("c1"), start: "0", duration: "5" }]);

    const since = JSON.parse(await engine.opsSince("main", 1));
    expect(since.map((c: { rev: number }) => c.rev)).toEqual([2]);
    expect(since[0].tx.txId).toBe("tx-2");

    const id = engine.projectId;
    await engine.close();
    const closed = await rejection(engine.head("main"));
    expect(closed.code).toBe("ENGINE_CLOSED");
    // Reaches agents through finisherd, so it names no internal API.
    expect(closed.fix).toBe("retry the command; the project reopens automatically");
    engine = await Engine.open(serverData, projectDir);
    expect(engine.projectId).toBe(id);
    expect(JSON.parse(await engine.snapshot("main"))).toEqual(snap);
  });

  test("logOfAsset reads only the records naming the asset, a page below before", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const a = JSON.parse(await engine.commit(tx("tx-a", 0, [addAsset]))).bindings.$a;
    const b = JSON.parse(await engine.commit(tx("tx-b", 1, [{ ...addAsset, location: { root: { kind: "project" }, path: "media/b.mov" } }]))).bindings.$a;
    await engine.commit(tx("tx-3", 2, [insert(b, 0)]));
    await engine.commit(tx("tx-4", 3, [insert(a, 2)]));
    await engine.commit(tx("tx-5", 4, [insert(b, 4)]));
    const ids = (log: string) => (JSON.parse(log) as { records: Array<{ rev: number; tx: { txId: string } }> }).records.map((r) => [r.tx.txId, r.rev]);
    expect(ids(await engine.logOfAsset("main", a, undefined, 256))).toEqual([["tx-a", 1], ["tx-4", 4]]);
    expect(ids(await engine.logOfAsset("main", b, undefined, 2))).toEqual([["tx-3", 3], ["tx-5", 5]]);
    expect(ids(await engine.logOfAsset("main", b, 3, 2))).toEqual([["tx-b", 2]]);
    expect(JSON.parse(await engine.logOfAsset("main", a, undefined, 1)).head).toBe(5);
    // An absent `before` reaches the native call as `null`, as `log`'s does.
    const spy = vi.spyOn((native as { Engine: { prototype: { logOfAsset: (...a: unknown[]) => unknown } } }).Engine.prototype, "logOfAsset");
    try {
      await engine.logOfAsset("main", a, undefined, 1);
      expect(spy.mock.calls.at(-1)).toEqual(["main", a, null, 1]);
    } finally {
      spy.mockRestore();
    }
  });

  test("snapshotAt reads the project after an earlier rev, and refuses one past the head", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const asset = JSON.parse(await engine.commit(tx("tx-1", 0, [addAsset]))).bindings.$a;
    await engine.commit(tx("tx-2", 1, [insert(asset, 0, 5)]));
    const at1 = JSON.parse(await engine.snapshotAt("main", 1));
    expect(at1.rev).toBe(1);
    expect(at1.project.assets[asset].fingerprint).toBe(addAsset.fingerprint);
    expect(at1.project.timelines[0].tracks[0].items).toEqual([]);
    expect(JSON.parse(await engine.snapshotAt("main", 2))).toEqual(JSON.parse(await engine.snapshot("main")));
    const past = await rejection(engine.snapshotAt("main", 3));
    expect([past.code, past.details.reason]).toEqual(["REV_UNAVAILABLE", "afterHead"]);
    // Any caller reads it (not only a render's prepare): the fix names no one command.
    expect(past.fix).toBe("read the branch at its current head, or at a rev it still holds (a render: run `fin render` again)");
  });

  test("a conflicting stale commit rejects with CONFLICT and details.againstTx", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const asset = JSON.parse(await engine.commit(tx("tx-asset", 0, [addAsset]))).bindings.$a;
    const clip = JSON.parse(await engine.commit(tx("tx-base", 1, [insert(asset, 0, 5)]))).bindings.$c;
    await engine.commit(tx("tx-del", 2, [{ op: "clip.delete", clip }]));

    const err = await rejection(engine.commit(tx("tx-late", 2, [{ op: "clip.delete", clip }])));
    expect(err).toBeInstanceOf(Error);
    expect(err.code).toBe("CONFLICT");
    expect(err.finNode).toBe(true);
    expect(err.details.againstTx).toBe("tx-del");
    expect(err.details.txId).toBe("tx-late");
    expect(err.message).not.toContain("FIN_CORE_ERROR");
    expect(await engine.head("main")).toBe(3);
  });

  test("errors carry code, message, details and fix", async () => {
    const bad = await rejection(Engine.create(serverData, projectDir, "Demo", "29.97"));
    expect(bad.code).toBe("INVALID_TIME");
    expect(bad.message).toContain("29.97");

    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const exists = await rejection(Engine.create(serverData, projectDir, "Demo", "30"));
    expect(exists.code).toBe("PROJECT_EXISTS");
    expect(typeof exists.fix).toBe("string");

    expect((await rejection(engine.commit("{not json"))).code).toBe("INVALID_OP");
    // A time not in canonical form is named, with the form to send instead.
    const noncanonical = await rejection(engine.commit(tx("tx-nc", 0, [{ ...addAsset, duration: "1200/2" }])));
    expect(noncanonical.code).toBe("INVALID_TIME");
    expect(noncanonical.details.input).toBe("1200/2");
    expect(noncanonical.details.canonical).toBe("600");
    expect(noncanonical.details.path).toBe("/ops/0/duration");
    expect(noncanonical.fix).toContain('"600"');
    // A key nothing decodes is named, not dropped (CORE-2).
    const typo = await rejection(engine.commit(tx("tx-typo", 0, [{ ...addAsset, binn: "b1" }])));
    expect([typo.code, typo.details.path]).toEqual(["INVALID_OP", "/ops/0/binn"]);
    for (const rev of [-1, 1.5, Number.NaN]) {
      const err = await rejection(engine.opsSince("main", rev));
      expect(err.code, String(rev)).toBe("INVALID_RANGE");
      // Numeric, as every `details.rev` is; JSON has no NaN.
      expect(err.details.rev).toBe(Number.isNaN(rev) ? null : rev);
    }
    expect((await rejection(engine.snapshot("nope"))).code).toBe("BRANCH_NOT_FOUND");
    expect((await rejection(Engine.open(serverData, join(tmp, "empty")))).code).toBe("PROJECT_NOT_FOUND");
  });

  test("the event loop keeps ticking during 500 commits", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const asset = JSON.parse(await engine.commit(tx("tx-asset", 0, [addAsset]))).bindings.$a;

    const gaps: number[] = [];
    let last = performance.now();
    const timer = setInterval(() => {
      const now = performance.now();
      gaps.push(now - last);
      last = now;
    }, 1);
    try {
      for (let i = 0; i < 500; i++) {
        await engine.commit(tx(`tx-${i}`, i + 1, [insert(asset, i)]));
      }
    } finally {
      clearInterval(timer);
    }
    expect(await engine.head("main")).toBe(501);
    expect(gaps.length).toBeGreaterThan(10);
    // A commit that blocked the JS thread shows up as a long gap. Machine load adds
    // scheduler noise to single gaps (a preempted process loses 100+ ms at load average 20),
    // so assert on the distribution (median, p90, share of slow gaps: commits that block turn
    // most gaps long) and give the worst gap a bound that only a stall of half a second or more
    // breaks. The distribution's strict figures (a 10 ms median, a 20 ms p90, under 5% of gaps
    // over 20 ms, every gap under 20 ms) hold only on a quiet machine with a fine timer: under a
    // full suite, or on Windows, whose default timer tick is 15.6 ms, every gap is a tick or
    // more. So they are asked only with FIN_STRICT_TIMING=1; otherwise the bounds are generous
    // (a 50 ms median, a 100 ms p90, under 5% of gaps over 100 ms), which commits that each
    // block the thread for 50 ms or more still break.
    const strict = process.env.FIN_STRICT_TIMING === "1";
    const sorted = [...gaps].sort((a, b) => a - b);
    const pct = (p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))] ?? 0;
    const slowGap = strict ? 20 : 100;
    const slow = gaps.filter((g) => g > slowGap).length;
    expect(pct(0.5)).toBeLessThan(strict ? 10 : 50);
    expect(pct(0.9)).toBeLessThan(strict ? 20 : 100);
    expect(slow / gaps.length).toBeLessThan(0.05);
    expect(sorted[sorted.length - 1]).toBeLessThan(strict ? 20 : 500);
  }, 120_000);
});

describe("panics", () => {
  test("a panic rejects with INTERNAL, the process survives and the engine is dead", async () => {
    engine = await Engine.create(serverData, projectDir, "Demo", "30");
    await engine.commit(tx("tx-asset", 0, [addAsset]));

    const err = await rejection(engine.panicForTest());
    expect(err.code).toBe("INTERNAL");
    expect(err.message).toBe("internal error in fin-node");
    expect(err.details.panic).toBe("fin-node test panic");
    // NODE-1: the marker finisherd evicts on (any other INTERNAL keeps the engine).
    expect(err.details.panicked).toBe(true);

    const dead = await rejection(engine.head("main"));
    expect(dead.code).toBe("ENGINE_CLOSED");
    expect(dead.details.reason).toBe("panicked");
    await engine.close();
    expect((await rejection(engine.snapshot("main"))).details.reason).toBe("panicked");

    // The process (this worker) is still alive and the project reopens intact.
    engine = await Engine.open(serverData, projectDir);
    expect(await engine.head("main")).toBe(1);
  });
});

describe("probe", () => {
  test("a real MP4 resolves to duration, video and audio", async () => {
    const file = join(tmp, "clip.mp4");
    testHooks!.writeFixtureMp4(file, { seconds: 2, fps: 25, audio: true, sampleRate: 44100 });
    const p = JSON.parse(await probe(file));
    expect(p.kind).toBe("media");
    expect(p.duration).toBe("2");
    // Schema 4 (6B-1 Task 11): the display geometry too.
    expect(p.video).toEqual({ width: 320, height: 180, rate: "25", display: { width: 320, height: 180 }, rotation: 0, pixelAspect: "1" });
    expect(p.audio).toEqual({ sampleRate: 44100, channels: 2 });
    expect(p.fingerprint).toMatch(/\S/);
    expect(p.size).toBeGreaterThan(0);
    // What the file is (6A Task 8): in the probe answer only.
    expect(p.media).toMatchObject({ container: "mp4", duration: "2" });
    expect(p.media.video).toMatchObject({ codec: "h264", coded: { width: 320, height: 180 }, rotation: 0, vfr: false, frames: 50 });
    expect(p.media.audio).toMatchObject({ codec: "aac", sampleRate: 44100, channels: 2 });
  });

  test("an asset.add with media is refused; one built from a probe commits without it", async () => {
    const file = join(tmp, "clip.mp4");
    testHooks!.writeFixtureMp4(file, { seconds: 2, fps: 25, audio: true, sampleRate: 48000 });
    const p = JSON.parse(await probe(file));
    engine = await Engine.create(serverData, projectDir, "Demo", "25");
    const withMedia = { op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "clip.mp4" }, fingerprint: p.fingerprint, kind: p.kind, duration: p.duration, video: p.video, audio: p.audio, media: p.media };
    const refused = await rejection(engine.commit(tx("tx-media", 0, [withMedia])));
    expect(refused.code).toBe("INVALID_OP");
    expect(refused.details.path).toBe("/ops/0/media");
    const { media: _media, ...modelOnly } = withMedia;
    expect(JSON.parse(await engine.commit(tx("tx-add", 0, [modelOnly]))).rev).toBe(1);
    const [record] = JSON.parse(await engine.opsSince("main", 0));
    expect(record.tx.ops[0].op).toBe("asset.add");
    expect(record.tx.ops[0]).not.toHaveProperty("media");
    // Schema 4: the model keeps the display geometry; the rest of `MediaInfo` stays out.
    expect(record.tx.ops[0].video).toMatchObject({ width: 320, height: 180, rotation: 0, display: { width: 320, height: 180 }, pixelAspect: "1" });
    expect(JSON.stringify(record)).not.toContain("codec");
    expect(JSON.stringify(record)).not.toContain("vfr");
  });

  test("each asset kind resolves to its kind and info", async () => {
    const probed = async (kind: Parameters<NonNullable<typeof testHooks>["writeFixture"]>[0]) => {
      const file = join(tmp, `fixture.${kind}`);
      testHooks!.writeFixture(kind, file);
      const p = JSON.parse(await probe(file));
      expect(p.fingerprint).toMatch(/^fp2:/);
      expect(p.size).toBeGreaterThan(0);
      return p;
    };
    for (const kind of ["png", "jpeg", "webp"] as const) {
      const p = await probed(kind);
      expect(p.kind).toBe("image");
      expect(p.image).toEqual({ width: 64, height: 48 });
      expect(p).not.toHaveProperty("duration");
    }
    // An SVG is only sniffed (6D Decision 13): its size is `media.svgCheck`'s answer.
    const svg = await probed("svg");
    expect([svg.kind, svg.image]).toEqual(["svg", undefined]);

    const lottie = await probed("dotlottie");
    expect(lottie.kind).toBe("lottieTemplate");
    expect(lottie.duration).toBe("3");
    expect(lottie.lottie).toMatchObject({ width: 1920, height: 1080, rate: "30", duration: "3" });
    expect(lottie.lottie.fonts).toEqual(["Inter", "Roboto Mono"]);
    expect(lottie.lottie.slots.map((s: { kind: string }) => s.kind).sort()).toEqual([
      "color",
      "image",
      "number",
      "text",
    ]);

    const cube = await probed("cube");
    expect([cube.kind, cube.lut]).toEqual(["lut", { size: 4 }]);

    const wav = await probed("wav");
    expect([wav.kind, wav.duration, wav.audio]).toEqual(["media", "1", { sampleRate: 48000, channels: 2 }]);
    expect(wav).not.toHaveProperty("video");

    const m4a = await probed("m4a");
    expect([m4a.kind, m4a.duration]).toEqual(["media", "2"]);
    expect(m4a.audio).toEqual({ sampleRate: 48000, channels: 2 });
    expect(m4a).not.toHaveProperty("video");
  });

  test("a missing path rejects with ASSET_NOT_FOUND", async () => {
    const err = await rejection(probe(join(tmp, "missing.mp4")));
    expect(err.code).toBe("ASSET_NOT_FOUND");
    expect(err.details.path).toBe(join(tmp, "missing.mp4"));
  });

  test("a non-MP4 file rejects with UNSUPPORTED_CONTAINER", async () => {
    const file = join(tmp, "notes.txt");
    writeFileSync(file, "not a movie");
    expect((await rejection(probe(file))).code).toBe("UNSUPPORTED_CONTAINER");
  });
});
