// The `transcripts` catalog extension (plan 8C Task 18, Decision 21; 5D Decision 24): a library
// file's transcript as searchable text in its library's catalog, which 8E's hybrid search reads
// (pl §8.6); 8C tests the query directly. Loaded by URL in both catalog threads: Node built-ins
// and type imports only. Frozen once merged: add a step to `migrations`, never edit one.
// - `transcript_text`: a contentless FTS5 table (the text is indexed, never stored: the
//   transcript itself stays in the analysis cache), one row per span, its rowid the span's id;
// - `transcript_spans`: each span's file, artifact, language and word range `[wordFrom, wordTo)`
//   in the transcript's word array: a segment's words, or 32 words where there are no segments.
// Ops (indexer, one transaction): `upsert {fileId, artifact, language, spans}` replaces the
// file's rows; `remove {fileIds}` drops them. Query (reader): `match {query, limit}` (FTS5
// syntax, 1..100) answers `{fileId, artifact, language, words: [a, b], score}`, best first
// (`bm25`: lower is better).
import type { DatabaseSync } from "node:sqlite";

export const TRANSCRIPTS_EXTENSION = "transcripts";
export const TRANSCRIPTS_MODULE = new URL(import.meta.url);

/** Words per span when a transcript has no segments. */
export const SPAN_WORDS = 32;
export const MATCH_LIMIT_MAX = 100;
/** Spans per upsert (5D Decision 2 keeps one op ≤ 2,000 rows). */
export const SPANS_MAX = 2_000;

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
];

export const versions = { formatVersion: 1, minReaderVersion: 1 };

const bad = (why: string): Error => new Error(`transcripts: ${why}`);
const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);
const fileIdOk = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) > 0;

function removeFiles(db: DatabaseSync, fileIds: ReadonlyArray<number>): number {
  const ids = db.prepare("SELECT id FROM transcript_spans WHERE fileId = ?");
  const delText = db.prepare("DELETE FROM transcript_text WHERE rowid = ?");
  const delSpans = db.prepare("DELETE FROM transcript_spans WHERE fileId = ?");
  let removed = 0;
  for (const f of fileIds) {
    for (const r of ids.all(f) as Array<{ id: number }>) delText.run(r.id);
    removed += Number(delSpans.run(f).changes);
  }
  return removed;
}

export const ops = {
  upsert: (db: DatabaseSync, args: unknown) => {
    if (!isObj(args) || !fileIdOk(args.fileId) || typeof args.artifact !== "string" || typeof args.language !== "string" || !Array.isArray(args.spans)) {
      throw bad("upsert takes {fileId, artifact, language, spans}");
    }
    if (args.spans.length > SPANS_MAX) throw bad(`at most ${SPANS_MAX} spans`);
    const spans = args.spans as unknown[];
    for (const s of spans) {
      if (!isObj(s) || !Array.isArray(s.words) || !Number.isSafeInteger(s.words[0]) || !Number.isSafeInteger(s.words[1]) || typeof s.text !== "string") throw bad("a span is {words: [a, b], text}");
    }
    removeFiles(db, [args.fileId]);
    const span = db.prepare("INSERT INTO transcript_spans (fileId, artifact, language, wordFrom, wordTo) VALUES (?, ?, ?, ?, ?) RETURNING id");
    const text = db.prepare("INSERT INTO transcript_text (rowid, text) VALUES (?, ?)");
    for (const s of spans as Array<{ words: [number, number]; text: string }>) {
      const { id } = span.get(args.fileId, args.artifact, args.language, s.words[0], s.words[1]) as { id: number };
      text.run(id, s.text);
    }
    return { spans: spans.length };
  },
  remove: (db: DatabaseSync, args: unknown) => {
    const fileIds = isObj(args) && Array.isArray(args.fileIds) ? args.fileIds : undefined;
    if (fileIds === undefined || fileIds.length > SPANS_MAX || !fileIds.every(fileIdOk)) throw bad("remove takes {fileIds} (at most 2,000)");
    return { removed: removeFiles(db, fileIds as number[]) };
  },
};

export const queries = {
  match: (db: DatabaseSync, args: unknown): TranscriptMatch[] => {
    const query = isObj(args) ? args.query : undefined;
    const limit = isObj(args) ? args.limit : undefined;
    if (typeof query !== "string" || query.trim() === "" || typeof limit !== "number" || !Number.isSafeInteger(limit) || limit < 1 || limit > MATCH_LIMIT_MAX) {
      throw bad(`match takes {query, limit 1..${MATCH_LIMIT_MAX}}`);
    }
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
