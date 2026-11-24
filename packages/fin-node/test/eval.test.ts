// `evalFrame`, `evalAudio` and `fontsPlan` (plan 4C Tasks 20 and 22). Fetching is off: the
// planned catalog files are never downloaded here.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type AudioPlan, type FontsPlan, type FramePlan, SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Engine, type FinNodeError } from "../index.js";

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-eval-"));
  process.env.FIN_FONTS_OFFLINE = "1";
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  delete process.env.FIN_FONTS_OFFLINE;
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) =>
  JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

const asset = {
  op: "asset.add",
  id: "$a",
  location: { root: { kind: "project" }, path: "media/a.mov" },
  duration: "600",
  video: { width: 1920, height: 1080, rate: "30" },
  audio: { channels: 2, sampleRate: 48000 },
  fingerprint: `fp2:${"f".repeat(64)}`,
};
/** `asset`: `$a` in the tx that adds it, else the id it was minted as (`a1_<tag>`, spec 4 §4.9.1). */
const clip = (asset: string, at = "0") => ({ op: "clip.insert", id: "$c", track: "t1", at, asset, sourceIn: "0", duration: "5" });
const captions = [
  { op: "track.add", id: "$k", timeline: "tl1", kind: "caption" },
  {
    op: "item.insert",
    id: "$w",
    track: "$k",
    at: "0",
    duration: "4",
    mode: "ripple",
    kind: "caption",
    style: "preset:bold",
    words: [
      { text: "Hello", start: "0", end: "1" },
      { text: "world", start: "1", end: "2" },
    ],
  },
];

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

/** The ids `project()`'s commit minted, by placeholder (`$a`, `$c`, `$k`, `$w`). */
let ids: Record<string, string>;

async function project(): Promise<Engine> {
  engine = await Engine.create(join(tmp, "sd"), join(tmp, "p"), "Demo", "30");
  ids = JSON.parse(await engine.commit(tx("t1", 0, [asset, clip("$a"), ...captions]))).bindings;
  return engine;
}

describe("eval", () => {
  test("evalFrame plans the main timeline; captions are unmeasured without pinned fonts", async () => {
    const e = await project();
    const plan = JSON.parse(await e.evalFrame("main", null, "1")) as FramePlan;
    expect(plan.timeline).toBe("tl1");
    expect(plan.t).toBe("1");
    const kinds = plan.layers.map((l) => l.kind);
    expect(kinds).toEqual(["clip", "caption"]);
    const caption = plan.layers[1]!.caption!;
    expect(caption.layout).toBeNull();
    expect(caption.unmeasured?.reason).toBe("fontUnpinned");
    expect(caption.words.map((w) => [w.text, w.active])).toEqual([
      ["Hello", false],
      ["world", true],
    ]);
    // The same plan by timeline id, and an unknown timeline.
    expect(JSON.parse(await e.evalFrame("main", "tl1", "1"))).toEqual(plan);
    expect((await rejection(e.evalFrame("main", "tl9", "1"))).code).toBe("NOT_FOUND");
    expect((await rejection(e.evalFrame("main", null, "soon"))).code).toBe("INVALID_TIME");
    expect((await rejection(e.evalFrame("nope", null, "1"))).code).toBe("BRANCH_NOT_FOUND");
  });

  test("a timeline removed after the caller read it is a CONFLICT, never another timeline (review #52)", async () => {
    const e = await project();
    const added = JSON.parse(
      await e.commit(tx("t2", 1, [{ op: "timeline.add", id: "$t", name: "Alt", rate: "30", resolution: { width: 1280, height: 720 } }])),
    ) as { rev: number };
    const read = added.rev;
    expect(JSON.parse(await e.evalFrame("main", "tl1", "1", read)).timeline).toBe("tl1");
    await e.commit(tx("t3", read, [{ op: "timeline.remove", timeline: "tl1" }]));
    for (const call of [() => e.evalFrame("main", "tl1", "1", read), () => e.evalAudio("main", "tl1", "0", "1", read)]) {
      const gone = await rejection(call());
      expect(gone.code).toBe("CONFLICT");
      expect(gone.details).toMatchObject({ reason: "TIMELINE_GONE", timeline: "tl1", rev: read });
      expect(gone.fix).toMatch(/again/);
    }
    // A rev past the head (the history was rewound since the read) is stale too.
    const rewound = await rejection(e.evalFrame("main", "tl1", "1", read + 5));
    expect(rewound.code).toBe("CONFLICT");
    expect(rewound.message).toBe(`timeline tl1 is not on the head (rev ${read + 1}) though it was read at rev ${read + 5}`);
    // Read at the head (or with no rev), a missing timeline is a plain NOT_FOUND.
    expect((await rejection(e.evalFrame("main", "tl1", "1", read + 1))).code).toBe("NOT_FOUND");
    expect((await rejection(e.evalFrame("main", "tl1", "1"))).code).toBe("NOT_FOUND");
  });

  test("evalAudio plans a range", async () => {
    const e = await project();
    const plan = JSON.parse(await e.evalAudio("main", null, "0", "10")) as AudioPlan;
    expect(plan.timeline).toBe("tl1");
    expect((await rejection(e.evalAudio("main", null, "3", "1"))).code).toBe("INVALID_RANGE");
  });

  test("fontsPlan applies the ops to a copy and plans the pins their captions need", async () => {
    const e = await project();
    // preset:bold is Inter 700: the catalog's Inter Bold, from the catalog version in use.
    const plan = JSON.parse(await e.fontsPlan("main", JSON.stringify([clip(ids.$a!, "5")]))) as FontsPlan;
    expect(plan.notes).toEqual([]);
    expect(plan.ops.map((o) => [o.op, (o as { key?: string }).key])).toEqual([["font.pin", "Inter|700|normal"]]);
    // Nothing was committed; prepended, the ops commit and the caption's faces resolve.
    expect(await e.head("main")).toBe(1);
    await e.commit(tx("t2", 1, [...plan.ops, clip(ids.$a!, "5")]));
    const frame = JSON.parse(await e.evalFrame("main", null, "1")) as FramePlan;
    expect(frame.layers[1]!.caption!.unmeasured).toEqual({ reason: "fontMissing", keys: ["Inter|700|normal"] });
    expect(JSON.parse(await e.fontsPlan("main", "[]"))).toEqual({ ops: [], notes: [] });
    // A face the catalog lacks is a note, not an error.
    const style = { op: "style.add", id: "$s", name: "Odd", set: { "text.family": "Nope Sans" } };
    const odd = JSON.parse(await e.fontsPlan("main", JSON.stringify([style, { ...captions[1], id: "$x", track: ids.$k, at: "8", style: "$s" }]))) as FontsPlan;
    expect(odd.ops).toEqual([]);
    expect(odd.notes.map((n) => n.code)).toEqual(["FONT_NOT_IN_CATALOG"]);
    expect((await rejection(e.fontsPlan("main", JSON.stringify([{ op: "clip.delete", clip: "c9" }])))).code).toBe("NOT_FOUND");
    expect((await rejection(e.fontsPlan("main", "{"))).code).toBe("INVALID_OP");
  });
});
