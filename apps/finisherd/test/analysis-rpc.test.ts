// The analysis RPCs' read half (plan 8C Task 17, 17-read): `analysis.get` by asset or by ref,
// paged at word boundaries and pinned to the content hash; `analysis.marks` windowed and capped
// (fin-core's `marks`); `analysis.status`'s ready half; their scopes and reach. The cache is
// fin-node's, seeded through the checked commit (`analysesOver(cache).commit`) or, for an
// artifact a commit would refuse, through the adoption at open.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AnalysisMarksPayload, AnalysisGetPayload, type FinError, type Principal, ruleOf, type Scope } from "@finisher/contracts";
import type { Recipe } from "@finisher/core-types";
import { AnalysisCache, analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { Effect, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { analysesOver, type AnalysesService } from "../src/analysis/api.ts";
import { analysisHandlers } from "../src/analysis/rpc.ts";
import { LOCAL } from "../src/principal.ts";
import { chainHarness, codeOf, errorOf } from "./support/chain-harness.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const B = "01bbbbbbbbbbbbbbbbbbbbbbbb";
const SHA = "a".repeat(64);

let tmp: string;
let serverData: string;
const opened: AnalysisCache[] = [];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-analysis-rpc-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  for (const c of opened.splice(0)) await c.close();
  rmSync(tmp, { recursive: true, force: true });
});

const open = async (): Promise<AnalysesService> => {
  const c = await AnalysisCache.open(serverData);
  opened.push(c);
  return analysesOver(c, serverData);
};

function recipe(fingerprint: string, n = 1): Recipe {
  return {
    spec: { analyzer: "transcribe", analyzerVersion: "1.0.0+s1", models: [SHA], params: { language: "en", n } },
    input: { fingerprint, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "ffmpeg-7" } },
    runtime: { ort: "1.22.0", provider: "cpu" },
  };
}

interface Word {
  text: string;
  startMs: number;
  endMs: number;
  conf: number;
  timing: string;
  filler: boolean;
}
interface Transcript {
  language: string;
  models: { asr: string; aligner: string; corrector: string };
  words: Word[];
  segments: Array<{ startMs: number; endMs: number; words: [number, number] }>;
  silences: Array<{ startMs: number; endMs: number }>;
}

/** `n` words 100 ms apart (every 7th a filler), a segment per 10 words, a silence after every 5th. */
function transcript(n: number, text = (i: number) => `word${i}`): Transcript {
  const words: Word[] = [];
  const silences: Transcript["silences"] = [];
  const segments: Transcript["segments"] = [];
  for (let i = 0; i < n; i++) {
    words.push({ text: text(i), startMs: i * 100, endMs: i * 100 + 80, conf: 0.9, timing: "aligned", filler: i % 7 === 3 });
    if (i % 5 === 4) silences.push({ startMs: i * 100 + 80, endMs: i * 100 + 100 });
  }
  for (let first = 0; first < n; first += 10) {
    const end = Math.min(first + 10, n);
    segments.push({ startMs: first * 100, endMs: (end - 1) * 100 + 80, words: [first, end] });
  }
  return { language: "en", models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" }, words, segments, silences };
}

const durationOf = (t: Transcript) => [...t.words, ...t.silences].reduce((m, x) => Math.max(m, x.endMs), t.words.length * 100) + 1000;

let jobs = 0;
/** Commits `t` for `fingerprint` through the checked commit; its ref. */
async function commit(analyses: AnalysesService, fingerprint: string, t: Transcript, n = 1, projects: string[] = []): Promise<string> {
  const r = recipe(fingerprint, n);
  const text = JSON.stringify(t);
  const outDir = join(tmp, "jobs", `j${++jobs}`, "out");
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, "artifact.json"), text);
  const artifact = analysisArtifactRef(r, "transcript");
  await Effect.runPromise(
    analyses.commit({ outDir, file: "artifact.json", bytes: Buffer.byteLength(text), contentBlake3: blake3Hex(Buffer.from(text)), artifact, recipe: r, durationMs: durationOf(t), projects }),
  );
  return artifact;
}

