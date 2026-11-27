// Writing a file's transcript into its library's `transcripts` catalog extension (plan 8C Task
// 18) in ops of at most `SPANS_PER_OP` spans (5D Decision 2's 2,000 rows): its old rows are
// removed first, as many ops as that takes, then one `upsert` and `append`s. A search meanwhile
// sees part of the transcript, never another file's.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import type { IndexerClient } from "../library/catalog/client.ts";
import { REMOVE_FILES_MAX, SPANS_PER_OP, TRANSCRIPTS_EXTENSION, type TranscriptSpan } from "./catalog-ext.ts";

type Indexer = Pick<IndexerClient, "exec">;

/** Drops every row of `fileIds` (each op a part of them). */
export function dropTranscripts(indexer: Indexer, library: string, fileIds: ReadonlyArray<number>): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    for (let i = 0; i < fileIds.length; i += REMOVE_FILES_MAX) {
      const part = fileIds.slice(i, i + REMOVE_FILES_MAX);
      for (;;) {
        const r = (yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "remove", { fileIds: part })) as { more?: boolean };
        if (r.more !== true) break;
      }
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
    yield* dropTranscripts(indexer, library, [t.fileId]);
    const at = (i: number) => ({ fileId: t.fileId, artifact: t.artifact, language: t.language, spans: t.spans.slice(i, i + SPANS_PER_OP) });
    yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "upsert", at(0));
    for (let i = SPANS_PER_OP; i < t.spans.length; i += SPANS_PER_OP) yield* indexer.exec(library, TRANSCRIPTS_EXTENSION, "upsert", { ...at(i), append: true });
  });
}
