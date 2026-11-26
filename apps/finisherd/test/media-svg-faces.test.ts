// #275 host half: `media.svgCheck` with the faces of the families an SVG asks for. finisherd
// resolves an SVG's families (its faceless pass's `fonts`) against the project's pins as the look
// does (every pin of a family the SVG names, never a generic family), submits a check with those
// faces' font files, keeps and dedupes its verdict by (BLAKE3, faces), and a look lists the faced
// pass when one is kept (else the faceless one, and starts the faced check). A faceless verdict's
// key is unchanged, so verdicts kept before faces existed still answer (and `media.svgVerdict`,
// whose client converts with no faces, answers only those).
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import type { SvgCheckParams, SvgCheckResult, SvgChecks as SvgChecksFile, SvgFace } from "@finisher/core-types";
import { createHash } from "node:crypto";
import { stagedBlake3, testHooks, validateJobParams } from "@finisher/fin-node";
import { Cause, Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_SVG_CHECK, mediaSvgCheckKind } from "../src/jobs/kinds/media.svgCheck.ts";
import type { LookCheckQueue } from "../src/media/look-check-queue.ts";
import { type CheckEngine, makeSvgChecks, type SvgCheckDeps, type SvgChecks, writeLookSvgChecks } from "../src/media/svg-check.ts";
import { type FaceSource, facesFor, facesKey, faceSources, isGenericFamily } from "../src/media/svg-faces.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-svg-faces-"));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));
afterEach(async () => {
  await closeTestEngines();
});

const sha = (c: string) => c.repeat(64);
/** A file id as the catalog records it (fin-library): the inode as 8 big-endian bytes, on Windows the 16-byte FileIdInfo (NTFS: the 64-bit index, little-endian, zero-extended). */
const recordedId = (ino: bigint): string => {
  const id = Buffer.alloc(process.platform === "win32" ? 16 : 8);
  if (process.platform === "win32") id.writeBigUInt64LE(ino);
  else id.writeBigUInt64BE(ino);
  return id.toString("base64");
};
const pin = (family: string, sha256: string, face = 0, weight = 400, italic = false) => ({ family, weight, italic, face, sha256, size: 10, format: "ttf", scripts: ["Latn"], source: { type: "asset", asset: "f" } });
const pins = {
  "Test Sans|400|normal": pin("Test Sans", sha("b")),
  "Test Sans|700|normal": pin("Test Sans", sha("a"), 0, 700),
  "Test Sans|400|italic": pin("Test Sans", sha("a"), 0, 400, true),
  "Serif Two|400|normal": pin("Serif Two", sha("c"), 1),
  "serif|400|normal": pin("serif", sha("d")),
};

