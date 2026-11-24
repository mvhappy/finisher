// `branch.seen` and `branch.seen.ack` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4),
// spread into `FinRpcs` (`rpc.ts`) so that file stays small. Their rules are in `scopes.ts`.
//
// The server keeps a read cursor for each `agent` and `mcp` author per project and branch id: the
// rev the author last read there, and the generation it was read at. `fin` asks `branch.seen`
// for each answer it shows: it moves nothing and answers what other authors committed since the
// cursor (oldest first, at most `SEEN_NOTICES_MAX`) with a receipt; once the answer is written
// out `fin` sends the receipt back (`branch.seen.ack`), and only then does the cursor move, to
// `through`, under the ack rule. A principal whose cursor is not kept (a person's `fin`) gets
// the same answer from its own `from`, and its ack moves nothing.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "./errors.ts";

/** The notices one `branch.seen` answer lists at most; `more` counts the rest. */
export const SEEN_NOTICES_MAX = 20;
/** The entity ids one notice names at most; `idsTotal` counts them all (`fin log <txId>` shows them). */
export const SEEN_IDS_MAX = 16;
/** A receipt's length at most (it is the server's own; anything longer was never issued). */
export const SEEN_RECEIPT_MAX = 2048;

const Rev = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER));
/** fin-store's `Generation`, as `GenerationSchema` (`rpc.ts`, which imports this file). */
const Generation = Schema.Struct({ incarnation: Schema.String, n: Schema.Number });

/**
 * `upTo`: the rev the answer `fin` shows was read at (at most the head: `INVALID_REQUEST {field:
 * upTo}` otherwise). `from`: where the caller's own cursor is, used only for a principal whose
 * cursor the server does not keep.
 */
export const BranchSeenPayload = Schema.Struct({ projectId: Schema.String, branch: Schema.String, upTo: Rev, from: Schema.optional(Rev) });

/** One record of another author since the cursor: what the author is told it skipped. */
export const SeenNoticeSchema = Schema.Struct({
  rev: Rev,
  author: Schema.String,
  txId: Schema.String,
  ids: Schema.Array(Schema.String).check(Schema.isMaxLength(SEEN_IDS_MAX)),
  idsTotal: Rev,
});

/**
 * `kept`: the server keeps this principal's cursor. `others`: the other authors' records in
 * `(from, through]`, oldest first. One answer reads at most 1024 revs past `from` (fin-store
 * `SEEN_SCAN_MAX`, #634): `through` is `upTo` when that part held the whole window and the list
 * is complete; the rev of the last notice when the list was cut at `SEEN_NOTICES_MAX`; else
 * where the scan stopped (`from + 1024`, with fewer notices listed, none possibly). `through <
 * upTo` always means "read again from `through`". `more` counts the other authors' records past
 * the list in the part read, not in the rest of the window (0 does not mean the window is done).
 * `generation`: the branch's, read together. `receipt`: opaque, for `branch.seen.ack`.
 */
export const BranchSeenSuccess = Schema.Struct({
  kept: Schema.Boolean,
  from: Rev,
  through: Rev,
  generation: Generation,
  others: Schema.Array(SeenNoticeSchema).check(Schema.isMaxLength(SEEN_NOTICES_MAX)),
  more: Rev,
  receipt: Schema.String,
});

/**
 * Sent once `branch.seen`'s answer is written out. `projectId` and `branch` are the read's (the
 * chain checks reach with them); a receipt of another author, project or branch, or one the
 * server did not issue, is `INVALID_REQUEST {field: receipt}`.
 */
export const BranchSeenAckPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  receipt: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(SEEN_RECEIPT_MAX)),
});

/**
 * `moved`: the kept cursor moved to the receipt's `through`: its generation is the branch's now
 * and `from <= cursor < through` (or there was no cursor at that generation). Otherwise nothing
 * moved, which only makes a later write's window longer. `rev`: the kept cursor after the ack.
 */
export const BranchSeenAckSuccess = Schema.Struct({ moved: Schema.Boolean, rev: Schema.optional(Rev) });

export const BRANCH_SEEN_RPCS = [
  Rpc.make("branch.seen", { payload: BranchSeenPayload, success: BranchSeenSuccess, error: FinError }),
  Rpc.make("branch.seen.ack", { payload: BranchSeenAckPayload, success: BranchSeenAckSuccess, error: FinError }),
] as const;

export type BranchSeenResult = typeof BranchSeenSuccess.Type;
export type SeenNotice = typeof SeenNoticeSchema.Type;
