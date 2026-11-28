// The `transcripts` catalog extension (plan 8C Task 18, Decision 21; 5D Decision 24): a library
// file's transcript as searchable text in its library's catalog, which 8E's hybrid search reads
// (pl §8.6); 8C tests the query directly. Loaded by URL in both catalog threads: Node built-ins
// and type imports only. Frozen once merged: add a step to `migrations`, never edit one.
// - `transcript_text`: a contentless FTS5 table (the text is indexed, never stored: the
//   transcript itself stays in the analysis cache), one row per span, its rowid the span's id;
// - `transcript_spans`: each span's file, artifact, language and word range `[wordFrom, wordTo)`
//   in the transcript's word array: a segment's words, or 32 words where there are no segments.
// Ops (indexer, one transaction each, ≤ 2,000 rows: 5D Decision 2; a span is two rows):
// - `upsert {fileId, artifact, language, spans ≤ SPANS_PER_OP, append?}` replaces the file's
//   rows, refused while it holds more than `SPANS_PER_OP` less the new ones; `append: true` adds
//   to them. A longer transcript is `remove` until none is left, then one `upsert` and appends
//   (`catalog-write.ts`); a search meanwhile sees part of it.
// - `remove {fileIds}` drops up to `SPANS_PER_OP` of their spans: `{removed, more}`.
// - Completeness (`transcript_files`, migration 2): a write of several ops is `mark {fileIds:
//   [fileId], artifact}` first and `complete {fileIds: [fileId], artifact}` last; a drop is
//   `mark {fileIds}` (no artifact) and `complete {fileIds}`, which forgets the marks. A file
//   still marked is incomplete (`incomplete {limit}`: `[{fileId, artifact | null}]`), and is
//   written again or dropped (`recoverTranscripts`). A file never marked is complete.
// Query (reader): `match {text | query, limit 1..100}` answers `{fileId, artifact, language,
// words: [a, b], score}`, best first (`bm25`: lower is better). `text` is a person's words:
// each is quoted (`matchText`), so every one must occur, in any order, and nothing in it is
// FTS5 syntax. `query` is FTS5 syntax, for callers that build one; **8E's search passes what
// a person typed as `text`, never as `query`.**
import type { DatabaseSync, StatementSync } from "node:sqlite";

export const TRANSCRIPTS_EXTENSION = "transcripts";
export const TRANSCRIPTS_MODULE = new URL(import.meta.url);

/** Words per span when a transcript has no segments. */
export const SPAN_WORDS = 32;
export const MATCH_LIMIT_MAX = 100;
/** Spans per op: two rows each (a span and its text), and 5D Decision 2 keeps an op ≤ 2,000 rows. */
export const SPANS_PER_OP = 1_000;
/** File ids per `remove`. */
export const REMOVE_FILES_MAX = 2_000;

/** A person's words as an FTS5 query: each whitespace-separated word one quoted string, so all must occur. */
export function matchText(text: string): string {
  return text
    .split(/\s+/u)
    .filter((w) => w.length > 0)
    .map((w) => `"${w.replaceAll('"', '""')}"`)
    .join(" ");
}

export interface TranscriptSpan {
  readonly words: readonly [number, number];
  readonly text: string;
}

export interface TranscriptMatch {
  readonly fileId: number;
  readonly artifact: string;
  readonly language: string;
  readonly words: [number, number];
  readonly score: number;
}

/** A transcript as `transcriptSpans` reads it (fin-core's `Transcript`, the fields it needs). */
export interface SpanSource {
  readonly language?: string;
  readonly words: ReadonlyArray<{ readonly text: string }>;
  readonly segments?: ReadonlyArray<{ readonly words: readonly [number, number] | ReadonlyArray<number> }>;
}

/** The spans of `t`: each segment's words, else windows of `SPAN_WORDS`; empty ones left out. */
export function transcriptSpans(t: SpanSource): TranscriptSpan[] {
  const text = (a: number, b: number) =>
    t.words
      .slice(a, b)
      .map((w) => w.text)
      .join(" ");
  const ranges: Array<[number, number]> = [];
  if ((t.segments ?? []).length > 0) {
    for (const s of t.segments ?? []) {
      const [a, b] = [Number(s.words[0]), Number(s.words[1])];
      if (Number.isSafeInteger(a) && Number.isSafeInteger(b) && a >= 0 && b > a && b <= t.words.length) ranges.push([a, b]);
    }
  } else {
    for (let a = 0; a < t.words.length; a += SPAN_WORDS) ranges.push([a, Math.min(t.words.length, a + SPAN_WORDS)]);
  }
  return ranges.map(([a, b]) => ({ words: [a, b] as const, text: text(a, b) })).filter((s) => s.text.trim().length > 0);
}

