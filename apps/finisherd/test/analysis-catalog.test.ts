// The `transcripts` catalog extension (plan 8C Task 18, Decision 21; 5D Decision 24's module
// rule): a module loaded by URL in both catalog threads, its migration run by the indexer, its
// ops in the indexer and its `match` query in the reader. Over the real catalog threads.
import { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, expect, test } from "vitest";
import { SPANS_PER_OP, TRANSCRIPTS_EXTENSION, TRANSCRIPTS_MODULE, type TranscriptMatch, transcriptSpans } from "../src/analysis/catalog-ext.ts";
import { dropTranscripts, recoverTranscripts, writeTranscript } from "../src/analysis/catalog-write.ts";
import { Effect } from "effect";
import { CatalogExtensionRegistry } from "../src/library/catalog/extensions.ts";
import { catalogPath } from "../src/library/catalog/open.ts";
import { type Scratch, failCode, newLib, run, scratch, stopAll, threads } from "./library/support/catalog.ts";

let s: Scratch;
beforeEach(() => {
  s = scratch();
});
afterEach(async () => {
  await stopAll();
  s.cleanup();
});

const withTranscripts = (): CatalogExtensionRegistry => {
  const r = new CatalogExtensionRegistry();
  r.register({ name: TRANSCRIPTS_EXTENSION, module: TRANSCRIPTS_MODULE });
  return r;
};

const peek = <A>(path: string, f: (db: DatabaseSync) => A): A => {
  const db = new DatabaseSync(path, { readOnly: true });
  try {
    return f(db);
  } finally {
    db.close();
  }
};

const word = (text: string, i: number) => ({ text, startMs: i * 500, endMs: i * 500 + 400, conf: 0.9, timing: "aligned", filler: false });

/** A transcript of two segments: "the quick brown fox" and "jumps over the lazy dog". */
const TRANSCRIPT = {
  language: "en",
  words: ["the", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog"].map(word),
  segments: [
    { startMs: 0, endMs: 1900, words: [0, 4] },
    { startMs: 2000, endMs: 4400, words: [4, 9] },
  ],
};

const upsert = (fileId: number, artifact: string, t = TRANSCRIPT) => ({ fileId, artifact, language: t.language, spans: transcriptSpans(t) });

test("catalog_ext_migrates_in_both_threads", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  // The indexer ran the chain; the reader imported the module too (its query answers).
  expect(await run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query: "fox", limit: 10 }))).toEqual([]);
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(1, "ar:transcript:0000000000000001")));
  const hits = (await run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query: "fox", limit: 10 }))) as TranscriptMatch[];
  expect(hits.map((h) => h.fileId)).toEqual([1]);
  // A query cannot write (the reader's connection is read-only).
  expect(await failCode(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(2, "ar:transcript:0000000000000002")))).toBe("CATALOG_OP_UNKNOWN");
  await c.shutdown();
  const path = catalogPath(s.serverData, lib);
  expect(peek(path, (db) => db.prepare("SELECT chain, n FROM migrations WHERE chain = ? ORDER BY n").all(TRANSCRIPTS_EXTENSION))).toEqual([
    { chain: TRANSCRIPTS_EXTENSION, n: 1 },
    { chain: TRANSCRIPTS_EXTENSION, n: 2 },
  ]);
  const meta = peek(path, (db) => Object.fromEntries((db.prepare("SELECT key, value FROM meta").all() as Array<{ key: string; value: string }>).map((r) => [r.key, r.value])));
  expect(meta).toMatchObject({ "formatVersion.transcripts": "2", "minReaderVersion.transcripts": "1" });
  // Contentless: the text itself is not stored, only its index.
  const tables = peek(path, (db) => (db.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all() as Array<{ name: string }>).map((r) => r.name));
  expect(tables).toContain("transcript_spans");
  expect(tables).not.toContain("transcript_text_content");
});

