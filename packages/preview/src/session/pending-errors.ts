// The pending queue's errors and the generation checks it makes (`pending.ts`, #321, arch D50):
// the codes it sends again after, and the `PENDING_DROPPED` and `HISTORY_REWOUND` it builds.
import type { ErrorDetails } from "@finisher/contracts";
import type { Generation } from "@finisher/core-types";
import { ERROR_CLASS } from "../generated/error-class.ts";
import { finError, isFinError, type FinErrorLike } from "./rpc.ts";

/** Codes a tx is sent again after (besides none, and an unknown one stamped `unavailable`). */
export const TRANSPORT = new Set(["SERVER_TIMEOUT", "ENGINE_CLOSED", "ENGINE_BUSY"]);

/** No answer that decides: the tx stays sent and goes again. */
export const transport = (e: unknown): boolean => !isFinError(e) || TRANSPORT.has(e.code) || (!Object.hasOwn(ERROR_CLASS, e.code) && e.class === "unavailable");

export const parseGeneration = (json: string | undefined): Generation | undefined => (json === undefined ? undefined : (JSON.parse(json) as Generation));
export const sameGeneration = (a: Generation | undefined, b: Generation | undefined): boolean => a !== undefined && b !== undefined && a.incarnation === b.incarnation && a.n === b.n;

/** `reason`: why a queued tx was dropped by a re-snapshot (`cause` the code that forced it) or a withdraw. */
export function dropped(reason: "resync" | "historyChanged" | "withdrawn", txId: string, cause?: string): FinErrorLike {
  const message =
    reason === "withdrawn"
      ? `the pending edit ${txId} was withdrawn before it was sent`
      : reason === "resync"
        ? `the branch was read again, so the pending edit ${txId} could not be kept: it was not sent`
        : `the branch's history changed, so the pending edit ${txId} was not sent`;
  const details = (cause === undefined ? { reason } : { reason, cause }) satisfies ErrorDetails["PENDING_DROPPED"];
  return finError("PENDING_DROPPED", message, details, reason === "withdrawn" ? undefined : "make the edit again on the branch as it is now");
}

/** What `tx.get` said of a sent edit on the new history: why it is not there. */
export type Absent = { readonly status: "setAside"; readonly setAside: { readonly reason: string; readonly origin: string } } | { readonly status: "unseen" } | { readonly status: "unknown"; readonly cause: string };

/**
 * A sent edit that crossed a rewind or rebuild and that `tx.get` does not find on the new history
 * (Fable ruling, 2026-11-27): no `rev`, as a rev of the lost history means nothing.
 */
export function rewound(branch: string, now: Generation | undefined, sent: Generation | undefined, absent: Absent): FinErrorLike {
  // The shape of fin-store's own refusal (finisherd's `rewoundAt`, which the page cannot import).
  const details = {
    branch,
    reason: "GENERATION",
    ...(now === undefined ? {} : { generation: now.n, incarnation: now.incarnation }),
    ...(sent === undefined ? {} : { expected: sent.n, expectedIncarnation: sent.incarnation }),
    ...absent,
  } satisfies ErrorDetails["HISTORY_REWOUND"];
  return finError("HISTORY_REWOUND", `the history of ${branch} the edit was sent to was rewound or rebuilt, and the edit is not in the new one`, details, `read ${branch} again and make the edit there`);
}

/** The error object `reject` decodes (`{code, message, details, fix?, class?}`). */
export const errorJson = (e: FinErrorLike): string =>
  JSON.stringify({ code: e.code, message: e.message ?? "", details: e.details ?? {}, ...(e.fix === undefined ? {} : { fix: e.fix }), ...(e.class === undefined ? {} : { class: e.class }) });