describe("the faces of an SVG's families", () => {
  test("every pin of a family the SVG names, as the look resolves them: sorted, unique, never a generic family", () => {
    expect(facesFor(["Test Sans"], pins)).toEqual([
      { sha256: sha("a"), face: 0 },
      { sha256: sha("b"), face: 0 },
    ]);
    expect(facesFor(["Serif Two", "Test Sans", "Arial"], pins)).toEqual([
      { sha256: sha("a"), face: 0 },
      { sha256: sha("b"), face: 0 },
      { sha256: sha("c"), face: 1 },
    ]);
    // A generic family is never pinned (fin-graphics' `is_generic_family`), whatever a pin says.
    expect(facesFor(["serif", "SANS-SERIF"], pins)).toEqual([]);
    expect(["serif", "Sans-Serif", "monospace", "cursive", "fantasy"].every(isGenericFamily)).toBe(true);
    expect(isGenericFamily("Test Sans")).toBe(false);
    // As written: a family is matched exactly.
    expect(facesFor(["test sans"], pins)).toEqual([]);
    expect(facesFor([], pins)).toEqual([]);
    expect(facesFor(["Test Sans"], undefined)).toEqual([]);
  });

  test("the key names each face once, in order", () => {
    expect(facesKey([])).toBe("");
    expect(facesKey([{ sha256: sha("b"), face: 0 }, { sha256: sha("a"), face: 2 }, { sha256: sha("b"), face: 0 }])).toBe(`${sha("a")}:2,${sha("b")}:0`);
  });

  test("a face's bytes: the font cache's file, else the manifest's font file of its SHA-256, each only when it holds those bytes (as the look reads them); a face with neither is left out", async () => {
    const cache = mkdtempSync(join(work, "fonts-"));
    const dir = mkdtempSync(join(work, "files-"));
    const sha256 = (text: string) => createHash("sha256").update(text).digest("hex");
    const file = (name: string, text: string) => {
      const path = join(dir, name);
      writeFileSync(path, text);
      const st = statSync(path, { bigint: true });
      return { path, size: Number(st.size), mtimeNs: st.mtimeNs.toString(), fileId: recordedId(st.ino) };
    };
    const [a, b, c, d] = ["font a", "font b", "font c", "font d"].map(sha256) as [string, string, string, string];
    // a: the cache's file. b: a corrupt cache file (other bytes under its name) shadows nothing:
    // the manifest's file of b is used. c: only a manifest file of other bytes: left out. d: none.
    writeFileSync(join(cache, a), "font a");
    writeFileSync(join(cache, b), "not font b");
    const manifest = {
      fonts: {
        cache,
        files: [
          { sha256: b, original: file("b.ttf", "font b") },
          { sha256: c, original: file("c.ttf", "not font c") },
        ],
      },
    };
    const faces: SvgFace[] = [a, b, c, d].map((sha256) => ({ sha256, face: 0 }));
    expect(await faceSources(faces, manifest)).toEqual([
      { sha256: a, face: 0, path: join(cache, a) },
      { sha256: b, face: 0, path: join(dir, "b.ttf") },
    ]);
    // A manifest file is taken only as the look's opener takes it (`open_original`): an absolute
    // path, its recorded size, mtime and file id. Same bytes, touched or copied back, are not
    // read; the next candidate is.
    const good = file("b2.ttf", "font b");
    const of = (...originals: Array<Record<string, unknown>>) => ({ fonts: { files: originals.map((original) => ({ sha256: b, original: { ...good, ...original } })) } });
    const one = [{ sha256: b, face: 0 }];
    expect(await faceSources(one, of({}))).toEqual([{ sha256: b, face: 0, path: good.path }]);
    expect(await faceSources(one, of({ size: 1 }))).toEqual([]);
    expect(await faceSources(one, of({ mtimeNs: (BigInt(good.mtimeNs) - 1_000_000_000n).toString() }))).toEqual([]);
    expect(await faceSources(one, of({ fileId: recordedId(0x0707_0707n) }))).toEqual([]);
    expect(await faceSources(one, of({ path: "b2.ttf" }))).toEqual([]);
    // A refused candidate falls through to the next.
    expect(await faceSources(one, of({ mtimeNs: "1" }, {}))).toEqual([{ sha256: b, face: 0, path: good.path }]);
    expect(await faceSources(faces, { fonts: { files: [] } })).toEqual([]);
  });

  test("a byte-identical copy keeping the mtime, put in the manifest file's place, is refused by its file id as the opener refuses it", async () => {
    const dir = mkdtempSync(join(work, "copy-"));
    const path = join(dir, "f.ttf");
    const copy = join(dir, "copy.ttf");
    writeFileSync(path, "font f");
    copyFileSync(path, copy);
    const at = new Date(1_700_000_000_000);
    utimesSync(path, at, at);
    utimesSync(copy, at, at);
    const st = statSync(path, { bigint: true });
    const original = { path, size: Number(st.size), mtimeNs: st.mtimeNs.toString(), fileId: recordedId(st.ino) };
    const manifest = { fonts: { files: [{ sha256: createHash("sha256").update("font f").digest("hex"), original }] } };
    const one = [{ sha256: manifest.fonts.files[0]!.sha256, face: 0 }];
    expect(await faceSources(one, manifest)).toEqual([{ ...one[0], path }]);
    renameSync(copy, path);
    expect(statSync(path, { bigint: true }).mtimeNs.toString()).toBe(original.mtimeNs);
    expect(await faceSources(one, manifest)).toEqual([]);
  });

  test("a manifest file is judged by the look worker's own opener (#583): a record it could not use, or a whole id that differs, is not the file", async () => {
    const dir = mkdtempSync(join(work, "opener-"));
    const path = join(dir, "f.ttf");
    writeFileSync(path, "font f");
    const st = statSync(path, { bigint: true });
    const original = { path, size: Number(st.size), mtimeNs: st.mtimeNs.toString(), fileId: recordedId(st.ino) };
    const sha256 = createHash("sha256").update("font f").digest("hex");
    const one = [{ sha256, face: 0 }];
    const with_ = (o: Record<string, unknown>) => ({ fonts: { files: [{ sha256, original: o as typeof original }] } });
    expect(await faceSources(one, with_(original))).toEqual([{ ...one[0], path }]);
    // The hash is kept now; a kept hash never skips the check.
    expect(await faceSources(one, with_({ ...original, size: original.size + 1 }))).toEqual([]);
    // A record without its size or mtime is no manifest the worker reads: the host refuses it too.
    const { mtimeNs: _m, ...noMtime } = original;
    expect(await faceSources(one, with_(noMtime))).toEqual([]);
    const { size: _s, ...noSize } = original;
    expect(await faceSources(one, with_(noSize))).toEqual([]);
    // Without an id, size and mtime decide (Decision 22), as the opener.
    expect(await faceSources(one, with_({ ...original, fileId: null }))).toEqual([{ ...one[0], path }]);
    if (process.platform === "win32") {
      // A 128-bit FileIdInfo id (ReFS) whose high half differs is another file, though Node's
      // 64-bit index (its low half) is equal.
      const high = Buffer.from(original.fileId, "base64");
      high.writeUInt8(0x80, 15);
      expect(await faceSources(one, with_({ ...original, fileId: high.toString("base64") }))).toEqual([]);
    }
  });
});

