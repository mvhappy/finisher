// Writing a file's transcript into its library's `transcripts` catalog extension (plan 8C Task
// 18) in ops of at most `SPANS_PER_OP` spans (5D Decision 2's 2,000 rows): the file is marked,
// its old rows are removed (as many ops as that takes), then one `upsert` and `append`s, and the
// last op completes the mark. A search meanwhile sees part of the transcript, never another
// file's. A write or drop cut short (a shutdown, a failed op) leaves its mark, and
// `recoverTranscripts` writes that file again from its artifact or finishes the drop.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import type { IndexerClient, ReaderClient } from "../library/catalog/client.ts";
import { INCOMPLETE_LIMIT_MAX, REMOVE_FILES_MAX, type SpanSource, SPANS_PER_OP, TRANSCRIPTS_EXTENSION, type TranscriptSpan, transcriptSpans } from "./catalog-ext.ts";

type Indexer = Pick<IndexerClient, "exec">;

/** Removes every row of `fileIds`, leaving their marks as they are. */
function removeAll(indexer: Indexer, library: string, fileIds: ReadonlyArray<number>): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    for (;;) {
      const r = (yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "remove", { fileIds })) as { more?: boolean };
      if (r.more !== true) return;
    }
  });
}

/** Drops every row of `fileIds` (each op a part of them). */
export function dropTranscripts(indexer: Indexer, library: string, fileIds: ReadonlyArray<number>): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    for (let i = 0; i < fileIds.length; i += REMOVE_FILES_MAX) {
      const part = fileIds.slice(i, i + REMOVE_FILES_MAX);
      yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "mark", { fileIds: part });
      yield* removeAll(indexer, library, part);
      yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "complete", { fileIds: part });
    }
  });
}

/** Replaces `fileId`'s rows with `spans`. */
export function writeTranscript(
  indexer: Indexer,
  library: string,
  t: { readonly fileId: number; readonly artifact: string; readonly language: string; readonly spans: ReadonlyArray<TranscriptSpan> },
): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    const mark = { fileIds: [t.fileId], artifact: t.artifact };
    yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "mark", mark);
    yield* removeAll(indexer, library, [t.fileId]);
    const at = (i: number) => ({ fileId: t.fileId, artifact: t.artifact, language: t.language, spans: t.spans.slice(i, i + SPANS_PER_OP) });
    yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "upsert", at(0));
    for (let i = SPANS_PER_OP; i < t.spans.length; i += SPANS_PER_OP) yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "upsert", { ...at(i), append: true });
    yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "complete", mark);
  });
}

export interface RecoverDeps {
  readonly indexer: Indexer;
  readonly reader: Pick<ReaderClient, "query">;
  /** The transcript of `artifact` (`undefined`: not in the cache any more, so its rows go). */
  readonly read: (artifact: string) => Effect.Effect<(SpanSource & { readonly language?: string }) | undefined, FinError>;
}

/** Writes again, or finishes dropping, every file of `library` a write or drop left incomplete. */
export function recoverTranscripts(d: RecoverDeps, library: string): Effect.Effect<{ reindexed: number; dropped: number }, FinError> {
  return Effect.gen(function* () {
    const marks = (yield* d.reader.query(library, TRANSCRIPTS_EXTENSION, "incomplete", { limit: INCOMPLETE_LIMIT_MAX })) as Array<{ fileId: number; artifact: string | null }>;
    let reindexed = 0;
    let dropped = 0;
    for (const m of marks) {
      const t = m.artifact === null ? undefined : yield* d.read(m.artifact);
      if (m.artifact === null || t === undefined) {
        // A drop marks the file again (no artifact) and forgets the mark at its end.
        yield* dropTranscripts(d.indexer, library, [m.fileId]);
        dropped++;
        continue;
      }
      yield* writeTranscript(d.indexer, library, { fileId: m.fileId, artifact: m.artifact, language: t.language ?? "und", spans: transcriptSpans(t) });
      reindexed++;
    }
    return { reindexed, dropped };
  });
}