test("catalog_upsert_and_match", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(7, "ar:transcript:00000000000000a7")));
  const other = { language: "de", words: ["der", "schnelle", "Fuchs"].map(word), segments: [{ startMs: 0, endMs: 1400, words: [0, 3] }] };
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(8, "ar:transcript:00000000000000a8", other)));
  const match = (query: string, limit = 10) => run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query, limit })) as Promise<TranscriptMatch[]>;
  // Word offsets: the matching segment's words, `[a, b)` in the transcript's word array.
  const lazy = await match("lazy dog");
  expect(lazy).toEqual([{ fileId: 7, artifact: "ar:transcript:00000000000000a7", language: "en", words: [4, 9], score: expect.any(Number) }]);
  expect(await match("quick")).toEqual([expect.objectContaining({ fileId: 7, words: [0, 4] })]);
  // Both segments hold "the": ranked, best first, `limit` honoured.
  const the = await match("the");
  expect(the.map((h) => h.words)).toHaveLength(2);
  expect(the[0]!.score).toBeLessThanOrEqual(the[1]!.score);
  expect(await match("the", 1)).toHaveLength(1);
  // Case and diacritics folded (unicode61).
  expect(await match("fuchs")).toEqual([expect.objectContaining({ fileId: 8, language: "de", words: [0, 3] })]);
  // Upsert replaces a file's rows: a new artifact for file 7 drops the old one's.
  const again = { language: "en", words: ["hello", "world"].map(word), segments: [{ startMs: 0, endMs: 900, words: [0, 2] }] };
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(7, "ar:transcript:00000000000000b7", again)));
  expect(await match("lazy")).toEqual([]);
  expect(await match("hello")).toEqual([expect.objectContaining({ fileId: 7, artifact: "ar:transcript:00000000000000b7", words: [0, 2] })]);
  // A query is FTS5 syntax over words only: a malformed one is refused, not a crash.
  expect(await failCode(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query: "\"unclosed", limit: 5 }))).toBe("CATALOG_OP_FAILED");
  // Bad args are refused.
  expect(await failCode(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query: "x", limit: 0 }))).toBe("CATALOG_OP_FAILED");
  expect(await failCode(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", { fileId: "7" }))).toBe("CATALOG_OP_FAILED");
});

test("transcript spans: segments, else windows of words", () => {
  expect(transcriptSpans(TRANSCRIPT)).toEqual([
    { words: [0, 4], text: "the quick brown fox" },
    { words: [4, 9], text: "jumps over the lazy dog" },
  ]);
  const bare = { language: "en", words: Array.from({ length: 70 }, (_, i) => word(`w${i}`, i)), segments: [] };
  expect(transcriptSpans(bare).map((s) => s.words)).toEqual([
    [0, 32],
    [32, 64],
    [64, 70],
  ]);
  expect(transcriptSpans({ language: "en", words: [], segments: [] })).toEqual([]);
});

test("catalog_remove_on_file_gone (the op)", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(1, "ar:transcript:0000000000000001")));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(2, "ar:transcript:0000000000000002")));
  expect(await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "remove", { fileIds: [1] }))).toEqual({ removed: 2, more: false });
  const hits = (await run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query: "fox", limit: 10 }))) as TranscriptMatch[];
  expect(hits.map((h) => h.fileId)).toEqual([2]);
  expect(await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "remove", { fileIds: [1] }))).toEqual({ removed: 0, more: false });
  await c.shutdown();
  // The indexed text went with the spans (a join hides a text row left behind; a count does not).
  expect(peek(catalogPath(s.serverData, lib), (db) => db.prepare("SELECT (SELECT count(*) FROM transcript_text) AS text, (SELECT count(*) FROM transcript_spans) AS spans").get())).toEqual({ text: 2, spans: 2 });
});

const count = (lib: string) =>
  peek(catalogPath(s.serverData, lib), (db) => db.prepare("SELECT (SELECT count(*) FROM transcript_text) AS text, (SELECT count(*) FROM transcript_spans) AS spans").get() as { text: number; spans: number });

test("a long transcript is indexed in ops of at most 2,000 rows (optional 3)", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  // 2,500 segments of two words, the last one unique.
  const words = Array.from({ length: 5000 }, (_, i) => word(i === 4999 ? "zebra" : `w${i % 7}`, i));
  const segments = Array.from({ length: 2500 }, (_, i) => ({ startMs: i * 1000, endMs: i * 1000 + 900, words: [2 * i, 2 * i + 2] }));
  const long = { language: "en", words, segments };
  // One op refuses more spans than its row budget.
  expect(SPANS_PER_OP * 2).toBeLessThanOrEqual(2000);
  expect(await failCode(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(3, "ar:transcript:00000000000000c3", long)))).toBe("CATALOG_OP_FAILED");
  await run(writeTranscript(c.indexer, lib, { fileId: 3, artifact: "ar:transcript:00000000000000c3", language: "en", spans: transcriptSpans(long) }));
  const match = (query: string) => run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query, limit: 10 })) as Promise<TranscriptMatch[]>;
  expect(await match("zebra")).toEqual([expect.objectContaining({ fileId: 3, words: [4998, 5000] })]);
  // More than 64,000 words and no segments: 2,188 windows of 32.
  const bare = { language: "en", words: Array.from({ length: 70_000 }, (_, i) => word(i === 69_999 ? "okapi" : `v${i % 5}`, i)), segments: [] };
  await run(writeTranscript(c.indexer, lib, { fileId: 4, artifact: "ar:transcript:00000000000000c4", language: "en", spans: transcriptSpans(bare) }));
  expect(await match("okapi")).toEqual([expect.objectContaining({ fileId: 4, words: [69_984, 70_000] })]);
  // Written again, shorter: the old rows go first, in ops of their own.
  await run(writeTranscript(c.indexer, lib, { fileId: 3, artifact: "ar:transcript:00000000000000d3", language: "en", spans: transcriptSpans(TRANSCRIPT) }));
  expect(await match("zebra")).toEqual([]);
  expect(await match("fox")).toEqual([expect.objectContaining({ fileId: 3, artifact: "ar:transcript:00000000000000d3" })]);
  // Dropped: every row of the long one, however many ops that takes.
  await run(dropTranscripts(c.indexer, lib, [4]));
  expect(await match("okapi")).toEqual([]);
  // FTS5's tombstones (rowids past 2^53) broke no `run()`: a core op that inserts nothing still runs.
  expect(await run(c.indexer.stagesStale(lib, "t.any", "v2"))).toEqual({ stale: 0 });
  await c.shutdown();
  expect(count(lib)).toEqual({ text: 2, spans: 2 });
});

