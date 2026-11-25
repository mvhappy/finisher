// Media job inputs (6A plan Task 12): `Engine.prepareMediaJob` writes a job's snapshot,
// manifest and params, and `commitJobOutput` moves a finished file out of a job directory.
import { closeSync, linkSync, mkdirSync, openSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { blake3Hex, commitJobOutput, Engine, type FinNodeError, materialiseMediaInputs } from "../index.js";

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  // Resolved: no segment of a job path may be a link, and macOS answers `/var/…` for `/private/var/…`.
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-node-media-")));
  process.env.FIN_FONTS_OFFLINE = "1";
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  delete process.env.FIN_FONTS_OFFLINE;
  rmSync(tmp, { recursive: true, force: true });
});

/** The linked folder at `tmp` the files outside the project are named below (arch D40). */
const TMP_FOLDER = "01jf0000000000000000000tmp";
/** The `Roots` JSON of the project every test here opens (`join(tmp, "p")`): `TMP_FOLDER` and `folders`. */
const roots = (folders: Record<string, string> = {}) => JSON.stringify({ project: join(tmp, "p"), libraries: {}, folders: { [TMP_FOLDER]: tmp, ...folders } });
/** `path` below the project folder, or below the linked folder `id`. */
const inProject = (path: string) => ({ root: { kind: "project" }, path });
const inFolder = (id: string, path: string) => ({ root: { kind: "folder", id }, path });

const tx = (txId: string, baseRev: number, ops: unknown[]) =>
  JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

const video = { width: 160, height: 90, rate: "30" };
/** A made-up `fp2` fingerprint, `seed`'s BLAKE3: no file's. */
const fakeFp2 = (seed: string) => `fp2:${blake3Hex(Buffer.from(seed))}`;
const addAsset = (id: string, location: unknown) => ({ op: "asset.add", id, location, duration: "10", video, fingerprint: fakeFp2(id.slice(1)) });
const clip = (id: string, asset: string, at: string) => ({ op: "clip.insert", id, track: "t1", at, asset, sourceIn: "0", duration: "5" });

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

