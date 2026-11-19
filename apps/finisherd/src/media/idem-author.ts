// The principal half of owner decision D3 for the server's own replays of a key (#305): a
// record committed under a key by another author (the one the chain stamps for a credential
// principal) is `IDEM_KEY_REUSED`, named by both authors, before anything else of it is read,
// so another principal's answer is never handed over. An empty author on either side (a local
// client that sent none) is not compared, as the store does (`commit::same_author`).
import type { FinError } from "@finisher/contracts";
import { finError } from "../errors.ts";

/** `IDEM_KEY_REUSED` when `theirs` (the record's author) and `ours` are both set and differ. */
export function anotherAuthors(txId: string, rev: number, theirs: unknown, ours: string | undefined): FinError | undefined {
  const t = typeof theirs === "string" ? theirs : "";
  const o = ours ?? "";
  if (t === "" || o === "" || t === o) return undefined;
  return finError(
    "IDEM_KEY_REUSED",
    `transaction ${txId} was committed by another author at rev ${rev}`,
    { txId, rev, author: t, requestedAuthor: o },
    "use a new idempotency key (--idem-key): this one is another author's",
  );
}
