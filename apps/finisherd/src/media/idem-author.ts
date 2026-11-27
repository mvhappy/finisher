// Owner decision D3 for the server's own replays of a key (asset.reprobe, the matte encode):
// a key is bound to its principal, its kind and its branch, as the store binds a commit's
// (`commit::same_args`). Checked in the store's order: the author first (#305: a record
// another author committed, the one the chain stamps for a credential principal, is
// `IDEM_KEY_REUSED` named by both authors, before anything else of it is read), then the kind
// (#340: a record that is no edit), then the command's own shape, then its args hash where both
// carry one (#351: the matte encode's names its source), then the branch (#340).
// An empty author on either side (a local client that sent none) is not compared, as the
// store does (`commit::same_author`).
import type { CommittedTx } from "@finisher/core-types";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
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

/**
 * `IDEM_KEY_REUSED {txId, rev, branch, kind}` (the store's `key_reused`) when `c` is no edit:
 * an edit's record carries no `link`, every other kind (a cherry-pick or merge copy of the same
 * op included) does.
 */
export function anotherKind(txId: string, c: Pick<Partial<CommittedTx>, "link" | "rev" | "tx">): FinError | undefined {
  const kind = c.link?.kind;
  if (kind === undefined || kind === "edit") return undefined;
  return finError(
    "IDEM_KEY_REUSED",
    `transaction ${txId} already committed a record of kind ${kind} at rev ${c.rev} on ${c.tx?.branch}`,
    { txId, ...(c.rev === undefined ? {} : { rev: c.rev }), ...(c.tx?.branch === undefined ? {} : { branch: c.tx.branch }), kind },
    "use a new idempotency key (--idem-key) for this command",
  );
}

/**
 * `IDEM_KEY_REUSED {txId, rev, committedOps}` (the store's `same_args_hash`) when the record and
 * the request both carry an args hash and the two differ: another command under the key. A
 * record without one (made before its command hashed) is not compared, as the store does.
 */
export function anotherArgs(txId: string, c: Pick<Partial<CommittedTx>, "rev" | "tx">, ours: string | undefined): FinError | undefined {
  const theirs = c.tx?.argsHash;
  if (ours === undefined || typeof theirs !== "string" || theirs === ours) return undefined;
  return finError(
    "IDEM_KEY_REUSED",
    `txId ${txId} already committed a different command at rev ${c.rev}`,
    { txId, ...(c.rev === undefined ? {} : { rev: c.rev }), ...(c.tx?.ops === undefined ? {} : { committedOps: c.tx.ops }) },
    "use a new idempotency key (txId) for a different command",
  );
}

/**
 * `IDEM_KEY_REUSED {txId, rev, branch, requestedBranch}` when `requested`, the request's branch
 * reference, resolves to another branch than `bound`, the record's. Resolved only when the two
 * differ; a reference that names no branch any more (`BRANCH_NOT_FOUND`: renamed since) leaves
 * the record's branch standing, as the store's `same_branch` does. Other errors fail the call.
 */
export function anotherBranch(
  txId: string,
  rev: number,
  bound: string,
  requested: string,
  resolve: (reference: string) => Effect.Effect<string, FinError>,
): Effect.Effect<FinError | undefined, FinError> {
  if (requested === bound) return Effect.succeed(undefined);
  return resolve(requested).pipe(
    Effect.map((id) =>
      id === bound
        ? undefined
        : finError(
            "IDEM_KEY_REUSED",
            `transaction ${txId} already committed to branch ${bound} at rev ${rev}, not to ${id}`,
            { txId, rev, branch: bound, requestedBranch: id },
            "use a new idempotency key (--idem-key) for a write to another branch",
          ),
    ),
    Effect.catchIf(
      (e) => e.code === "BRANCH_NOT_FOUND",
      () => Effect.succeed(undefined),
    ),
  );
}
