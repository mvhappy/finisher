// A `media.render` job's inputs (6E plan Task 7b): `Engine.prepareRenderJob` over the real
// binding: one prepare at the checked rev that writes the three files, and its refusals over the
// wire (the native tests in `crates/fin-node/tests/render_prepare.rs` cover the rest).
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { RenderFacts } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { blake3Hex, Engine, type FinNodeError, templateFind } from "../index.js";

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-node-render-")));
  process.env.FIN_FONTS_OFFLINE = "1";
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  delete process.env.FIN_FONTS_OFFLINE;
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: 2, ops });

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

/** A 16-bit stereo 48 kHz WAV of `frames` frames of silence: a source this build decodes. */
function wav(frames: number): Buffer {
  const data = frames * 4;
  const b = Buffer.alloc(44 + data);
  b.write("RIFF", 0);
  b.writeUInt32LE(36 + data, 4);
  b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48_000, 24);
  b.writeUInt32LE(192_000, 28);
  b.writeUInt16LE(4, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36);
  b.writeUInt32LE(data, 40);
  return b;
}

/** The fast fingerprint of a file under 192 KiB: BLAKE3 of size, mtime and the whole file. */
function smallFingerprint(bytes: Buffer, mtimeNs: bigint): string {
  const head = Buffer.alloc(16);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  head.writeBigInt64LE(mtimeNs, 8);
  return `fp1:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

test("prepare at the checked rev writes snapshot, manifest and params; refusals are typed", async () => {
  const sd = join(tmp, "sd");
  const dir = join(tmp, "p");
  const e = (engine = await Engine.create(sd, dir, "Render", "30"));
  const a1 = join(tmp, "a1.wav");
  const bytes = wav(4800);
  writeFileSync(a1, bytes);
  const fp = smallFingerprint(bytes, statSync(a1, { bigint: true }).mtimeNs);
  const committed = await e.commit(
    tx("t1", 0, [
      { op: "asset.add", id: "$a1", path: a1, duration: "10", video: { width: 160, height: 90, rate: "30" }, fingerprint: fp },
      { op: "clip.insert", id: "$c1", track: "t1", at: "0", asset: "$a1", sourceIn: "0", duration: "5" },
    ]),
  );
  // The asset's minted id carries the device tag (spec 4 §4.9.1): `a1_<tag>`.
  const asset: string = JSON.parse(committed).bindings.$a1;
  // The preflight's facts at the head; the digest is BLAKE3 of their compact JSON.
  const factsJson = await e.renderFacts("main", "tl1");
  const facts = JSON.parse(factsJson) as RenderFacts;
  const params = {
    projectId: "p1",
    branch: "main",
    rev: facts.rev,
    factsDigest: blake3Hex(Buffer.from(factsJson)),
    timeline: "tl1",
    from: "0",
    to: "5",
    template: templateFind("av1-web"),
    purpose: "export",
    outName: "export.mp4",
  };
  // A commit after the preflight: the job renders the rev it checked.
  await e.commit(tx("t2", 1, [{ op: "marker.add", id: "$m", timeline: "tl1", at: "1", label: "later" }]));

  const inDir = join(tmp, "jobs", "j1", "in");
  mkdirSync(inDir, { recursive: true });
  const opts = { paramsJson: JSON.stringify(params) };
  const done = JSON.parse(await e.prepareRenderJob("main", facts.rev, "tl1", "0", "5", inDir, opts)) as {
    rev: number;
    planSamples: { at: string; blake3: string }[];
    audioPlan: string;
    sources: string[];
  };
  expect(done.rev).toBe(1);
  expect(done.planSamples.map((s) => s.at)).toEqual(["0", "149/30"]);
  expect(done.audioPlan).toMatch(/^[0-9a-f]{64}$/);
  expect(done.sources).toEqual([a1]);
  expect(readdirSync(inDir).sort()).toEqual(["manifest.json", "params.json", "snapshot.json"]);
  const read = (name: string) => JSON.parse(readFileSync(join(inDir, name), "utf8"));
  expect(read("snapshot.json")).toMatchObject({ branch: "main", rev: 1 });
  // The marker committed after the preflight is not in the snapshot (empty markers are omitted).
  expect(read("snapshot.json").project.timelines[0].markers ?? []).toEqual([]);
  const manifest = read("manifest.json");
  expect(manifest.assets).toEqual([expect.objectContaining({ asset, original: expect.objectContaining({ path: a1 }) })]);
  // Originals only: no asset lists a proxy (empty lists are omitted), and no cache entry.
  expect(manifest.assets.every((a: { proxies?: unknown[] }) => (a.proxies ?? []).length === 0)).toBe(true);
  expect(manifest.pcm ?? {}).toEqual({});
  // The chooser's plan (6E Task 31): AV1 takes software here; no qualified hardware (empty is omitted).
  expect(read("params.json")).toEqual({
    ...params,
    planSamples: done.planSamples,
    audioPlan: done.audioPlan,
    software: ["svt-av1"],
  });

  // A rev the store cannot reconstruct, over the wire; an argument that is not the params'.
  const empty = join(tmp, "jobs", "j2", "in");
  mkdirSync(empty, { recursive: true });
  const at9 = { paramsJson: JSON.stringify({ ...params, rev: 9 }) };
  const err = await rejection(e.prepareRenderJob("main", 9, "tl1", "0", "5", empty, at9));
  expect([err.code, err.details.rev]).toEqual(["REV_UNAVAILABLE", 9]);
  const wrong = await rejection(e.prepareRenderJob("main", 2, "tl1", "0", "5", empty, opts));
  expect([wrong.code, wrong.details.field]).toEqual(["JOB_PARAMS_INVALID", "rev"]);
  expect(readdirSync(empty)).toEqual([]);
});