/** The pair a host commit leaves (`<hex16>.json` + `<hex16>.meta.json`), written by hand: the adoption at open reads it. */
function seedPair(fingerprint: string, text: string, durationMs: number): string {
  const r = recipe(fingerprint, 7);
  const artifact = analysisArtifactRef(r, "transcript");
  const dir = join(serverData, "cache", "analysis", "transcript");
  mkdirSync(dir, { recursive: true });
  const hex = artifact.slice("ar:transcript:".length);
  writeFileSync(join(dir, `${hex}.json`), text);
  const meta = { artifact, recipe: r, bytes: Buffer.byteLength(text), contentBlake3: blake3Hex(Buffer.from(text)), durationMs, createdAt: Date.now() };
  writeFileSync(join(dir, `${hex}.meta.json`), JSON.stringify(meta));
  return artifact;
}

/** Project A's assets: a1 analysed (fp1), a2 not (fp2), a3 without a fingerprint; B has b1 of fp1. */
const ASSETS: Record<string, Record<string, unknown>> = {
  [A]: { a1: { kind: "media", fingerprint: "fp1" }, a2: { kind: "media", fingerprint: "fp2" }, a3: { kind: "media" } },
  [B]: { b1: { kind: "media", fingerprint: "fp1" } },
};

const projects = {
  isOpen: () => true,
  dirOf: (id: string) => (id === A ? "/pa" : id === B ? "/pb" : undefined),
  resolveBranch: () => Effect.succeed("main"),
  branches: () => Effect.succeed([{ id: "main", author: "user" }]),
};

const agent = (scopes: Scope[], reach: string[] | "*" = "*"): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes, projects: reach, branches: "*", human: false });

function rpc(analyses: AnalysesService, principals: Record<number, Principal> = { 1: LOCAL }) {
  const handlers = analysisHandlers({
    analyses,
    assets: (projectId) => Effect.succeed((ASSETS[projectId] ?? {}) as Record<string, { readonly fingerprint?: unknown }>),
    // Every asset here holds its file (the evidence itself is `analysis-rpc-reach.test.ts`'s).
    reach: (ask) => Effect.succeed(new Set(ask.assets.map((a) => a.fingerprint))),
    guard: (_tag, self) => self,
  });
  return chainHarness(principals, { projects } as never, () => handlers as unknown as Record<string, unknown>);
}

const valueOf = <A>(exit: Awaited<ReturnType<ReturnType<typeof rpc>["call"]>>): A => {
  const e = errorOf(exit);
  if (e !== undefined) throw new Error(`expected success, got ${JSON.stringify(e)}`);
  return (exit as { value: A }).value;
};

interface Page {
  artifact: string;
  kind: string;
  fingerprint: string;
  contentBlake3: string;
  analyzer: string;
  wordCount: number;
  cursor: number;
  nextCursor: number | null;
  firstWord: number;
  firstSegment: number;
  firstSilence: number;
  transcript: Transcript;
}

/** Every page of `ref` at `maxBytes`, each checked against the bound and pinned to the first page's hash. */
async function readAll(h: ReturnType<typeof rpc>, ref: string, maxBytes: number): Promise<Page[]> {
  const pages: Page[] = [];
  let cursor: number | null = 0;
  let pinned: string | undefined;
  while (cursor !== null) {
    const p: Page = valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, ref, cursor, maxBytes, ...(pinned === undefined ? {} : { expect: pinned }) }));
    expect(Buffer.byteLength(JSON.stringify(p))).toBeLessThanOrEqual(maxBytes);
    expect(p.cursor).toBe(cursor);
    expect(p.transcript.words.length + p.transcript.segments.length + p.transcript.silences.length).toBeGreaterThanOrEqual(1);
    pinned ??= p.contentBlake3;
    expect(p.contentBlake3).toBe(pinned);
    pages.push(p);
    cursor = p.nextCursor;
    expect(pages.length).toBeLessThan(10_000);
  }
  return pages;
}

const joined = (pages: Page[]) => ({
  words: pages.flatMap((p) => p.transcript.words),
  segments: pages.flatMap((p) => p.transcript.segments),
  silences: pages.flatMap((p) => p.transcript.silences),
});