describe("the kind with faces", () => {
  const blake3 = sha("e");
  const faces = [
    { sha256: sha("a"), face: 0 },
    { sha256: sha("a"), face: 1 },
    { sha256: sha("b"), face: 0 },
  ];
  test("grants each face's font file once; a faced check dedupes apart from the faceless one, whose identity is unchanged", () => {
    const k = mediaSvgCheckKind({ staged: () => undefined, font: () => undefined });
    const files = typeof k.files === "function" ? k.files({ fingerprint: "fp", blake3, faces }) : k.files;
    expect(files).toEqual([
      { name: "in/svg.svg", mode: "read" },
      { name: `in/fonts/${sha("a")}`, mode: "read" },
      { name: `in/fonts/${sha("b")}`, mode: "read" },
    ]);
    const plain = typeof k.files === "function" ? k.files({ fingerprint: "fp", blake3 }) : k.files;
    expect(plain).toEqual([{ name: "in/svg.svg", mode: "read" }]);
    expect(k.dedupe?.({ fingerprint: "fp", blake3 })).toBe(JSON.stringify([MEDIA_SVG_CHECK, blake3]));
    expect(k.dedupe?.({ fingerprint: "fp", blake3, faces: [] })).toBe(JSON.stringify([MEDIA_SVG_CHECK, blake3]));
    expect(k.dedupe?.({ fingerprint: "fp", blake3, faces })).toBe(JSON.stringify([MEDIA_SVG_CHECK, blake3, facesKey(faces)]));
    expect(validateJobParams(MEDIA_SVG_CHECK, 2, { fingerprint: "fp", blake3, faces })).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_SVG_CHECK, 2, { fingerprint: "fp", blake3, faces: [{ sha256: sha("a") }] })).toMatchObject({ ok: false });
  });
});

const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">${body}</svg>`;
let n = 0;
const write = (text: string) => {
  const path = join(work, `f${n++}.svg`);
  writeFileSync(path, text);
  return path;
};

/** Checks over a fake engine answering each submit with `answer(params)` (a pass, by default, answering the params' faces). */
function fakeChecks(answer?: (p: SvgCheckParams) => JobView, deps: Partial<SvgCheckDeps> = {}) {
  const submitted: SvgCheckParams[] = [];
  const held: Array<string | undefined> = [];
  let checks: SvgChecks | undefined;
  const pass = (p: SvgCheckParams, fonts: string[]): JobView => {
    const result: SvgCheckResult = { fingerprint: p.fingerprint, blake3: p.blake3, size: { width: 64, height: 32 }, fonts, raster: { width: 4096, height: 2048 }, ...(p.faces === undefined ? {} : { faces: p.faces }), millis: 1 };
    return { id: "j", state: "succeeded", result } as unknown as JobView;
  };
  const engine: CheckEngine = {
    submit: (_o, spec) =>
      Effect.sync(() => {
        const p = spec.params as SvgCheckParams;
        submitted.push(p);
        // The kind's prepare reads the font files the checks hold for the job.
        for (const f of p.faces ?? []) held.push(checks?.font(f.sha256));
        return { id: `j${submitted.length}` } as JobView;
      }),
    wait: () => Effect.sync(() => [answer?.(submitted.at(-1)!) ?? pass(submitted.at(-1)!, ["Test Sans"])]),
  };
  checks = makeSvgChecks({ serverData: mkdtempSync(join(work, "sd-")), engine: () => engine, ...deps });
  return { checks, submitted, held, pass };
}

const fingerprintOf = async (path: string) => (JSON.parse(await (await import("@finisher/fin-node")).probe(path)) as { fingerprint: string }).fingerprint;
const sources = (faces: SvgFace[], path = "/fonts/x.ttf"): FaceSource[] => faces.map((f) => ({ ...f, path }));

