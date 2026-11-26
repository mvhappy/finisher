// Fingerprint reach (owner decision 2026-11-26, Gitea #684; `src/analysis/reach.ts`): `analysis.get`
// by asset answers an artifact it does not already serve to the project only on the server's own
// evidence that the project holds the file (a vetted probe, a library row the caller reaches, or
// the file matching now). A fingerprint the client merely states is a miss: the same
// `ARTIFACT_NOT_FOUND`, and no serve link. `analysis.status` lists only what the project reaches.
// Over fin-node's real cache, a real control store's vetted record, real files, and the library
// lookup over a stub catalogue reader.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { open as openFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal, Scope } from "@finisher/contracts";
import type { Recipe } from "@finisher/core-types";
import { AnalysisCache, analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { analysesOver, type AnalysesService } from "../src/analysis/api.ts";
import { cataloguedIn, fingerprintReach, liveMatchIn } from "../src/analysis/reach.ts";
import { analysisHandlers } from "../src/analysis/rpc.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import type { LibraryService } from "../src/library/service.ts";
import { sampledFingerprintOf } from "../src/media/asset-url.ts";
import { VettedOriginals } from "../src/media/vetted.ts";
import { chainHarness, errorOf } from "./support/chain-harness.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const B = "01bbbbbbbbbbbbbbbbbbbbbbbb";

let tmp: string;
let serverData: string;
let control: ControlStore;
let vetted: VettedOriginals;
const opened: AnalysisCache[] = [];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-analysis-reach-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  for (const p of ["pa", "pb"]) mkdirSync(join(tmp, p, "media"), { recursive: true });
  mkdirSync(join(tmp, "control"));
  control = openControlStore(join(tmp, "control"), { serverId: "sid", checkpoint: false });
  vetted = new VettedOriginals(control.db);
});

afterEach(async () => {
  for (const c of opened.splice(0)) await c.close();
  await control.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** Writes `bytes` at `media/<name>` of project folder `p`; its real `fp2`. */
async function file(p: "pa" | "pb", name: string, bytes: string): Promise<string> {
  const path = join(tmp, p, "media", name);
  writeFileSync(path, bytes);
  const fh = await openFile(path, "r");
  try {
    const st = await fh.stat({ bigint: true });
    return await sampledFingerprintOf(fh, st.size, st.mtimeNs, "fp2");
  } finally {
    await fh.close();
  }
}

const at = (name: string) => ({ root: { kind: "project" }, path: `media/${name}` });
const media = (fingerprint: string, name: string) => ({ kind: "media", fingerprint, location: at(name) });

function recipe(fingerprint: string): Recipe {
  return {
    spec: { analyzer: "transcribe", analyzerVersion: "1.0.0+s1", models: ["a".repeat(64)], params: { language: "en" } },
    input: { fingerprint, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "ffmpeg-7" } },
    runtime: { ort: "1.22.0", provider: "cpu" },
  };
}

const TRANSCRIPT = JSON.stringify({
  language: "en",
  models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" },
  words: [{ text: "Hello", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false }],
  segments: [{ startMs: 0, endMs: 400, words: [0, 1] }],
  silences: [],
});

let jobs = 0;
/** A transcript of `fingerprint` committed for `projects` (none: made at the library stage). */
async function commit(analyses: AnalysesService, fingerprint: string, projects: string[] = []): Promise<string> {
  const r = recipe(fingerprint);
  const outDir = join(tmp, "jobs", `j${++jobs}`);
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, "artifact.json"), TRANSCRIPT);
  const artifact = analysisArtifactRef(r, "transcript");
  const bytes = Buffer.from(TRANSCRIPT);
  await Effect.runPromise(analyses.commit({ outDir, file: "artifact.json", bytes: bytes.length, contentBlake3: blake3Hex(bytes), artifact, recipe: r, durationMs: 5000, projects }));
  return artifact;
}

const LIBRARY_FP = `fp2:${"1".repeat(64)}`;
/** One library whose catalogue holds `LIBRARY_FP` (and a missing row of `GONE_FP`). */
const GONE_FP = `fp2:${"2".repeat(64)}`;
const library = {
  registry: { list: () => [{ id: "01libraryaaaaaaaaaaaaaaaaa", root: "/libraries/one" }] },
  deps: {
    catalogs: {
      reader: {
        lookup: (_lib: string, q: { fingerprints?: string[] }) =>
          Effect.succeed({
            matches: (q.fingerprints ?? [])
              .filter((f) => f === LIBRARY_FP || f === GONE_FP)
              .map((key) => ({ key, display: "x.mov", file: { id: 1, relKey: "x.mov", state: key === GONE_FP ? "missing" : "present", size: 1 } })),
          }),
      },
    },
  },
} as unknown as Pick<LibraryService, "registry" | "deps">;