describe("analysis.get", () => {
  test("get_by_asset_and_kind", async () => {
    const analyses = await open();
    const t = transcript(20);
    const ref = await commit(analyses, "fp1", t);
    const h = rpc(analyses);
    // Committed for no project: an asset of the project reaches it by its fingerprint, and then it serves the project.
    const page = valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, asset: "a1", kind: "transcript" }));
    expect(page).toMatchObject({ artifact: ref, kind: "transcript", fingerprint: "fp1", analyzer: "transcribe", wordCount: 20, cursor: 0, nextCursor: null });
    expect(page.transcript).toEqual(t);
    expect(await Effect.runPromise(analyses.get(ref, A))).toMatchObject({ artifact: ref });
    // By ref: only where it serves the project.
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, ref })).artifact).toBe(ref);
    expect(errorOf(await h.call(1, "analysis.get", { projectId: B, ref }))).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { artifact: ref } });
    // The newest artifact of the kind for the fingerprint answers.
    await new Promise((r) => setTimeout(r, 5));
    const newer = await commit(analyses, "fp1", transcript(3), 2);
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: B, asset: "b1", kind: "transcript" })).artifact).toBe(newer);
    // Nothing cached for the asset, no fingerprint, no such asset.
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, asset: "a2", kind: "transcript" }))).toMatchObject({
      code: "ARTIFACT_NOT_FOUND",
      details: { asset: "a2", kind: "transcript" },
      fix: expect.any(String),
    });
    expect(codeOf(await h.call(1, "analysis.get", { projectId: A, asset: "a3", kind: "transcript" }))).toBe("ARTIFACT_NOT_FOUND");
    expect(codeOf(await h.call(1, "analysis.get", { projectId: A, asset: "zz", kind: "transcript" }))).toBe("ASSET_NOT_FOUND");
    // A ref or an asset with its kind, never both or neither.
    for (const bad of [{ projectId: A }, { projectId: A, asset: "a1" }, { projectId: A, ref, asset: "a1", kind: "transcript" }]) {
      expect(errorOf(await h.call(1, "analysis.get", bad)), JSON.stringify(bad)).toMatchObject({ code: "INVALID_REQUEST" });
    }
    expect(codeOf(await h.call(1, "analysis.get", { projectId: A, asset: "a1", kind: "nonsense" }))).toBe("INVALID_REQUEST");
  });

  test("get_pages_whole_artifact_for_builders", async () => {
    const analyses = await open();
    // Long words, so 3000 of them pass several 64 KiB pages.
    const t = transcript(3000, (i) => `${"x".repeat(40)}${i}`);
    const ref = await commit(analyses, "fp1", t, 1, [A]);
    const h = rpc(analyses);
    const pages = await readAll(h, ref, 64 * 1024);
    const expect_ = pages[0]!.contentBlake3;
    expect(pages.length).toBeGreaterThan(3);
    // Reassembled, the pages are the artifact; each says where its items start.
    expect(joined(pages)).toEqual({ words: t.words, segments: t.segments, silences: t.silences });
    let at = { words: 0, segments: 0, silences: 0 };
    for (const p of pages) {
      expect({ words: p.firstWord, segments: p.firstSegment, silences: p.firstSilence }).toEqual(at);
      expect(p.transcript.language).toBe("en");
      at = { words: at.words + p.transcript.words.length, segments: at.segments + p.transcript.segments.length, silences: at.silences + p.transcript.silences.length };
    }
    // The whole artifact by default (it fits 768,000 bytes); a hash other than the first page's is stale.
    const whole = transcript(30);
    const small = await commit(analyses, "fp9", whole, 1, [A]);
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, ref: small })).transcript.words).toHaveLength(30);
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, ref, cursor: 1, expect: "0".repeat(64) }))).toMatchObject({
      code: "ARTIFACT_STALE",
      details: { artifact: ref, reason: "content", expected: "0".repeat(64), actual: expect_ },
    });
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, ref, cursor: 1_000_000 }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "cursor" } });
    // The contract bounds the page size.
    const decode = Schema.decodeUnknownSync(AnalysisGetPayload);
    expect(() => decode({ projectId: A, ref, maxBytes: 1000 })).toThrow();
    expect(() => decode({ projectId: A, ref, maxBytes: 768_001 })).toThrow();
    expect(decode({ projectId: A, ref, maxBytes: 65_536, cursor: 2 })).toMatchObject({ maxBytes: 65_536 });
  });

  test("pages stay within maxBytes however many silences a gap holds (review 1)", async () => {
    const analyses = await open();
    const h = rpc(analyses);
    const silences = (n: number, from: number) => Array.from({ length: n }, (_, i) => ({ startMs: from + 2 * i, endMs: from + 2 * i + 1 }));
    // No words at all: the silences alone, over several pages.
    const none: Transcript = { ...transcript(0), silences: silences(30_000, 0) };
    const empty = await commit(analyses, "fpz", { ...none }, 1, [A]);
    const a = await readAll(h, empty, 64 * 1024);
    expect(a.length).toBeGreaterThan(1);
    expect(joined(a)).toEqual({ words: [], segments: [], silences: none.silences });
    // Two words with 30,000 silences between them.
    const gap: Transcript = {
      ...transcript(0),
      words: [
        { text: "before", startMs: 0, endMs: 10, conf: 0.9, timing: "aligned", filler: false },
        { text: "after", startMs: 70_000, endMs: 70_010, conf: 0.9, timing: "aligned", filler: false },
      ],
      segments: [{ startMs: 0, endMs: 70_010, words: [0, 2] }],
      silences: silences(30_000, 20),
    };
    const ref = await commit(analyses, "fpg", gap, 1, [A]);
    const b = await readAll(h, ref, 64 * 1024);
    expect(b.length).toBeGreaterThan(1);
    expect(joined(b)).toEqual({ words: gap.words, segments: gap.segments, silences: gap.silences });
  });

  test("a cached file whose bytes changed is refused, even after another was read (review 2)", async () => {
    const analyses = await open();
    const h = rpc(analyses);
    const one = await commit(analyses, "fp1", transcript(4), 1, [A]);
    const two = await commit(analyses, "fp2", transcript(5), 1, [A]);
    const file = analyses.cache!.fileOf(two)!;
    writeFileSync(file, readFileSync(file, "utf8").replace("word1", "wordX"));
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, ref: one }))).toBeUndefined();
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, ref: two }))).toMatchObject({
      code: "ANALYSIS_FAILED",
      details: { stage: "read", rule: "contentBlake3", artifact: two },
    });
    // maxBytes is checked before the file is read (review 8).
    expect(errorOf(await h.call(1, "analysis.get", { projectId: A, ref: two, maxBytes: 10 }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "maxBytes" } });
  });

  test("a ref committed again with other content is read again (review 7)", async () => {
    const analyses = await open();
    const h = rpc(analyses);
    const ref = await commit(analyses, "fp1", transcript(4), 1, [A]);
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, ref })).transcript.words).toHaveLength(4);
    expect((await Effect.runPromise(analyses.gc(0))).evicted).toBe(1);
    expect(await commit(analyses, "fp1", transcript(6), 1, [A])).toBe(ref);
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, ref })).transcript.words).toHaveLength(6);
  });

  test("the binding's argument errors are INVALID_REQUEST, never INTERNAL (review 5)", async () => {
    const analyses = await open();
    const ref = await commit(analyses, "fp1", transcript(4), 1, [A]);
    const cache = analyses.cache!;
    for (const cursor of [-1, 1.5, Number.NaN]) {
      await expect(cache.transcriptPage(ref, cursor, 65_536), String(cursor)).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { field: "cursor" } });
    }
    for (const max of [0, 2001, 1.5, -1]) {
      await expect(cache.transcriptMarks(ref, "words", 0, 1, max), String(max)).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { field: "maxMarks" } });
    }
    await expect(cache.transcriptMarks(ref, "words", -1, 1, 1)).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { field: "fromMs" } });
    await expect(cache.gc(-1)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    await expect(cache.setCap(Number.NaN)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("transcript_validate_refuses_control_and_bidi", async () => {
    // An adopted artifact is not content-validated at open: the read validates it, so raw data never carries them.
    const bidi = transcript(3, (i) => (i === 1 ? "evil‮word" : `w${i}`));
    seedPair("fp1", JSON.stringify(bidi), durationOf(bidi));
    const control = transcript(3, (i) => (i === 2 ? "bell\u0007" : `w${i}`));
    seedPair("fp2", JSON.stringify(control), durationOf(control));
    const analyses = await open();
    expect(analyses.cache?.openReport().adopted).toBe(2);
    const h = rpc(analyses);
    for (const [asset, at] of [["a1", "/words/1"], ["a2", "/words/2"]] as const) {
      const e = errorOf(await h.call(1, "analysis.get", { projectId: A, asset, kind: "transcript" }));
      expect(e, asset).toMatchObject({ code: "ANALYSIS_FAILED", details: { stage: "read", rule: "wordCharacter", at } });
      expect(JSON.stringify(e)).not.toMatch(/‮|\u0007|\\u202e|\\u0007/i);
    }
  });
});