describe("verdicts by faces", () => {
  const faces = [{ sha256: sha("a"), face: 0 }];

  test("a faced check submits its faces and is kept by (BLAKE3, faces): the faceless verdict of the same bytes is another", async () => {
    const f = fakeChecks();
    const path = write(svg('<text font-family="Test Sans">a</text>'));
    const fp = await fingerprintOf(path);
    const blake3 = await stagedBlake3(path);
    const done = await Effect.runPromise(f.checks.check(fp, path, sources(faces, "/fonts/a.ttf")));
    expect(done.faces).toEqual(faces);
    expect(f.submitted).toEqual([{ fingerprint: fp, blake3, faces }]);
    // The fonts were held for the job's prepare while it ran, and let go after.
    expect(f.held).toEqual(["/fonts/a.ttf"]);
    expect(f.checks.font(sha("a"))).toBeUndefined();
    expect(await f.checks.verdict(blake3)).toBeUndefined();
    expect((await f.checks.verdict(blake3, faces))?.ok).toBe(true);
    // A faced verdict is no fingerprint's pass: looks list faceless passes' bytes.
    expect(await f.checks.passing(fp)).toBeUndefined();
    // Kept: the same faces submit nothing again; no faces do.
    await Effect.runPromise(f.checks.check(fp, path, sources(faces)));
    expect(f.submitted).toHaveLength(1);
    await Effect.runPromise(f.checks.check(fp, path));
    expect(f.submitted.at(-1)).toEqual({ fingerprint: fp, blake3 });
    expect((await f.checks.passing(fp))?.faces).toBeUndefined();
  });

  test("a pass answering other faces than asked is no verdict of them", async () => {
    const f = fakeChecks((p) => {
      const { faces: _, ...rest } = p;
      return fakeChecks().pass(rest, ["Test Sans"]);
    });
    const path = write(svg('<text font-family="Test Sans">b</text>'));
    const exit = await Effect.runPromiseExit(f.checks.check(await fingerprintOf(path), path, sources(faces)));
    expect(Exit.isFailure(exit) && (Cause.squash(exit.cause) as FinError).code).toBe("SVG_UNCHECKED");
    expect(await f.checks.verdict(await stagedBlake3(path), faces)).toBeUndefined();
  });

  test("a look lists the faced pass once kept; before it, the faceless pass, wanting the faces", async () => {
    const f = fakeChecks();
    const path = write(svg('<text font-family="Test Sans">c</text>'));
    const fp = await fingerprintOf(path);
    const blake3 = await stagedBlake3(path);
    const resolve = (families: ReadonlyArray<string>) => (families.includes("Test Sans") ? sources(faces) : []);
    // No pass at all: nothing listed.
    expect(await f.checks.lookPass(fp, resolve)).toBeUndefined();
    await f.checks.ensure(fp, path);
    expect(f.submitted).toEqual([{ fingerprint: fp, blake3 }]);
    const before = await f.checks.lookPass(fp, resolve);
    expect(before).toEqual({ checked: { fingerprint: fp, blake3, raster: { width: 4096, height: 2048 } }, wants: sources(faces) });
    // A family no pin resolves wants nothing: the faceless pass is the listing.
    expect(await f.checks.lookPass(fp, () => [])).toEqual({ checked: { fingerprint: fp, blake3, raster: { width: 4096, height: 2048 } } });
    await f.checks.ensure(fp, path, undefined, before!.wants);
    expect(f.submitted.at(-1)).toEqual({ fingerprint: fp, blake3, faces });
    expect(await f.checks.lookPass(fp, resolve)).toEqual({ checked: { fingerprint: fp, blake3, raster: { width: 4096, height: 2048 }, faces } });
    // Kept: a later look's ensure of those faces starts nothing.
    await f.checks.ensure(fp, path, undefined, sources(faces));
    expect(f.submitted).toHaveLength(2);
  });

  test("a faced refusal is kept: the look lists the faceless pass with the refusal (its text undrawn, not retryable) and checks the faces no more", async () => {
    const f = fakeChecks((p) =>
      p.faces === undefined
        ? fakeChecks().pass(p, ["Test Sans"])
        : ({ id: "j", state: "failed", error: { code: "SVG_UNSAFE", message: "too much text", details: { reason: "text memory" } } } as unknown as JobView),
    );
    const path = write(svg('<text font-family="Test Sans">d</text>'));
    const fp = await fingerprintOf(path);
    const blake3 = await stagedBlake3(path);
    await f.checks.ensure(fp, path);
    await f.checks.ensure(fp, path, undefined, sources(faces));
    expect((await f.checks.verdict(blake3, faces))?.ok).toBe(false);
    const resolve = () => sources(faces);
    // No `wants`: the look starts nothing; `facesRefused` makes the worker's part skip final.
    expect(await f.checks.lookPass(fp, resolve)).toEqual({
      checked: { fingerprint: fp, blake3, raster: { width: 4096, height: 2048 }, facesRefused: { faces, code: "SVG_UNSAFE", reason: "text memory" } },
    });
    await f.checks.ensure(fp, path, undefined, sources(faces));
    expect(f.submitted).toHaveLength(2);
    // The faceless pass stands: a faced refusal never moves what looks list.
    expect((await f.checks.passing(fp))?.blake3).toBe(blake3);
  });

  test("a file changed under its fingerprint is never staged or checked for the faces: changed, then backed off", async () => {
    const path = write(svg('<text font-family="Test Sans">e</text>'));
    const fp = await fingerprintOf(path);
    // A staging that copies the file and answers its fingerprint unchanged (a large file's
    // sampled fingerprint can miss an edit).
    const staged: string[] = [];
    const stage = async (from: string, to: string) => (staged.push(from), copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: fp }));
    const f = fakeChecks(undefined, { stage });
    await f.checks.ensure(fp, path);
    expect(f.submitted).toHaveLength(1);
    expect(staged).toHaveLength(1);
    // The file is now other bytes under the same fingerprint.
    writeFileSync(path, svg('<text font-family="Test Sans">changed</text>'));
    const now = await stagedBlake3(path);
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed" });
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "backedOff" });
    expect(staged).toHaveLength(1);
    expect(f.submitted).toHaveLength(1);
    expect(await f.checks.verdict(now, faces)).toBeUndefined();
  });

  test("bytes that change after the in-place hash are refused at staging: changed, nothing submitted or kept", async () => {
    const path = write(svg('<text font-family="Test Sans">f</text>'));
    const fp = await fingerprintOf(path);
    const other = svg('<text font-family="Test Sans">drifted</text>');
    let drift = false;
    // The staging reads the file after the hash: it now holds other bytes, its fingerprint the same.
    const stage = async (from: string, to: string) => (copyFileSync(from, to), drift && writeFileSync(to, other), JSON.stringify({ kind: "svg", fingerprint: fp }));
    const f = fakeChecks(undefined, { stage });
    await f.checks.ensure(fp, path);
    drift = true;
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed" });
    expect(f.submitted).toHaveLength(1);
    writeFileSync(join(work, "drifted.svg"), other);
    expect(await f.checks.verdict(await stagedBlake3(join(work, "drifted.svg")), faces)).toBeUndefined();
  });

  test("a file whose staging probe answers another fingerprint after the in-place hash is changed, then backed off", async () => {
    const path = write(svg('<text font-family="Test Sans">i</text>'));
    const fp = await fingerprintOf(path);
    let moved = false;
    const staged: string[] = [];
    // The hash in place met the pass's bytes; the staging reads the file after it changed.
    const stage = async (from: string, to: string) => (staged.push(from), copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: moved ? "fp-moved" : fp }));
    const f = fakeChecks(undefined, { stage });
    await f.checks.ensure(fp, path);
    moved = true;
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed" });
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "backedOff" });
    expect(staged).toHaveLength(2);
    expect(f.submitted).toHaveLength(1);
  });

  test("a font file the worker refuses as other bytes (replaced before its copy) is changed, then backed off", async () => {
    const path = write(svg('<text font-family="Test Sans">j</text>'));
    const fp = await fingerprintOf(path);
    const f = fakeChecks((p) =>
      p.faces === undefined
        ? fakeChecks().pass(p, ["Test Sans"])
        : ({ id: "j", state: "failed", error: { code: "JOB_INPUT_INVALID", message: "not the font file the check names", details: { file: `in/fonts/${sha("a")}` } } } as unknown as JobView),
    );
    await f.checks.ensure(fp, path);
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed", font: true });
    // Run once more (a deduped job may have read another owner's file), then never again for a while.
    expect(f.submitted).toHaveLength(3);
    expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "backedOff", font: true });
    expect(f.submitted).toHaveLength(3);
    expect(await f.checks.verdict(await stagedBlake3(path), faces)).toBeUndefined();
  });

  test("a drifted font's back-off ends after hungBackoffMs: that font file is checked again", async () => {
    const path = write(svg('<text font-family="Test Sans">n</text>'));
    const fp = await fingerprintOf(path);
    const refused = { id: "j", state: "failed", error: { code: "JOB_INPUT_INVALID", message: "not the font file the check names", details: { file: `in/fonts/${sha("a")}` } } } as unknown as JobView;
    const f = fakeChecks((p) => (p.faces === undefined ? fakeChecks().pass(p, ["Test Sans"]) : refused), { hungBackoffMs: 60_000 });
    await f.checks.ensure(fp, path);
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed", font: true });
      const runs = f.submitted.length;
      vi.setSystemTime(Date.now() + 59_000);
      expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "backedOff", font: true });
      expect(f.submitted).toHaveLength(runs);
      vi.setSystemTime(Date.now() + 1_000);
      expect(await f.checks.ensure(fp, path, undefined, sources(faces))).toEqual({ kind: "changed", font: true });
      expect(f.submitted.length).toBeGreaterThan(runs);
    } finally {
      vi.useRealTimers();
    }
  });

  test("concurrent ensures of one SVG with other font files of its faces are runs of their own, never one's answer for the other (#584)", async () => {
    const path = write(svg('<text font-family="Test Sans">o</text>'));
    const fp = await fingerprintOf(path);
    const f = fakeChecks();
    await f.checks.ensure(fp, path);
    const a = f.checks.ensure(fp, path, undefined, sources(faces, "/fonts/a.ttf"));
    const b = f.checks.ensure(fp, path, undefined, sources(faces, "/fonts/b.ttf"));
    // The same files: the run in flight.
    expect(f.checks.ensure(fp, path, undefined, sources(faces, "/fonts/a.ttf"))).toBe(a);
    expect(b).not.toBe(a);
    expect(await Promise.all([a, b])).toEqual([
      { kind: "verdict", verdict: expect.objectContaining({ ok: true }) },
      { kind: "verdict", verdict: expect.objectContaining({ ok: true }) },
    ]);
  });

  test("a font drift while two files of its bytes are held backs neither off: the job may have copied the other one", async () => {
    // Two looks check two SVGs at once with one font's bytes from two files; the kind's prepare
    // copies the first file held, so a refusal cannot say whose file drifted (#584 review).
    const [p1, p2] = [write(svg('<text font-family="Test Sans">k</text>')), write(svg('<text font-family="Test Sans">l</text>'))];
    const [fp1, fp2] = [await fingerprintOf(p1), await fingerprintOf(p2)];
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const submitted: SvgCheckParams[] = [];
    const refused = { id: "j", state: "failed", error: { code: "JOB_INPUT_INVALID", message: "not the font file the check names", details: { file: `in/fonts/${sha("a")}` } } } as unknown as JobView;
    const plain = fakeChecks();
    const engine: CheckEngine = {
      submit: (_o, spec) => Effect.sync(() => (submitted.push(spec.params as SvgCheckParams), { id: `j${submitted.length}` } as JobView)),
      wait: (ids) =>
        Effect.promise(async () => {
          const p = submitted[Number(String(ids[0]).slice(1)) - 1]!;
          if (p.faces === undefined) return [plain.pass(p, ["Test Sans"])];
          await gate;
          return [refused];
        }),
    };
    // Looks' checks run one at a time (#568): a queue as wide as the looks stands for the other
    // holder of the font's bytes (a paused job's detached hold, #569, or a probe's check).
    const wide: LookCheckQueue = { offer: (task) => task(), detach: () => false, holds: () => false, size: 0, detached: 0 };
    const checks = makeSvgChecks({ serverData: mkdtempSync(join(work, "sd-")), engine: () => engine, looks: wide });
    await checks.ensure(fp1, p1);
    await checks.ensure(fp2, p2);
    const both = Promise.all([checks.ensure(fp1, p1, undefined, sources(faces, "/fonts/stale.ttf")), checks.ensure(fp2, p2, undefined, sources(faces, "/fonts/healthy.ttf"))]);
    while (submitted.filter((p) => p.faces !== undefined).length < 2) await new Promise((r) => setTimeout(r, 5));
    release();
    expect(await both).toEqual([{ kind: "changed", font: true }, { kind: "changed", font: true }]);
    // Neither file was blamed: the healthy one is checked again, not backed off.
    const before = submitted.length;
    expect(await checks.ensure(fp2, p2, undefined, sources(faces, "/fonts/healthy.ttf"))).not.toMatchObject({ kind: "backedOff" });
    expect(submitted.length).toBeGreaterThan(before);
  });

  test("a drifted file backs off only itself: another file of the pass's bytes under the fingerprint is checked", async () => {
    const text = svg('<text font-family="Test Sans">g</text>');
    const [one, two] = [write(text), write(text)];
    // One mtime (fp1 names it): two writes may straddle a clock tick.
    const at = new Date(1_700_000_000_000);
    for (const p of [one, two]) utimesSync(p, at, at);
    const fp = await fingerprintOf(one);
    expect(await fingerprintOf(two)).toBe(fp);
    const stage = async (from: string, to: string) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: fp }));
    const f = fakeChecks(undefined, { stage });
    await f.checks.ensure(fp, one);
    writeFileSync(one, svg('<text font-family="Test Sans">h</text>'));
    expect(await f.checks.ensure(fp, one, undefined, sources(faces))).toEqual({ kind: "changed" });
    expect(await f.checks.ensure(fp, one, undefined, sources(faces))).toEqual({ kind: "backedOff" });
    expect(await f.checks.ensure(fp, two, undefined, sources(faces))).toMatchObject({ kind: "verdict", verdict: { ok: true } });
    expect(f.submitted.at(-1)).toEqual({ fingerprint: fp, blake3: await stagedBlake3(two), faces });
  });
});