const agent = (scopes: Scope[]): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes, projects: "*", branches: "*", human: false });
const READER = 1;
const LIBRARIAN = 2;

async function rig(assets: Record<string, Record<string, unknown>>) {
  const c = await AnalysisCache.open(serverData);
  opened.push(c);
  const analyses = analysesOver(c, serverData);
  const roots = { dirOf: (id: string) => (id === A ? join(tmp, "pa") : id === B ? join(tmp, "pb") : undefined) };
  const handlers = analysisHandlers({
    analyses,
    assets: (projectId) => Effect.succeed(Object.fromEntries(Object.entries(assets).filter(([k]) => k.startsWith(projectId === A ? "a" : "b"))) as Record<string, { fingerprint?: unknown }>),
    reach: (ask) => fingerprintReach({ vetted, catalogued: cataloguedIn(library), liveMatch: liveMatchIn(roots) }, ask),
    guard: (_tag, self) => self,
  });
  const projects = { isOpen: () => true, dirOf: roots.dirOf, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([{ id: "main", author: "user" }]) };
  const h = chainHarness({ [READER]: agent(["project.read"]), [LIBRARIAN]: agent(["project.read", "library.read"]) }, { projects } as never, () => handlers as unknown as Record<string, unknown>);
  const get = async (who: number, projectId: string, asset: string) => h.call(who, "analysis.get", { projectId, asset, kind: "transcript" });
  const ready = async (projectId: string, who = READER) => ((await h.call(who, "analysis.status", { projectId })) as unknown as { value: { ready: Array<{ artifact: string }> } }).value.ready.map((r) => r.artifact);
  return { analyses, get, ready, h };
}

const artifactOf = (exit: unknown): string | undefined => (exit as { value?: { artifact?: string } }).value?.artifact;
const served = async (analyses: AnalysesService, ref: string, projectId: string) => (await Effect.runPromise(analyses.get(ref, projectId))) !== undefined;