describe("analysis.marks", () => {
  test("marks_windowed_and_capped", async () => {
    const analyses = await open();
    const t = transcript(100);
    const ref = await commit(analyses, "fp1", t, 1, [A]);
    const h = rpc(analyses);
    const marks = (p: Record<string, unknown>) => h.call(1, "analysis.marks", { projectId: A, ref, fromMs: 1000, toMs: 2000, maxMarks: 2000, set: "words", ...p });
    // Words 10..19 are in [1000, 2000).
    const all = valueOf<{ artifact: string; total: number; every: number; marks: Array<{ index: number; text?: string }> }>(await marks({}));
    expect(all).toMatchObject({ artifact: ref, set: "words", total: 10, every: 1 });
    expect(all.marks.map((m) => m.index)).toEqual([10, 11, 12, 13, 14, 15, 16, 17, 18, 19]);
    expect(all.marks[0]!.text).toBe("word10");
    // Capped: every k-th, k = ⌈10 / 4⌉ = 3, the first and the last kept.
    const capped = valueOf<{ every: number; marks: Array<{ index: number }> }>(await marks({ maxMarks: 4 }));
    expect(capped.every).toBe(3);
    expect(capped.marks.map((m) => m.index)).toEqual([10, 13, 16, 19]);
    expect(valueOf<{ marks: Array<{ index: number }> }>(await marks({ set: "fillers" })).marks.map((m) => m.index)).toEqual([10, 17]);
    expect(valueOf<{ total: number }>(await marks({ set: "silences" })).total).toBe(2);
    expect(valueOf<{ total: number }>(await marks({ set: "segments", fromMs: 0, toMs: 10_000 })).total).toBe(10);
    expect(errorOf(await marks({ set: "beats" }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "set", reason: "reserved" } });
    expect(codeOf(await marks({ set: "nope" }))).toBe("INVALID_REQUEST");
    // Only where the artifact serves the project.
    expect(codeOf(await h.call(1, "analysis.marks", { projectId: B, ref, set: "words", fromMs: 0, toMs: 1, maxMarks: 1 }))).toBe("ARTIFACT_NOT_FOUND");
    // A window's edges (review 9): a zero-length word on `fromMs` is in; a word ending 1 ms after it is too.
    const edge: Transcript = {
      ...transcript(0),
      words: [
        { text: "a", startMs: 0, endMs: 1000, conf: 0.9, timing: "aligned", filler: false },
        { text: "b", startMs: 1000, endMs: 1000, conf: 0.9, timing: "aligned", filler: false },
        { text: "c", startMs: 1000, endMs: 1500, conf: 0.9, timing: "aligned", filler: false },
      ],
      segments: [{ startMs: 0, endMs: 1500, words: [0, 3] }],
    };
    const e = await commit(analyses, "fpe", edge, 1, [A]);
    const at = async (fromMs: number) => valueOf<{ marks: Array<{ index: number }> }>(await h.call(1, "analysis.marks", { projectId: A, ref: e, set: "words", fromMs, toMs: 2000, maxMarks: 10 })).marks.map((m) => m.index);
    expect(await at(1000)).toEqual([1, 2]);
    expect(await at(1499)).toEqual([2]);
    expect(await at(1500)).toEqual([]);
    const decode = Schema.decodeUnknownSync(AnalysisMarksPayload);
    expect(() => decode({ projectId: A, ref, set: "words", fromMs: 0, toMs: 1, maxMarks: 2001 })).toThrow();
    expect(() => decode({ projectId: A, ref, set: "words", fromMs: 0, toMs: 1, maxMarks: 0 })).toThrow();
    expect(() => decode({ projectId: A, ref, set: "words", fromMs: -1, toMs: 1, maxMarks: 1 })).toThrow();
  });
});