export const migrations = [
  {
    n: 1,
    up: (db: DatabaseSync) =>
      db.exec(`
        CREATE TABLE transcript_spans (
          id INTEGER PRIMARY KEY,
          fileId INTEGER NOT NULL,
          artifact TEXT NOT NULL,
          language TEXT NOT NULL,
          wordFrom INTEGER NOT NULL,
          wordTo INTEGER NOT NULL
        );
        CREATE INDEX transcript_spans_file ON transcript_spans (fileId);
        CREATE VIRTUAL TABLE transcript_text USING fts5(text, content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2');
      `),
  },
  {
    n: 2,
    // A file being written (`artifact`) or dropped (`NULL`) until its last op (8C Task 18 re-check).
    up: (db: DatabaseSync) => db.exec("CREATE TABLE transcript_files (fileId INTEGER PRIMARY KEY, artifact TEXT)"),
  },
];

/** A reader of format 1 reads every query but `incomplete`, which only the indexer's recovery asks. */
export const versions = { formatVersion: 2, minReaderVersion: 1 };

/** `incomplete`'s most. */
export const INCOMPLETE_LIMIT_MAX = 1_000;

const bad = (why: string): Error => new Error(`transcripts: ${why}`);
const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);
const fileIdOk = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) > 0;

/**
 * A deletion from a `contentless_delete` table writes tombstone pages under rowids past 2^53,
 * which SQLite then reports as the connection's last insert rowid (5D's `fts.ts`): a `run()`
 * read as a number throws. This op's runs read it as a BigInt; after each commit the indexer
 * brings it back to 0 (`ftsSettle`).
 */
function bigRuns(st: StatementSync): StatementSync {
  st.setReadBigInts(true);
  return st;
}

/** Drops up to `max` spans of `fileIds` with their text; whether any are left. */
function removeFiles(db: DatabaseSync, fileIds: ReadonlyArray<number>, max: number): { removed: number; more: boolean } {
  const ids = db.prepare("SELECT id FROM transcript_spans WHERE fileId IN (SELECT value FROM json_each(?)) ORDER BY id LIMIT ?");
  const delText = bigRuns(db.prepare("DELETE FROM transcript_text WHERE rowid = ?"));
  const delSpan = bigRuns(db.prepare("DELETE FROM transcript_spans WHERE id = ?"));
  const list = JSON.stringify(fileIds);
  const rows = ids.all(list, max + 1) as Array<{ id: number }>;
  for (const r of rows.slice(0, max)) {
    delText.run(r.id);
    delSpan.run(r.id);
  }
  return { removed: Math.min(rows.length, max), more: rows.length > max };
}

export const ops = {
  upsert: (db: DatabaseSync, args: unknown) => {
    if (!isObj(args) || !fileIdOk(args.fileId) || typeof args.artifact !== "string" || typeof args.language !== "string" || !Array.isArray(args.spans)) {
      throw bad("upsert takes {fileId, artifact, language, spans}");
    }
    if (args.spans.length > SPANS_PER_OP) throw bad(`at most ${SPANS_PER_OP} spans an op`);
    if (args.append !== undefined && typeof args.append !== "boolean") throw bad("append is a boolean");
    const spans = args.spans as unknown[];
    for (const s of spans) {
      if (!isObj(s) || !Array.isArray(s.words) || !Number.isSafeInteger(s.words[0]) || !Number.isSafeInteger(s.words[1]) || typeof s.text !== "string") throw bad("a span is {words: [a, b], text}");
    }
    if (args.append !== true) {
      const old = removeFiles(db, [args.fileId], SPANS_PER_OP - spans.length);
      if (old.more) throw bad("the file holds more spans than one op replaces: remove them first");
    }
    const span = db.prepare("INSERT INTO transcript_spans (fileId, artifact, language, wordFrom, wordTo) VALUES (?, ?, ?, ?, ?) RETURNING id");
    const text = bigRuns(db.prepare("INSERT INTO transcript_text (rowid, text) VALUES (?, ?)"));
    for (const s of spans as Array<{ words: [number, number]; text: string }>) {
      const { id } = span.get(args.fileId, args.artifact, args.language, s.words[0], s.words[1]) as { id: number };
      text.run(id, s.text);
    }
    return { spans: spans.length };
  },
  remove: (db: DatabaseSync, args: unknown) => removeFiles(db, fileIdsOf("remove", args), SPANS_PER_OP),
  mark: (db: DatabaseSync, args: unknown) => {
    const { fileIds, artifact } = markArgs("mark", args);
    const put = db.prepare("INSERT INTO transcript_files (fileId, artifact) VALUES (?, ?) ON CONFLICT (fileId) DO UPDATE SET artifact = excluded.artifact");
    for (const f of fileIds) put.run(f, artifact);
    return { marked: fileIds.length };
  },
  complete: (db: DatabaseSync, args: unknown) => {
    const { fileIds, artifact } = markArgs("complete", args);
    // A write's mark goes only if it is still this write's (a later write of the file marked it again).
    const del = db.prepare("DELETE FROM transcript_files WHERE fileId = ? AND artifact IS ?");
    let completed = 0;
    for (const f of fileIds) completed += Number(del.run(f, artifact).changes);
    return { completed };
  },
};

