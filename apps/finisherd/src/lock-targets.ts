// What a write locks (U2 stage 3 Task 10, `branch-locks.ts`): the branch a commit's tx names
// and the branches a history call changes or reads.
import type { HistoryOp, HistoryPayload } from "./history.ts";

const MAIN = "main";

/** A branch id (fin-core `branch::looks_like_id`: `br<n>`, `br<n>_<tag>`, any case). */
export const BRANCH_ID = /^br\d+(?:_[0-9a-hjkmnp-tv-z]{4})?$/i;

/** The branch reference a commit's tx names (`main` when it names none). */
export const txBranch = (tx: unknown): string => {
  const b = (tx as { branch?: unknown } | null)?.branch;
  return typeof b === "string" ? b : MAIN;
};

/**
 * The branches a history call changes or reads, to lock (U2 stage 3 Task 10): a merge, pick or
 * drop its target (`into`; a merge takes only its target's lease, spec 4 §4.9.3), a review plan
 * its target and source, the others their `branch`; a branch create none (its branch is new: no
 * other call can name it). `undefined` for `recover`, whose set is known only inside it: the
 * project lock.
 */
export function historyBranches(op: HistoryOp, payload: HistoryPayload): ReadonlyArray<string> | undefined {
  const s = (f: string): string[] => (typeof payload[f] === "string" ? [payload[f]] : []);
  switch (op) {
    case "recover":
      return undefined;
    case "branchCreate":
      return [];
    case "merge":
    case "cherryPick":
    case "drop":
    case "dropMany":
      return s("into");
    case "reviewPlan":
      return [...s("into"), ...s("from")];
    default:
      return s("branch");
  }
}