describe("analysis.status", () => {
  test("status_lists_making_and_ready (the ready half)", async () => {
    const analyses = await open();
    const ref = await commit(analyses, "fp1", transcript(5));
    const h = rpc(analyses);
    const status = valueOf<{ ready: Array<Record<string, unknown>>; making: unknown[] }>(await h.call(1, "analysis.status", { projectId: A }));
    expect(status.making).toEqual([]);
    expect(status.ready).toEqual([expect.objectContaining({ artifact: ref, kind: "transcript", fingerprint: "fp1", assets: ["a1"], bytes: expect.any(Number) })]);
    // Status reads: it neither serves the project nor touches the entry.
    expect(await Effect.runPromise(analyses.get(ref, A))).toBeUndefined();
    expect(valueOf<{ ready: unknown[] }>(await h.call(1, "analysis.status", { projectId: B })).ready).toHaveLength(1);
    // Only the newest artifact of a fingerprint's kind, plus what serves the project (review 4);
    // an artifact of another fingerprint served to B never shows in A's (review 3).
    await new Promise((r) => setTimeout(r, 5));
    const newer = await commit(analyses, "fp1", transcript(6), 2);
    const elsewhere = await commit(analyses, "fpb", transcript(2), 1, [B]);
    const listed = valueOf<{ ready: Array<{ artifact: string; served: boolean }> }>(await h.call(1, "analysis.status", { projectId: A })).ready;
    expect(listed.map((r) => r.artifact)).toEqual([newer]);
    expect(listed[0]!.served).toBe(false);
    const ofB = valueOf<{ ready: Array<{ artifact: string; served: boolean }> }>(await h.call(1, "analysis.status", { projectId: B })).ready;
    expect(ofB.map((r) => [r.artifact, r.served]).sort()).toEqual([[newer, false], [elsewhere, true]].sort());
    // Every listed entry is gettable: a served one by ref, the others by their asset.
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: B, ref: elsewhere })).artifact).toBe(elsewhere);
    expect(valueOf<Page>(await h.call(1, "analysis.get", { projectId: A, asset: "a1", kind: "transcript" })).artifact).toBe(newer);
    // Without a project: the cache's totals.
    expect(valueOf<{ cache: { artifacts: number } }>(await h.call(1, "analysis.status", {})).cache.artifacts).toBe(3);
  });
});