function fileIdsOf(op: string, args: unknown): number[] {
  const fileIds = isObj(args) && Array.isArray(args.fileIds) ? args.fileIds : undefined;
  if (fileIds === undefined || fileIds.length > REMOVE_FILES_MAX || !fileIds.every(fileIdOk)) throw bad(`${op} takes {fileIds} (at most 2,000)`);
  return fileIds as number[];
}

/** `{fileIds, artifact?}`: an artifact (a write) names one file; none is a drop. */
function markArgs(op: string, args: unknown): { fileIds: number[]; artifact: string | null } {
  const fileIds = fileIdsOf(op, args);
  const artifact = isObj(args) ? args.artifact : undefined;
  if (artifact !== undefined && (typeof artifact !== "string" || fileIds.length !== 1)) throw bad(`${op}: an artifact is a string, for one file`);
  return { fileIds, artifact: artifact ?? null };
}

export const queries = {
  incomplete: (db: DatabaseSync, args: unknown): Array<{ fileId: number; artifact: string | null }> => {
    const limit = isObj(args) ? args.limit : undefined;
    if (typeof limit !== "number" || !Number.isSafeInteger(limit) || limit < 1 || limit > INCOMPLETE_LIMIT_MAX) throw bad(`incomplete takes {limit 1..${INCOMPLETE_LIMIT_MAX}}`);
    return db.prepare("SELECT fileId, artifact FROM transcript_files ORDER BY fileId LIMIT ?").all(limit) as Array<{ fileId: number; artifact: string | null }>;
  },
  match: (db: DatabaseSync, args: unknown): TranscriptMatch[] => {
    const a = isObj(args) ? args : {};
    const limit = a.limit;
    const one = (typeof a.text === "string") !== (typeof a.query === "string") && (a.text === undefined || a.query === undefined);
    const query = typeof a.text === "string" ? matchText(a.text) : a.query;
    if (!one || typeof query !== "string" || typeof limit !== "number" || !Number.isSafeInteger(limit) || limit < 1 || limit > MATCH_LIMIT_MAX) {
      throw bad(`match takes {text | query, limit 1..${MATCH_LIMIT_MAX}}`);
    }
    // Nothing to look for (no words, or punctuation alone): no match.
    if (query.trim() === "" && typeof a.text === "string") return [];
    if (query.trim() === "") throw bad("an empty query");
    const rows = db
      .prepare(
        `SELECT s.fileId, s.artifact, s.language, s.wordFrom, s.wordTo, t.score FROM
           (SELECT rowid, bm25(transcript_text) AS score FROM transcript_text WHERE transcript_text MATCH ? ORDER BY score LIMIT ?) t
         JOIN transcript_spans s ON s.id = t.rowid ORDER BY t.score, s.fileId, s.wordFrom`,
      )
      .all(query, limit) as Array<{ fileId: number; artifact: string; language: string; wordFrom: number; wordTo: number; score: number }>;
    return rows.map((r) => ({ fileId: r.fileId, artifact: r.artifact, language: r.language, words: [r.wordFrom, r.wordTo], score: r.score }));
  },
};