describe("fingerprint reach", () => {
  test("a fingerprint B forges for A's file is a miss, and writes no serve link", async () => {
    const fa = await file("pa", "a.mov", "A's footage");
    // B's record names A's fingerprint: at a file B does not have, and at a file of other bytes.
    await file("pb", "other.mov", "B's own footage");
    const { analyses, get, ready } = await rig({ a1: media(fa, "a.mov"), b1: media(fa, "nothing.mov"), b2: media(fa, "other.mov"), b9: media(`fp2:${"9".repeat(64)}`, "nothing.mov") });
    const ref = await commit(analyses, fa, [A]);
    expect(artifactOf(await get(READER, A, "a1"))).toBe(ref);
    for (const asset of ["b1", "b2"]) {
      const forged = errorOf(await get(LIBRARIAN, B, asset));
      const miss = errorOf(await get(LIBRARIAN, B, "b9"));
      // The miss's own answer, byte for byte but the asset id.
      expect(JSON.stringify(forged).replaceAll(asset, "b9")).toBe(JSON.stringify(miss));
      expect(forged).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset, kind: "transcript" } });
    }
    expect(await served(analyses, ref, B)).toBe(false);
    expect(await ready(B)).toEqual([]);
    expect(await ready(A)).toEqual([ref]);
  });

  test("a probe this server vetted for B's asset reaches the artifact", async () => {
    const fa = await file("pa", "a.mov", "shared footage");
    const fb = `fp2:${"b".repeat(64)}`;
    const { analyses, get, ready } = await rig({ b1: media(fa, "gone.mov"), b2: media(fb, "gone.mov") });
    const ref = await commit(analyses, fa, [A]);
    expect(await ready(B)).toEqual([]);
    // The probe is the evidence, whatever the file is now.
    vetted.refreshed(B, "b1", { path: join(tmp, "pb", "media", "gone.mov"), fileId: { dev: "1", ino: "2" }, fingerprint: fa, by: "person" });
    expect(await ready(B)).toEqual([ref]);
    expect(artifactOf(await get(READER, B, "b1"))).toBe(ref);
    expect(await served(analyses, ref, B)).toBe(true);
    // A row of another fingerprint (the record moved on unprobed) is no evidence.
    const other = await commit(analyses, fb, [A]);
    vetted.refreshed(B, "b2", { path: "/x", fileId: { dev: "1", ino: "3" }, fingerprint: fa, by: "person" });
    expect(errorOf(await get(READER, B, "b2"))).toMatchObject({ code: "ARTIFACT_NOT_FOUND" });
    expect(await served(analyses, other, B)).toBe(false);
  });

  test("a library file reaches the artifact for a caller who reads the library, and only then", async () => {
    const { analyses, get, ready } = await rig({ b1: media(LIBRARY_FP, "nothing.mov"), b2: media(GONE_FP, "nothing.mov") });
    // Made at the library stage: it serves no project.
    const ref = await commit(analyses, LIBRARY_FP);
    const gone = await commit(analyses, GONE_FP);
    expect(errorOf(await get(READER, B, "b1"))).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: "b1" } });
    expect(await served(analyses, ref, B)).toBe(false);
    expect(await ready(B)).toEqual([]);
    expect(await ready(B, LIBRARIAN)).toEqual([ref]);
    expect(artifactOf(await get(LIBRARIAN, B, "b1"))).toBe(ref);
    expect(await served(analyses, ref, B)).toBe(true);
    // A row the catalogue marks missing is no evidence.
    expect(errorOf(await get(LIBRARIAN, B, "b2"))).toMatchObject({ code: "ARTIFACT_NOT_FOUND" });
    expect(await served(analyses, gone, B)).toBe(false);
  });

  test("the live check: B's own copy of the file reaches it; a file changed since it was fingerprinted does not", async () => {
    const fa = await file("pa", "a.mov", "the same footage");
    expect(await file("pb", "copy.mov", "the same footage")).toBe(fa);
    const fc = await file("pb", "changed.mov", "footage before the edit");
    const { analyses, get, ready } = await rig({ b1: media(fa, "copy.mov"), b2: media(fc, "changed.mov") });
    const ref = await commit(analyses, fa, [A]);
    const old = await commit(analyses, fc, [A]);
    // The status reads no file: a copy shows once a get has served it.
    expect(await ready(B)).toEqual([]);
    expect(artifactOf(await get(READER, B, "b1"))).toBe(ref);
    expect(await ready(B)).toEqual([ref]);
    await file("pb", "changed.mov", "footage after the edit!");
    expect(errorOf(await get(READER, B, "b2"))).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: "b2" } });
    expect(await served(analyses, old, B)).toBe(false);
  });

  test("the live check counts only a file inside the root its location names", async () => {
    const fa = await file("pa", "a.mov", "A's original");
    // A link in B's folder to A's original; and locations the live check never reads.
    symlinkSync(join(tmp, "pa", "media", "a.mov"), join(tmp, "pb", "media", "link.mov"));
    const libraryAt = { root: { kind: "library", id: "01libraryaaaaaaaaaaaaaaaaa" }, path: "a.mov" };
    const legacy = { root: { kind: "legacy" }, path: join(tmp, "pa", "media", "a.mov") };
    const { analyses, get } = await rig({
      b1: media(fa, "link.mov"),
      b2: { kind: "media", fingerprint: fa, location: libraryAt },
      b3: { kind: "media", fingerprint: fa, location: legacy },
      b4: { kind: "media", fingerprint: fa, location: { root: { kind: "project" }, path: "../pa/media/a.mov" } },
    });
    const ref = await commit(analyses, fa, [A]);
    for (const asset of ["b1", "b2", "b3", "b4"]) expect(errorOf(await get(LIBRARIAN, B, asset)), asset).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset } });
    expect(await served(analyses, ref, B)).toBe(false);
  });

  test("an artifact already serving the project stays readable without evidence", async () => {
    const fa = `fp2:${"a".repeat(64)}`;
    const { analyses, get, ready, h } = await rig({ b1: media(fa, "nothing.mov") });
    const ref = await commit(analyses, fa, [B]);
    expect(artifactOf(await get(READER, B, "b1"))).toBe(ref);
    expect(artifactOf(await h.call(READER, "analysis.get", { projectId: B, ref }))).toBe(ref);
    expect(await ready(B)).toEqual([ref]);
    // A newer one made elsewhere is not reached: the served one answers.
    await new Promise((r) => setTimeout(r, 5));
    const r = recipe(fa);
    const newer = analysisArtifactRef({ ...r, spec: { ...r.spec, params: { language: "de" } } }, "transcript");
    const outDir = join(tmp, "jobs", "newer");
    mkdirSync(outDir, { recursive: true });
    writeFileSync(join(outDir, "artifact.json"), TRANSCRIPT);
    const bytes = Buffer.from(TRANSCRIPT);
    const spec = { ...r.spec, params: { language: "de" } };
    await Effect.runPromise(analyses.commit({ outDir, file: "artifact.json", bytes: bytes.length, contentBlake3: blake3Hex(bytes), artifact: newer, recipe: { ...r, spec }, durationMs: 5000, projects: [A] }));
    expect(artifactOf(await get(READER, B, "b1"))).toBe(ref);
    expect(await served(analyses, newer, B)).toBe(false);
  });
});