describe("scopes", () => {
  test("scopes_and_reach", async () => {
    expect(ruleOf("analysis.get").scopes).toEqual(["project.read"]);
    expect(ruleOf("analysis.marks").scopes).toEqual(["project.read"]);
    expect(ruleOf("analysis.status").scopes).toEqual(["project.read"]);
    const analyses = await open();
    const ref = await commit(analyses, "fp1", transcript(5), 1, [A]);
    const h = rpc(analyses, { 1: agent(["project.read"], [A]), 2: agent(["server.read"]), 3: agent(["project.read"], [B]), 4: agent(["project.read", "library.read"]) });
    const get = { projectId: A, ref };
    expect(errorOf(await h.call(1, "analysis.get", get))).toBeUndefined();
    expect(codeOf(await h.call(2, "analysis.get", get))).toBe("SCOPE_DENIED");
    // Outside the project: the same answer as an unknown project.
    expect(codeOf(await h.call(3, "analysis.get", get))).toBe("PROJECT_NOT_FOUND");
    expect(codeOf(await h.call(3, "analysis.marks", { ...get, set: "words", fromMs: 0, toMs: 1, maxMarks: 1 }))).toBe("PROJECT_NOT_FOUND");
    expect(codeOf(await h.call(3, "analysis.status", { projectId: A }))).toBe("PROJECT_NOT_FOUND");
    // The server-wide status: library.read, and every project in reach.
    expect(codeOf(await h.call(1, "analysis.status", {}))).toBe("SCOPE_DENIED");
    expect(errorOf(await h.call(4, "analysis.status", {}))).toBeUndefined();
  });
});

describe("without a cache", () => {
  test("a server whose cache did not open answers CACHE_IO", async () => {
    const failure = { code: "CACHE_IO", message: "closed", details: { reason: "io", cache: "analysis" } } as unknown as FinError;
    const unavailable = { get: () => Effect.fail(failure), find: () => Effect.fail(failure), status: () => Effect.fail(failure) } as unknown as AnalysesService;
    expect(codeOf(await rpc(unavailable).call(1, "analysis.get", { projectId: A, asset: "a1", kind: "transcript" }))).toBe("CACHE_IO");
  });
});