describe("a look's svg-checks.json with pinned fonts", () => {
  test("lists each SVG's pass for the faces its project pins, and starts the faced checks it lacks with their font files", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    mkdirSync(inDir, { recursive: true });
    const cache = mkdtempSync(join(work, "fonts-"));
    const fontA = createHash("sha256").update("font a").digest("hex");
    writeFileSync(join(cache, fontA), "font a");
    const asset = (id: string, fingerprint: string) => ({ asset: id, kind: "svg", fingerprint, original: { path: `/p/${id}`, size: 1, mtimeNs: "0" }, proxies: [] });
    writeBoundManifest(inDir, { assets: [asset("a1", "fp-faced"), asset("a2", "fp-wants"), asset("a3", "fp-new")], fonts: { cache, files: [] } });
    writeFileSync(join(inDir, "snapshot.json"), JSON.stringify({ branch: "main", rev: 1, project: { fonts: { pins: { "Test Sans|400|normal": pin("Test Sans", fontA), "Gone|400|normal": pin("Gone", sha("f")) } } } }));
    const faced = [{ sha256: fontA, face: 0 }];
    const resolvedWith: string[][] = [];
    const ensured: unknown[] = [];
    const checks: Pick<SvgChecks, "lookPass" | "ensure"> = {
      lookPass: async (fp, resolve) => {
        const families = ["Test Sans", "Gone", "serif"];
        const wanted = await resolve(families);
        resolvedWith.push(wanted.map((w) => w.path));
        const base = { fingerprint: fp, blake3: sha("9"), raster: { width: 4096, height: 2048 } };
        if (fp === "fp-faced") return { checked: { ...base, faces: faced } };
        if (fp === "fp-wants") return { checked: base, wants: wanted };
        return undefined;
      },
      ensure: async (fp, path, blake3, faces) => (ensured.push([fp, path, blake3, faces]), { kind: "verdict" as const }),
    };
    await writeLookSvgChecks(inDir, checks);
    const file = JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile;
    expect(file.checks.map((c) => [c.fingerprint, c.faces ?? []])).toEqual([
      ["fp-faced", faced],
      ["fp-wants", []],
    ]);
    // The project's pins resolve the families, each face to its bytes (a face with none is left out).
    expect(resolvedWith[0]).toEqual([join(cache, fontA)]);
    expect(ensured).toEqual([
      ["fp-wants", "/p/a2", undefined, [{ sha256: fontA, face: 0, path: join(cache, fontA) }]],
      ["fp-new", "/p/a3", undefined, undefined],
    ]);
  });

  test("a drifted file first and a healthy twin of its fingerprint second: the twin gets the faced check, the SVG listed once", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    const cache = mkdtempSync(join(work, "fonts-"));
    const fontA = createHash("sha256").update("font a").digest("hex");
    writeFileSync(join(cache, fontA), "font a");
    const text = svg('<text font-family="Test Sans">k</text>');
    const [one, two] = [write(text), write(text)];
    const fp = await fingerprintOf(one);
    const stage = async (from: string, to: string) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: fp }));
    // The twin's first faced check finds no worker (no verdict, no back-off), so the next look checks again.
    let facedRuns = 0;
    const unavailable = { id: "j", state: "failed", error: { code: "WORKER_UNAVAILABLE", message: "no media worker" } } as unknown as JobView;
    const f: ReturnType<typeof fakeChecks> = fakeChecks((p) => (p.faces !== undefined && ++facedRuns === 1 ? unavailable : f.pass(p, ["Test Sans"])), { stage });
    await f.checks.ensure(fp, one);
    writeFileSync(one, svg('<text font-family="Test Sans">drifted</text>'));
    const asset = (id: string, path: string) => ({ asset: id, kind: "svg", fingerprint: fp, original: { path, size: 1, mtimeNs: "0" }, proxies: [] });
    writeBoundManifest(inDir, { assets: [asset("a1", one), asset("a3", one), asset("a2", two)], fonts: { cache, files: [] } });
    writeFileSync(join(inDir, "snapshot.json"), JSON.stringify({ branch: "main", rev: 1, project: { fonts: { pins: { "Test Sans|400|normal": pin("Test Sans", fontA) } } } }));
    const faced = { fingerprint: fp, blake3: await stagedBlake3(two), faces: [{ sha256: fontA, face: 0 }] };
    const outcomes: Array<[string, string]> = [];
    const watched: Pick<SvgChecks, "lookPass" | "ensure"> = {
      lookPass: f.checks.lookPass,
      ensure: (...a) => f.checks.ensure(...a).then((o) => (outcomes.push([a[1], o.kind]), o)),
    };
    // Two looks: the drifted file is changed, then backed off (no faced verdict kept yet); each time
    // the twin is reached (a file named twice is tried once).
    for (const [look, first] of [[0, "changed"], [1, "backedOff"]] as const) {
      await writeLookSvgChecks(inDir, watched);
      expect((JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile).checks).toEqual([{ fingerprint: fp, blake3: await stagedBlake3(two), raster: { width: 4096, height: 2048 } }]);
      await expect.poll(() => outcomes.length).toBe(2 * (look + 1));
      expect(outcomes.slice(-2)).toEqual([
        [one, first],
        [two, look === 0 ? "unchecked" : "verdict"],
      ]);
      expect(f.submitted.at(-1)).toEqual(faced);
    }
    expect(f.submitted).toHaveLength(3);
    await writeLookSvgChecks(inDir, watched);
    expect((JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile).checks[0]?.faces).toEqual(faced.faces);
  });

  test("a drifted font file stops the twin search: twins submit only the first file's two attempts, and a later healthy font source is checked", async () => {
    const inDir = mkdtempSync(join(work, "in-"));
    const [stale, healthy] = [mkdtempSync(join(work, "fonts-")), mkdtempSync(join(work, "fonts-"))];
    const fontA = createHash("sha256").update("font a").digest("hex");
    for (const dir of [stale, healthy]) writeFileSync(join(dir, fontA), "font a");
    const text = svg('<text font-family="Test Sans">twins</text>');
    const twins = Array.from({ length: 6 }, () => write(text));
    const fp = await fingerprintOf(twins[0]!);
    const stage = async (from: string, to: string) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: fp }));
    // The stale cache's font is other bytes by the time the worker copies it (replaced after the host hashed it).
    const refused = { id: "j", state: "failed", error: { code: "JOB_INPUT_INVALID", message: "not the font file the check names", details: { file: `in/fonts/${fontA}` } } } as unknown as JobView;
    const f: ReturnType<typeof fakeChecks> = fakeChecks((p) => (p.faces !== undefined && f.checks.font(fontA) === join(stale, fontA) ? refused : f.pass(p, ["Test Sans"])), { stage });
    await f.checks.ensure(fp, twins[0]!);
    expect(f.submitted).toHaveLength(1);
    const asset = (id: string, path: string) => ({ asset: id, kind: "svg", fingerprint: fp, original: { path, size: 1, mtimeNs: "0" }, proxies: [] });
    const manifest = (cache: string) => writeBoundManifest(inDir, { assets: twins.map((p, i) => asset(`a${i}`, p)), fonts: { cache, files: [] } });
    writeFileSync(join(inDir, "snapshot.json"), JSON.stringify({ branch: "main", rev: 1, project: { fonts: { pins: { "Test Sans|400|normal": pin("Test Sans", fontA) } } } }));
    const calls: string[] = [];
    const outcomes: string[] = [];
    const watched: Pick<SvgChecks, "lookPass" | "ensure"> = {
      lookPass: f.checks.lookPass,
      ensure: (...a) => (calls.push(a[1]), f.checks.ensure(...a).then((o) => (outcomes.push(o.kind), o))),
    };
    // A look's twin search ends with its last ensure: any next one starts in the microtasks after it.
    const look = async (ends: number) => {
      await writeLookSvgChecks(inDir, watched);
      await expect.poll(() => outcomes.length).toBe(ends);
      await new Promise((r) => setImmediate(r));
    };
    manifest(stale);
    await look(1);
    expect(outcomes).toEqual(["changed"]);
    // The first file's run and its retry: no twin submits the stale font again.
    expect(f.submitted).toHaveLength(3);
    // The next look with the same font source is backed off at its first file and searches no further.
    await look(2);
    expect(outcomes).toEqual(["changed", "backedOff"]);
    expect(calls).toEqual([twins[0], twins[0]]);
    expect(f.submitted).toHaveLength(3);
    // A healthy source of the same face is not backed off: it is checked, and its pass listed.
    manifest(healthy);
    await look(3);
    expect(outcomes.at(-1)).toBe("verdict");
    expect(f.submitted).toHaveLength(4);
    expect(f.held.at(-1)).toBe(join(healthy, fontA));
    await writeLookSvgChecks(inDir, watched);
    expect((JSON.parse(readFileSync(join(inDir, "svg-checks.json"), "utf8")) as SvgChecksFile).checks[0]?.faces).toEqual([{ sha256: fontA, face: 0 }]);
  });
});

