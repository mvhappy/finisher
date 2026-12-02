// A `media.render` job's inputs (6E plan Task 7b): `Engine.prepareRenderJob` over the real
// binding: one prepare at the checked rev that writes the three files, and its refusals over the
// wire (the native tests in `crates/fin-node/tests/render_prepare.rs` cover the rest).
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type RenderFacts, SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { blake3Hex, Engine, type FinNodeError } from "../index.js";
import { packTemplate } from "./pack-templates.ts";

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

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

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

/** The fast fingerprint (`fp2`) of a file under 192 KiB: BLAKE3 of its size and the whole file. */
function smallFingerprint(bytes: Buffer): string {
  const head = Buffer.alloc(8);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  return `fp2:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

/** The linked folder the originals are named below (arch D40), mapped to the test's folder. */
const FOLDER = "01jf0000000000000000000rp1";
const rootsOf = (dir: string, tmp: string) => JSON.stringify({ project: dir, libraries: {}, folders: { [FOLDER]: tmp } });

/** A project with one 5 s clip of a WAV outside its folder; the preflight's params at its head. */
async function clipProject(): Promise<{ e: Engine; roots: string; a1: string; asset: string; factsJson: string; facts: RenderFacts; params: Record<string, unknown> }> {
  const sd = join(tmp, "sd");
  const dir = join(tmp, "p");
  const e = (engine = await Engine.create(sd, dir, "Render", "30"));
  const roots = rootsOf(dir, tmp);
  const a1 = join(tmp, "a1.wav");
  const bytes = wav(4800);
  writeFileSync(a1, bytes);
  const committed = await e.commit(
    tx("t1", 0, [
      { op: "asset.add", id: "$a1", location: { root: { kind: "folder", id: FOLDER }, path: "a1.wav" }, duration: "10", video: { width: 160, height: 90, rate: "30" }, fingerprint: smallFingerprint(bytes) },
      { op: "clip.insert", id: "$c1", track: "t1", at: "0", asset: "$a1", sourceIn: "0", duration: "5" },
    ]),
  );
  // The asset's minted id carries the device tag (spec 4 §4.9.1): `a1_<tag>`.
  const asset: string = JSON.parse(committed).bindings.$a1;
  // The preflight's facts at the head; the digest is BLAKE3 of their compact JSON.
  const factsJson = await e.renderFacts(roots, "main", "tl1");
  const facts = JSON.parse(factsJson) as RenderFacts;
  const params = {
    projectId: "p1",
    branch: "main",
    rev: facts.rev,
    factsDigest: blake3Hex(Buffer.from(factsJson)),
    timeline: "tl1",
    from: "0",
    to: "5",
    template: packTemplate("av1-web"),
    purpose: "export",
    outName: "export.mp4",
  };
  return { e, roots, a1, asset, factsJson, facts, params };
}

test("prepare at the checked rev writes snapshot, manifest and params; refusals are typed", async () => {
  const { e, roots, a1, asset, facts, params } = await clipProject();
  // A commit after the preflight: the job renders the rev it checked.
  await e.commit(tx("t2", 1, [{ op: "marker.add", id: "$m", timeline: "tl1", at: "1", label: "later" }]));

  const inDir = join(tmp, "jobs", "j1", "in");
  mkdirSync(inDir, { recursive: true });
  const opts = { paramsJson: JSON.stringify(params) };
  // #327's job-input plan: no host paths in the answer or the manifest; `in/inputs.json` names
  // each input by its location, for the materialiser (#701).
  const done = JSON.parse(await e.prepareRenderJob(roots, "main", facts.rev, "tl1", "0", "5", inDir, opts)) as {
    rev: number;
    planSamples: { at: string; blake3: string }[];
    audioPlan: string;
    legacy: Record<string, string>;
    sizeCap: number;
    qualified: unknown[];
    software?: string[];
  };
  expect(done.rev).toBe(1);
  expect(done.planSamples.map((s) => s.at)).toEqual(["0", "149/30"]);
  expect(done.audioPlan).toMatch(/^[0-9a-f]{64}$/);
  // The original is folder-rooted, not `legacy`; the cap is the template's bitrate over the range.
  expect(done).toMatchObject({ legacy: {}, qualified: [], software: ["svt-av1"] });
  expect(done.sizeCap).toBeGreaterThan(0);
  expect(readdirSync(inDir).sort()).toEqual(["inputs.json", "manifest.json", "params.json", "snapshot.json"]);
  const read = (name: string) => JSON.parse(readFileSync(join(inDir, name), "utf8"));
  expect(read("snapshot.json")).toMatchObject({ branch: "main", rev: 1 });
  // The marker committed after the preflight is not in the snapshot (empty markers are omitted).
  expect(read("snapshot.json").project.timelines[0].markers ?? []).toEqual([]);
  const manifest = read("manifest.json");
  expect(manifest.assets).toEqual([expect.objectContaining({ asset, kind: "media", input: `asset:${asset}` })]);
  // Portable: the answer and the manifest name inputs, never the original's host path (as JSON
  // writes it: a Windows path's `\` escaped).
  const hostPath = JSON.stringify(a1).slice(1, -1);
  expect(JSON.stringify(manifest)).not.toContain(hostPath);
  expect(JSON.stringify(done)).not.toContain(hostPath);
  const inputs = read("inputs.json");
  expect(inputs.inputs).toEqual([
    expect.objectContaining({ name: `asset:${asset}`, kind: "file", source: expect.objectContaining({ type: "asset", asset, location: expect.objectContaining({ path: "a1.wav" }) }) }),
  ]);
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
  const err = await rejection(e.prepareRenderJob(roots, "main", 9, "tl1", "0", "5", empty, at9));
  expect([err.code, err.details.rev]).toEqual(["REV_UNAVAILABLE", 9]);
  const wrong = await rejection(e.prepareRenderJob(roots, "main", 2, "tl1", "0", "5", empty, opts));
  expect([wrong.code, wrong.details.field]).toEqual(["JOB_PARAMS_INVALID", "rev"]);
  expect(readdirSync(empty)).toEqual([]);
});

/**
 * A v2 capabilities answer where AV1 is encoded by SVT-AV1 and by a GPU encoder whose export
 * check passed on this machine (6E Task 31, `crates/fin-node/tests/render_prepare.rs`).
 */
const AV1_WITH_GPU = {
  codecs: [
    {
      codec: "av1",
      profile: "main",
      bitDepth: 8,
      decode: "sw",
      encode: "hw",
      backends: [
        { name: "dav1d", class: "software", direction: "decode", hw: false },
        { name: "svt-av1", class: "software", direction: "encode", hw: false },
        { name: "mf-hw", class: "gpu", direction: "encode", hw: true },
      ],
      guidance: [],
    },
  ],
  audio: [{ codec: "opus", decode: "sw", encode: "sw", backends: [{ name: "libopus", class: "software", direction: "encode", hw: false }], guidance: [] }],
  encoders: [
    { backend: "svt-av1", class: "software", codec: "av1", hw: false, intraOnly: false },
    { backend: "mf-hw", class: "gpu", codec: "av1", hw: true, intraOnly: false, adapter: { vendorId: 0x1002, deviceId: 0x7550 }, exportQuality: { pass: true, psnr: 50.4, ssim: 0.997, at: "2026-11-18T16:00:00Z" } },
  ],
  gpu: null,
  worker: { version: "0.0.0", renderVersion: 2, sandbox: "none", qualityCheck: 1 },
};

test("prepare_hardware_option: a job without an hwenc slot plans no hardware encoder (6E Task 31)", async () => {
  const { e, roots, facts, params } = await clipProject();
  const prep = async (name: string, hardware?: boolean) => {
    const inDir = join(tmp, "jobs", name, "in");
    mkdirSync(inDir, { recursive: true });
    const opts = { paramsJson: JSON.stringify(params), capsJson: JSON.stringify(AV1_WITH_GPU), ...(hardware === undefined ? {} : { hardware }) };
    const done = JSON.parse(await e.prepareRenderJob(roots, "main", facts.rev, "tl1", "0", "5", inDir, opts)) as { qualified?: Array<{ backend: string }>; software?: string[] };
    return { done, written: JSON.parse(readFileSync(join(inDir, "params.json"), "utf8")) as { qualified?: unknown[]; software?: string[] } };
  };
  // Absent: the job holds the slot, and the qualified GPU encoder is planned.
  const held = await prep("held");
  expect((held.done.qualified ?? []).map((q) => q.backend)).toEqual(["mf-hw"]);
  expect((await prep("true", true)).done.qualified?.map((q) => q.backend)).toEqual(["mf-hw"]);
  // `hardware: false` reaches Rust: software takes the plan.
  const none = await prep("none", false);
  expect(none.done.qualified ?? []).toEqual([]);
  expect(none.done.software).toEqual(["svt-av1"]);
  expect(none.written.qualified).toBeUndefined();
});