/** The fast fingerprint (`fp2`) of a file under 192 KiB: BLAKE3 of its size and bytes. */
function fastFingerprint(path: string): string {
  const bytes = readFileSync(path);
  const head = Buffer.alloc(8);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  return `fp2:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

interface Manifest {
  version: number;
  assets: { asset: string; kind: string; fingerprint: string; input: string; original: null | { path: string; size: number; mtimeNs: string; fileId?: string }; refused?: string }[];
  fonts: { cacheInput?: string; files: unknown[] };
}

interface Bound {
  type: string;
  path: string;
  size: number;
  mtimeNs: string;
  fileId?: string;
  reason?: string;
}

/**
 * The job's manifest with each asset's original as the local materialiser bound it under
 * `rootsJson` (#327: the manifest names inputs, `inputs.local.json` places them), and the grants
 * it answered.
 */
async function bind(inDir: string, rootsJson: string, legacy: Record<string, string> = {}): Promise<{ manifest: Manifest; sources: string[] }> {
  const answer = JSON.parse(await materialiseMediaInputs(inDir, JSON.stringify({ roots: JSON.parse(rootsJson), legacy }))) as { reads: string[] };
  const bound = read<{ inputs: Record<string, Bound> }>(inDir, "inputs.local.json").inputs;
  const raw = read<Manifest>(inDir, "manifest.json");
  const assets = raw.assets.map((a) => {
    const b = bound[a.input];
    const original = b?.type === "present" ? { path: b.path, size: b.size, mtimeNs: b.mtimeNs, ...(b.fileId === undefined ? {} : { fileId: b.fileId }) } : null;
    return { ...a, original, ...(b?.type === "absent" && b.reason !== undefined ? { refused: b.reason } : {}) };
  });
  return { manifest: { ...raw, assets }, sources: answer.reads };
}

/** A project: a1 (a file outside the project, below `TMP_FOLDER`, with its fingerprint) at 0–5 s, a2 (no file) at 5–10 s, a3 (a file, never used), a4 (below the project folder). */
/** `id`: the ids the commit minted, by placeholder (`$a1` → `a1_<tag>`, spec 4 §4.9.1). */
async function project(): Promise<{ e: Engine; dir: string; a1: string; inDir: string; id: Record<string, string> }> {
  const dir = join(tmp, "p");
  const e = (engine = await Engine.create(join(tmp, "sd"), dir, "Demo", "30"));
  const a1 = join(tmp, "a1.mp4");
  writeFileSync(a1, "twelve bytes");
  writeFileSync(join(tmp, "a3.mp4"), "unused");
  mkdirSync(join(dir, "assets"), { recursive: true });
  writeFileSync(join(dir, "assets", "rel.mp4"), "relative");
  const committed = await e.commit(
    tx("t1", 0, [
      // An original below a linked folder is granted only with its own fingerprint (6E Task 7b re-check, arch D40).
      { ...addAsset("$a1", inFolder(TMP_FOLDER, "a1.mp4")), fingerprint: fastFingerprint(a1) },
      addAsset("$a2", inFolder(TMP_FOLDER, "missing.mp4")),
      addAsset("$a3", inFolder(TMP_FOLDER, "a3.mp4")),
      addAsset("$a4", inProject("assets/rel.mp4")),
      clip("$c1", "$a1", "0"),
      clip("$c2", "$a2", "5"),
    ]),
  );
  const inDir = join(tmp, "job", "in");
  mkdirSync(inDir, { recursive: true });
  return { e, dir, a1, inDir, id: JSON.parse(committed).bindings };
}

const read = <T>(dir: string, name: string): T => JSON.parse(readFileSync(join(dir, name), "utf8")) as T;
const prepared = (json: string) => JSON.parse(json) as { rev: number; planSamples: { at: string; blake3: string }[]; legacy: Record<string, string> };

describe("prepareMediaJob", () => {
  test("the manifest lists the assets the plans reference and nothing else", async () => {
    const { e, inDir, a1, id } = await project();
    const first = prepared(await e.prepareMediaJob("main", "tl1", ["1"], inDir, { fontCache: join(tmp, "sd", "fonts") }));
    expect(first.rev).toBe(1);
    // The files the worker opens (plan 7C Task 7): the referenced assets' originals, bound.
    let bound = await bind(inDir, roots());
    expect(bound.sources).toEqual([a1]);
    let manifest = bound.manifest;
    expect(manifest.version).toBe(2);
    expect(manifest.assets.map((a) => a.asset)).toEqual([id.$a1]);
    expect(manifest.assets[0]).toMatchObject({ kind: "media", fingerprint: fastFingerprint(a1), input: `asset:${id.$a1}`, original: { path: a1, size: 12 } });
    // The font cache is named, not placed (#327).
    expect(manifest.fonts).toEqual({ cacheInput: "fonts", files: [] });
    // Both clips: the file that is not there is `null`, not an error.
    await e.prepareMediaJob("main", "tl1", ["1", "6"], inDir);
    bound = await bind(inDir, roots());
    // A missing original has no path to grant.
    expect(bound.sources).toEqual([a1]);
    manifest = bound.manifest;
    expect(manifest.assets.map((a) => [a.asset, a.original === null ? null : a.original.size])).toEqual([
      [id.$a1, 12],
      [id.$a2, null],
    ]);
    expect(manifest.fonts).toEqual({ files: [] });
    const original = manifest.assets[0]!.original!;
    expect(original.mtimeNs).toMatch(/^\d+$/);
    expect(statSync(a1).mtimeMs).toBeCloseTo(Number(BigInt(original.mtimeNs) / 1_000_000n), -1);
  });

  test("a relative stored path is read from the project folder", async () => {
    const { e, dir, inDir, id } = await project();
    await e.commit(tx("t2", 1, [clip("$c3", id.$a4!, "10")]));
    await e.prepareMediaJob("main", "tl1", ["11"], inDir);
    const { manifest } = await bind(inDir, roots());
    expect(manifest.assets.map((a) => [a.asset, a.original?.path, a.original?.size])).toEqual([[id.$a4, join(dir, "assets", "rel.mp4"), 8]]);
  });

  test("plan samples equal the plan evalFrame answers", async () => {
    const { e, inDir } = await project();
    const at = ["0", "7/2", "6", "19/2"];
    const { planSamples } = prepared(await e.prepareMediaJob("main", "tl1", at, inDir));
    expect(planSamples.map((s) => s.at)).toEqual(at);
    for (const s of planSamples) {
      const plan = await e.evalFrame("main", "tl1", s.at);
      expect(s.blake3).toBe(blake3Hex(Buffer.from(plan)));
    }
    expect(new Set(planSamples.map((s) => s.blake3)).size).toBe(4);
  });

  test("the snapshot is the engine's state and round-trips", async () => {
    const { e, inDir } = await project();
    const { rev } = prepared(await e.prepareMediaJob("main", "tl1", ["1"], inDir));
    const snap = read<{ branch: string; rev: number; project: unknown }>(inDir, "snapshot.json");
    const engineState = JSON.parse(await e.snapshot("main")) as { rev: number; project: Record<string, unknown> };
    // The worker's snapshot: the engine's, its `legacy` paths blanked (none here, #327). The
    // reader floor `snapshot.get` adds for clients and plugins (arch D39, #637) is not part of
    // it: the worker is this build, reads the typed `Project` and checks no floor (#734).
    const { minModelSchemaVersion: _floor, ...state } = engineState.project;
    expect(snap).toEqual({ branch: "main", rev, project: state });
    expect(snap.project).not.toHaveProperty("minModelSchemaVersion");
    expect(rev).toBe(engineState.rev);
  });

  test("params.json is the job's params with the samples filled in", async () => {
    const { e, inDir } = await project();
    const params = { timeline: "tl1", at: ["1", "6"], size: { width: 64, height: 36 }, outName: "look", projectId: e.projectId, branch: "main", rev: 1 };
    const { planSamples } = prepared(await e.prepareMediaJob("main", "tl1", params.at, inDir, { paramsJson: JSON.stringify(params) }));
    expect(read(inDir, "params.json")).toEqual({ ...params, planSamples });
    expect(readdirSync(inDir).sort()).toEqual(["inputs.json", "manifest.json", "params.json", "snapshot.json"]);
  });

  test("a time past the end is an empty frame", async () => {
    const { e, inDir } = await project();
    const { planSamples } = prepared(await e.prepareMediaJob("main", "tl1", ["99"], inDir));
    expect(JSON.parse(await e.evalFrame("main", "tl1", "99")).layers).toEqual([]);
    expect(planSamples).toHaveLength(1);
    expect(read<Manifest>(inDir, "manifest.json").assets).toEqual([]);
  });

  test("a failure writes nothing", async () => {
    const { e, inDir } = await project();
    // (`evalFrame` past the timeline's end is an empty plan, not an error.)
    expect((await rejection(e.prepareMediaJob("main", "tl9", ["1"], inDir))).code).toBe("NOT_FOUND");
    expect((await rejection(e.prepareMediaJob("main", "tl1", ["soon"], inDir))).code).toBe("INVALID_TIME");
    expect((await rejection(e.prepareMediaJob("nope", "tl1", ["1"], inDir))).code).toBe("BRANCH_NOT_FOUND");
    const bad = JSON.stringify({ timeline: "tl1", at: ["1"], outName: "../x" });
    expect((await rejection(e.prepareMediaJob("main", "tl1", ["1"], inDir, { paramsJson: bad }))).code).toBe("JOB_PARAMS_INVALID");
    expect((await rejection(e.prepareMediaJob("main", "tl1", ["1"], inDir, { paramsJson: "{" }))).code).toBe("JOB_PARAMS_INVALID");
    expect(readdirSync(inDir)).toEqual([]);
    // The directory must exist: a write failure is `SHM_REFUSED`, naming the file.
    const e2 = await rejection(e.prepareMediaJob("main", "tl1", ["1"], join(tmp, "nowhere")));
    expect([e2.code, (e2.details as { reason: string }).reason]).toEqual(["SHM_REFUSED", "missing"]);
  });

  // Review M3: the limit on a frame's side applies to the size drawn, named or not.
  test("a timeline larger than the limit needs a size", async () => {
    const { e, inDir } = await project();
    await e.commit(tx("t2", 1, [{ op: "timeline.set", timeline: "tl1", path: "resolution", value: [8200, 64] }]));
    const params = { timeline: "tl1", at: ["1"], outName: "look", projectId: e.projectId, branch: "main", rev: 2 };
    const err = await rejection(e.prepareMediaJob("main", "tl1", ["1"], inDir, { paramsJson: JSON.stringify(params) }));
    expect([err.code, (err.details as { field: string }).field]).toEqual(["JOB_PARAMS_INVALID", "size"]);
    expect(readdirSync(inDir)).toEqual([]);
    const sized = { ...params, size: { width: 640, height: 8 } };
    await e.prepareMediaJob("main", "tl1", ["1"], inDir, { paramsJson: JSON.stringify(sized) });
    expect(readdirSync(inDir).sort()).toEqual(["inputs.json", "manifest.json", "params.json", "snapshot.json"]);
  });

  // Review L2: the inputs go in below no link.
  test.skipIf(process.platform === "win32")("an in/ that is a link is refused and nothing is written through it", async () => {
    const { e } = await project();
    const job = join(tmp, "job2");
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(job);
    mkdirSync(elsewhere);
    symlinkSync(elsewhere, join(job, "in"));
    const err = await rejection(e.prepareMediaJob("main", "tl1", ["1"], join(job, "in")));
    expect([err.code, (err.details as { reason: string }).reason]).toEqual(["SHM_REFUSED", "link"]);
    expect(readdirSync(elsewhere)).toEqual([]);
  });

  test("a second prepare replaces the files; a planted link is replaced, not followed", async () => {
    const { e, inDir } = await project();
    await e.prepareMediaJob("main", "tl1", ["1"], inDir);
    if (process.platform !== "win32") {
      const outside = join(tmp, "outside.json");
      writeFileSync(outside, "keep");
      rmSync(join(inDir, "manifest.json"));
      symlinkSync(outside, join(inDir, "manifest.json"));
      writeFileSync(join(inDir, "snapshot.json.tmp"), "junk");
      await e.prepareMediaJob("main", "tl1", ["1"], inDir);
      expect(readFileSync(outside, "utf8")).toBe("keep");
    }
    expect(read<Manifest>(inDir, "manifest.json").version).toBe(2);
    expect(readdirSync(inDir).sort()).toEqual(["inputs.json", "manifest.json", "snapshot.json"]);
  });
});

// 6E Task 7b re-check: an original inside the project with no link on the way is walked and
// granted; one reached by resolving links (a linked folder, a leaf link, an absolute path)
// needs its own fingerprint, for looks, listens and the asset jobs alike.
describe("which originals a worker is granted", () => {
  test.skipIf(process.platform === "win32")("one reached through a link or by absolute path only with its own fingerprint", async () => {
    const dir = join(tmp, "p");
    const e = (engine = await Engine.create(join(tmp, "sd"), dir, "Contain", "30"));
    const outside = join(tmp, "outside");
    mkdirSync(outside);
    const secret = join(outside, "id_rsa");
    writeFileSync(secret, "PRIVATE KEY");
    const clipFile = join(outside, "clip.mp4");
    writeFileSync(clipFile, "a real clip");
    mkdirSync(join(dir, "assets"), { recursive: true });
    symlinkSync(outside, join(dir, "linked"));
    symlinkSync(secret, join(dir, "assets", "leaf.mp4"));
    const audio = { sampleRate: 48000, channels: 2 };
    const add = (id: string, location: unknown, fingerprint: string) => ({ ...addAsset(id, location), audio, fingerprint });
    // The folder outside the project, linked (arch D40): what is read below it is checked by content.
    const OUTSIDE = "01jf0000000000000000000xyz";
    const committed = await e.commit(
      tx("t1", 0, [
        add("$a1", inProject("linked/id_rsa"), fakeFp2("a1")),
        add("$a2", inProject("assets/leaf.mp4"), fakeFp2("a2")),
        add("$a3", inFolder(OUTSIDE, "id_rsa"), fakeFp2("a3")),
        add("$a4", inFolder(OUTSIDE, "clip.mp4"), fastFingerprint(clipFile)),
        clip("$c1", "$a1", "0"),
        clip("$c2", "$a2", "5"),
        clip("$c3", "$a3", "10"),
        clip("$c4", "$a4", "15"),
        // A listen reads the audio track.
        ...["$a1", "$a2", "$a3", "$a4"].map((asset, i) => ({ op: "item.insert", id: `$i${i}`, track: "t2", at: String(5 * i), duration: "5", mode: "overwrite", kind: "clip", asset, sourceIn: "0" })),
      ]),
    );
    // Minted ids carry the device tag (spec 4 §4.9.1).
    const id = JSON.parse(committed).bindings as Record<string, string>;
    const inDir = join(tmp, "job", "in");
    mkdirSync(inDir, { recursive: true });
    const want = [
      [id.$a1!, null, "changed"],
      [id.$a2!, null, "changed"],
      [id.$a3!, null, "changed"],
      [id.$a4!, clipFile, undefined],
    ] as const;
    const r = roots({ [OUTSIDE]: outside });
    const verdicts = async () => {
      const b = await bind(inDir, r);
      return { sources: b.sources, verdicts: b.manifest.assets.map((a) => [a.asset, a.original?.path ?? null, a.refused]) };
    };
    await e.prepareMediaJob("main", "tl1", ["1", "6", "11", "16"], inDir);
    expect(await verdicts()).toEqual({ sources: [clipFile], verdicts: want });
    await e.prepareListenJob("main", "tl1", "0", "20", inDir);
    expect(await verdicts()).toEqual({ sources: [clipFile], verdicts: want });
    // Thumbs, proxy, pcm, waveform and probeDeep all prepare through `prepareAssetJob`.
    for (const [id, path, refused] of want) {
      await e.prepareAssetJob("main", id, inDir);
      expect(await verdicts()).toEqual({ sources: path === null ? [] : [path], verdicts: [[id, path, refused]] });
    }
  });
});

describe("commitJobOutput", () => {
  const unix = process.platform !== "win32";

  test("moves a finished file, replacing the destination", async () => {
    const out = join(tmp, "job", "out");
    mkdirSync(out, { recursive: true });
    const dest = join(tmp, "dest");
    mkdirSync(dest);
    writeFileSync(join(out, "look-0.png"), "frame");
    writeFileSync(join(dest, "x.png"), "old");
    await commitJobOutput(join(out, "look-0.png"), join(dest, "x.png"), 1 << 20);
    expect(readFileSync(join(dest, "x.png"), "utf8")).toBe("frame");
    expect(readdirSync(out)).toEqual([]);
  });

  // Review B1: a warm worker is alive and may hold the file it wrote. `copy` gives the
  // destination a new inode, so what the worker writes later never reaches it.
  test.skipIf(!unix)("a copy commit is safe from a writer that still holds the file", async () => {
    const out = join(tmp, "job", "out");
    mkdirSync(out, { recursive: true });
    const dest = join(tmp, "dest");
    mkdirSync(dest);
    writeFileSync(join(out, "look-0.png"), "frame");
    const fd = openSync(join(out, "look-0.png"), "a");
    try {
      await commitJobOutput(join(out, "look-0.png"), join(dest, "x.png"), 1 << 20, true);
      expect(readdirSync(dest)).toEqual(["x.png"]);
      writeSync(fd, " and more");
      expect(readFileSync(join(dest, "x.png"), "utf8")).toBe("frame");
      expect(statSync(join(dest, "x.png")).nlink).toBe(1);
      // A rename (the default) hands the destination the writer's own file.
      writeFileSync(join(out, "look-1.png"), "frame");
      const fd2 = openSync(join(out, "look-1.png"), "a");
      await commitJobOutput(join(out, "look-1.png"), join(dest, "y.png"), 1 << 20);
      writeSync(fd2, " and more");
      closeSync(fd2);
      expect(readFileSync(join(dest, "y.png"), "utf8")).toBe("frame and more");
    } finally {
      closeSync(fd);
    }
    const link = join(out, "link.png");
    symlinkSync(join(dest, "x.png"), link);
    const err = await rejection(commitJobOutput(link, join(dest, "z.png"), 1 << 20, true));
    expect((err.details as { reason: string }).reason).toBe("link");
  });

  test("refuses what is not a plain file of the job, and a file over the cap", async () => {
    const out = join(tmp, "job", "out");
    mkdirSync(out, { recursive: true });
    const dest = join(tmp, "dest");
    mkdirSync(dest);
    writeFileSync(join(out, "big.png"), "0123456789");
    const over = await rejection(commitJobOutput(join(out, "big.png"), join(dest, "big.png"), 4));
    expect([over.code, (over.details as { reason: string }).reason]).toEqual(["SHM_REFUSED", "overCap"]);
    const gone = await rejection(commitJobOutput(join(out, "none.png"), join(dest, "none.png"), 4));
    expect((gone.details as { reason: string }).reason).toBe("missing");
    if (unix) {
      symlinkSync(join(out, "big.png"), join(out, "link.png"));
      linkSync(join(out, "big.png"), join(out, "hard.png"));
      for (const [name, reason] of [
        ["link.png", "link"],
        ["hard.png", "hardLinked"],
      ] as const) {
        const err = await rejection(commitJobOutput(join(out, name), join(dest, name), 1 << 20));
        expect([err.code, (err.details as { reason: string }).reason]).toEqual(["SHM_REFUSED", reason]);
      }
    }
    expect(readdirSync(dest)).toEqual([]);
    expect((await rejection(commitJobOutput("relative.png", join(dest, "r.png"), 4))).code).toBe("SHM_REFUSED");
  });
});