// Through a real test-hooks `fin-workers media`: the kind grants and copies each face's font file
// into `in/fonts/<sha256>`, the worker converts with it and answers it, and the faced pass is what
// the look lists; a font file of other bytes is the worker's `JOB_INPUT_INVALID`, never a verdict:
// `changed`, backed off.
describe.skipIf(testHooks === undefined)("faced checks in a worker", () => {
  test("the faceless pass names the families; the faced check of their pinned face passes and is listed", async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let engine: TestEngine | undefined;
    const checks = makeSvgChecks({ serverData, engine: () => engine?.engine });
    engine = await testEngine({
      serverData,
      keepData: true,
      register: (r) => registerMediaKinds(r, { serverData, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined }, svgChecks: checks }),
    });
    const t = engine;
    const submitted = () => t.events.filter((e) => e.type === "state" && e.job.kind === MEDIA_SVG_CHECK && e.job.state === "succeeded").length;
    const font = testHooks!.testFont("sans");
    const sha256 = createHash("sha256").update(font).digest("hex");
    const cache = join(serverData, "fonts");
    mkdirSync(cache, { recursive: true });
    writeFileSync(join(cache, sha256), font);
    const text = svg('<text x="4" y="24" font-size="20" font-family="TestSans">abc</text>');
    // Two files of one fingerprint (fp1 names the size and mtime too): the same bytes and mtime.
    const [path, twin] = [write(text), write(text)];
    const at = new Date(1_700_000_000_000);
    for (const p of [path, twin]) utimesSync(p, at, at);
    const fp = await fingerprintOf(path);
    expect(await fingerprintOf(twin)).toBe(fp);
    await checks.ensure(fp, path);
    const projectPins = { "TestSans|400|normal": pin("TestSans", sha256) };
    const resolve = (families: ReadonlyArray<string>) => faceSources(facesFor(families, projectPins), { fonts: { cache, files: [] } });
    const before = await checks.lookPass(fp, resolve);
    expect(before?.wants).toEqual([{ sha256, face: 0, path: join(cache, sha256) }]);
    // A face whose file holds other bytes: the worker refuses it, nothing is kept, and that font
    // source is backed off for those faces, whichever file of the fingerprint (#584); a healthy
    // source of the face is still checked.
    const other = join(work, "other.ttf");
    writeFileSync(other, testHooks!.testFont("rtl"));
    expect(await checks.ensure(fp, path, undefined, [{ sha256, face: 0, path: other }])).toEqual({ kind: "changed", font: true });
    expect((await checks.lookPass(fp, resolve))?.wants).toBeDefined();
    expect(await checks.ensure(fp, twin, undefined, [{ sha256, face: 0, path: other }])).toEqual({ kind: "backedOff", font: true });
    const done = await checks.ensure(fp, twin, undefined, before!.wants);
    expect(done).toMatchObject({ kind: "verdict", verdict: { ok: true, result: { faces: [{ sha256, face: 0 }], fonts: ["TestSans"] } } });
    expect(await checks.lookPass(fp, resolve)).toEqual({ checked: { fingerprint: fp, blake3: await stagedBlake3(path), raster: { width: 4096, height: 2048 }, faces: [{ sha256, face: 0 }] } });
    expect(submitted()).toBe(2);
  }, 120_000);
});
