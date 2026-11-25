// `branch.seen` and `branch.seen.ack` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4,
// contracts `branch-seen.ts`), and the seeding of a cursor by an author's first committed write.
// The chain has checked `project.read` and reach, and stamped nothing (these are reads).
//
// - Kept principals (`agent`, `mcp`) are keyed by their stamped author; `from` is their cursor at
//   the branch's generation. With no cursor at that generation (none yet, or one from before a
//   rewind) the answer starts at `upTo`: what the author reads there is all it has seen.
// - Any other principal is told from its own `from` (default `upTo`), every author's records
//   listed (the server does not know which author is its own); its ack moves nothing.
// - The receipt binds the answer's interval; the ack moves a kept cursor under the rule of
//   `ReadCursors.ack`. A receipt of another author, project or branch, or one the server did not
//   issue (or issued before a restart), is `INVALID_REQUEST {field: receipt}`.
import { actsForAgent, type BranchSeenResult, type FinError, type Principal, type SeenNotice } from "@finisher/contracts";
import { Effect } from "effect";
import type { Cursor, Generation, ReadCursors, Receipts } from "./agent/read-cursors.ts";
import { sameGeneration, SERVER_RECEIPTS } from "./agent/read-cursors.ts";
import { chainOf } from "./chain/chain.ts";
import { authorOf } from "./chain/policy.ts";
import { finError } from "./errors.ts";

/** The engine's summary (`Engine.branchSeen`). */
export interface SeenSummary {
  readonly head: number;
  readonly generation: Generation;
  readonly through: number;
  readonly others: ReadonlyArray<SeenNotice>;
  readonly more: number;
}

export interface BranchSeenDeps {
  readonly guard: <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
  readonly principalOf: (options: object) => Principal;
  /** The author the server stamps on `p`'s records (`stampedAuthor`). */
  readonly authorOf: (p: Principal) => string | undefined;
  readonly cursors: Pick<ReadCursors, "get" | "ack">;
  readonly resolveBranch: (projectId: string, branch: string) => Effect.Effect<string, FinError>;
  /** The records of authors other than `reader` on a branch id in `(from, min(upTo, head)]`. */
  readonly summary: (projectId: string, branch: string, from: number, upTo: number, reader: string) => Effect.Effect<SeenSummary, FinError>;
  readonly receipts?: Receipts;
}

/** The author a kept principal's cursor is keyed by; `undefined` for a principal not kept. */
const keptAuthor = (deps: BranchSeenDeps, p: Principal): string | undefined => (actsForAgent(p) ? deps.authorOf(p) : undefined);

const badReceipt = (why: string) =>
  finError("INVALID_REQUEST", `this receipt ${why}`, { field: "receipt" }, "read the branch again (branch.seen) and acknowledge the receipt of that answer");

export function branchSeenHandlers(deps: BranchSeenDeps) {
  const receipts = deps.receipts ?? SERVER_RECEIPTS;
  return {
    "branch.seen": ({ projectId, branch, upTo, from }: { projectId: string; branch: string; upTo: number; from?: number | undefined }, options: object) =>
      deps.guard(
        "branch.seen",
        Effect.gen(function* () {
          const p = deps.principalOf(options);
          const author = keptAuthor(deps, p);
          const id = yield* deps.resolveBranch(projectId, branch);
          const row: Cursor | undefined = author === undefined ? undefined : deps.cursors.get(author, projectId, id);
          const start = Math.min(author === undefined ? (from ?? upTo) : (row?.rev ?? upTo), upTo);
          const s = yield* deps.summary(projectId, id, start, upTo, author ?? "");
          if (upTo > s.head) return yield* Effect.fail(finError("INVALID_REQUEST", `rev ${upTo} is above the head of the branch (${s.head})`, { field: "upTo", upTo, head: s.head }, "send the rev the answer was read at"));
          // A cursor read at another generation (before a rewind) says nothing of this history.
          const stale = row !== undefined && !sameGeneration(row.generation, s.generation);
          const [f, through, others, more] = stale ? [upTo, upTo, [], 0] : [start, s.through, s.others, s.more];
          const receipt = receipts.issue({ author: author ?? authorOf(p), projectId, branch: id, generation: s.generation, from: f, through });
          return { kept: author !== undefined, from: f, through, generation: s.generation, others: [...others], more, receipt } satisfies BranchSeenResult;
        }),
      ),
    "branch.seen.ack": ({ projectId, branch, receipt }: { projectId: string; branch: string; receipt: string }, options: object) =>
      deps.guard(
        "branch.seen.ack",
        Effect.gen(function* () {
          const p = deps.principalOf(options);
          const author = keptAuthor(deps, p);
          const id = yield* deps.resolveBranch(projectId, branch);
          const r = receipts.open(receipt);
          if (r === undefined) return yield* Effect.fail(badReceipt("was not issued by this server since it started"));
          if (r.author !== (author ?? authorOf(p)) || r.projectId !== projectId || r.branch !== id) return yield* Effect.fail(badReceipt("is another author's or another branch's"));
          if (author === undefined) return { moved: false };
          // The branch's generation now: a summary of nothing reads it and no record.
          const now = yield* deps.summary(projectId, id, 0, 0, author);
          return deps.cursors.ack(r, now.generation);
        }),
      ),
  };
}

/**
 * After a committed (not planned) write of a stamped author: its cursor moves to the answer's
 * `seenThrough` by the own-records rule (`ReadCursors.advance`; #634, plan Task 4 point 8), an
 * author's first write seeding it there. Nothing for a dry run, a refusal (no answer) or an
 * answer without `seenThrough` (a retry of a committed txId). `then` (the handler's vetting of
 * the commit) runs after, so its failure cannot leave the author's next write blind again.
 * (Named for its first job; `handlers.ts` imports it by this name.)
 */
export const seedFirstWrite = <E = never>(cursors: Pick<ReadCursors, "advance">, options: object, plan: boolean, answer: { readonly seenThrough?: number | undefined } | undefined, then: Effect.Effect<void, E> = Effect.void as Effect.Effect<void, E>) =>
  Effect.andThen(
    Effect.sync(() => {
      const s = chainOf(options)?.seen;
      const through = answer?.seenThrough;
      if (plan || s === undefined || typeof through !== "number") return;
      cursors.advance(s, through);
    }),
    then,
  );