test("match takes a person's text as plain words (optional 6)", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  const quoted = { language: "en", words: ["o'brien", "said", "AND", "near"].map(word), segments: [{ startMs: 0, endMs: 1900, words: [0, 4] }] };
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(1, "ar:transcript:0000000000000001", quoted)));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "upsert", upsert(2, "ar:transcript:0000000000000002")));
  const text = (t: string) => run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { text: t, limit: 10 })) as Promise<TranscriptMatch[]>;
  // What FTS5 syntax would refuse or read as operators is words here.
  expect(await text("\"unclosed")).toEqual([]);
  expect((await text("o'brien")).map((h) => h.fileId)).toEqual([1]);
  expect((await text("said AND")).map((h) => h.fileId)).toEqual([1]);
  expect((await text("NEAR(")).map((h) => h.fileId)).toEqual([1]);
  expect(await text("title:fox")).toEqual([]);
  // Every word must be there, in any order.
  expect((await text("dog lazy")).map((h) => h.fileId)).toEqual([2]);
  expect(await text("dog cat")).toEqual([]);
  // Punctuation alone matches nothing; it is not an error.
  expect(await text("'\"")).toEqual([]);
  // Exactly one of `text` and `query`.
  expect(await failCode(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { text: "fox", query: "fox", limit: 5 }))).toBe("CATALOG_OP_FAILED");
});

test("an index cut short between its ops is recorded incomplete and recovered (finding 3)", async () => {
  const c = await threads(s, { extensions: withTranscripts() });
  const lib = newLib();
  await run(c.indexer.open(lib));
  const words = Array.from({ length: 5000 }, (_, i) => word(i === 4999 ? "zebra" : `w${i % 7}`, i));
  const segments = Array.from({ length: 2500 }, (_, i) => ({ startMs: i * 1000, endMs: i * 1000 + 900, words: [2 * i, 2 * i + 2] }));
  const long = { language: "en", words, segments };
  const artifact = "ar:transcript:00000000000000e5";
  // The indexer goes away after the first chunk (a shutdown, a failed op).
  let appends = 0;
  const flaky = {
    exec: (l: string, ext: string, op: string, args: unknown) =>
      op === "upsert" && (args as { append?: boolean }).append === true && ++appends === 1 ? Effect.fail(new Error("gone") as never) : c.indexer.exec(l, ext, op, args),
  };
  await expect(run(writeTranscript(flaky, lib, { fileId: 5, artifact, language: "en", spans: transcriptSpans(long) }))).rejects.toBeDefined();
  const match = (query: string) => run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "match", { query, limit: 10 })) as Promise<TranscriptMatch[]>;
  expect(await match("zebra")).toEqual([]);
  const incomplete = () => run(c.reader.query(lib, TRANSCRIPTS_EXTENSION, "incomplete", { limit: 10 }));
  expect(await incomplete()).toEqual([{ fileId: 5, artifact }]);
  // A drop cut short too: a gone file's rows, half removed.
  await run(writeTranscript(c.indexer, lib, { fileId: 6, artifact: "ar:transcript:00000000000000e6", language: "en", spans: transcriptSpans(long) }));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "mark", { fileIds: [6] }));
  await run(c.indexer.exec(lib, TRANSCRIPTS_EXTENSION, "remove", { fileIds: [6] }));
  expect(await incomplete()).toEqual([{ fileId: 5, artifact }, { fileId: 6, artifact: null }]);
  // Recovery reads the artifact again and writes it whole; the drop is finished.
  const read = (a: string) => Effect.succeed(a === artifact ? long : undefined);
  expect(await run(recoverTranscripts({ indexer: c.indexer, reader: c.reader, read }, lib))).toEqual({ reindexed: 1, dropped: 1 });
  expect(await match("zebra")).toEqual([expect.objectContaining({ fileId: 5, artifact, words: [4998, 5000] })]);
  expect(await incomplete()).toEqual([]);
  await c.shutdown();
  expect(count(lib)).toEqual({ text: 2500, spans: 2500 });
});
