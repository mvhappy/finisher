// A plugin's transaction committed as its invoker's (sp8b Task 9; 8L Task 5, Decision 5):
// extracted from `command-run.ts` so a command's `CommandOut::Tx` and a file import's
// `FileResult::Import.tx` take the one path.
// - `checkOutcome`: the plugin's answer (a `CommandOut`) decoded by fin-node and, for a
//   transaction, built as `Tx {txId, baseRev, via, author: the invoker}` and checked by fin-core
//   against the held snapshot it read (`PLUGIN_TX_INVALID {problems}`; an answer that does not
//   decode is `PLUGIN_PROTOCOL`).
// - `commitTx`: the checked transaction committed through the chain's `tx.commit` as the live
//   invoker (`CommitAsInvoker`): its scopes, branch limits, write guard and author apply as to
//   any commit of the invoker's. It needs the `project:write` grant. `dryRun` takes the same
//   path and the store plans it, committing nothing. fin-core's `CONFLICT` is the outcome
//   `conflict`, with its details (arch D41, #634). A transaction with no ops is a no-op (spec 8
//   §24.4): it passes `tx.commit`'s every check as a commit would and is never written
//   (`HostCommit.empty`), answering like a dry run, `{outcome: data, rev, ops: []}`. A commit
//   past the snapshot's rev (`rev > baseRev + 1`) was rebased by fin-core.
// - The invoker's read cursor (arch D41, #303) travels with the commit (`HostCommit.seen`); a
//   person's own `seenRev` goes into the transaction, judged at `seenGeneration` (#690), else at
//   the pinned snapshot's.
import type { ErrorDetails, FinError } from "@finisher/contracts";
import type { CommittedTx, JobRights, PluginCommandRunResult, Tx } from "@finisher/core-types";
import { pluginCommandOutcome } from "@finisher/fin-node";
import { Effect } from "effect";
import type { RunAuthorization } from "../../agent/egress-authorization.ts";
import type { Generation } from "../../agent/read-cursors.ts";
import { finError } from "../../errors.ts";
import type { Pinned } from "./calls.ts";
import type { HostCommit } from "./commit-channel.ts";
import { requirePermission } from "./rights.ts";

/** A commit through the chain as the live invoker (`handlers.ts`); a dry run commits nothing. */
export type CommitAsInvoker = (projectId: string, tx: unknown, generation: unknown, opts: { readonly via: { readonly plugin: string; readonly command: string }; readonly dryRun: boolean; readonly empty?: boolean; readonly seen?: NonNullable<HostCommit["seen"]>; readonly authorized?: RunAuthorization }) => Effect.Effect<CommittedTx | { readonly dryRun: true }, FinError>;

/** Op kind (`op`, fin-core's wire name) → count. */
export function opCounts(ops: ReadonlyArray<unknown>): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const o of ops) {
    const k = (o as { op?: unknown } | null)?.op;
    if (typeof k === "string") counts[k] = (counts[k] ?? 0) + 1;
  }
  return counts;
}

export function txInvalid(name: string, problems: NonNullable<ErrorDetails["PLUGIN_TX_INVALID"]["problems"]>): FinError {
  return finError("PLUGIN_TX_INVALID", `the transaction ${name} returned is not valid`, { name, problems }, "The plugin proposed a change Finisher refuses: report it to the plugin's publisher.");
}

/** The fields the host gives the transaction (never the plugin's). */
export interface TxFields {
  readonly txId: string;
  readonly author: string;
  readonly branch: string;
  readonly baseRev: number;
  readonly via: { readonly plugin: string; readonly command: string };
}

/**
 * `out` (a `CommandOut`) decoded and, for a transaction, built on `fields` and checked by
 * fin-core against `pin` (the snapshot the plugin read): `data` as the plugin sent it, or the
 * checked `tx`. `name` is the command's, for the refusals.
 */
export function checkOutcome(name: string, pin: Pinned, out: unknown, fields: TxFields): Effect.Effect<{ readonly kind: "data"; readonly value: unknown } | { readonly kind: "tx"; readonly tx: Tx }, FinError> {
  return Effect.suspend(() => {
    const checked = pluginCommandOutcome(pin.json, out, fields, pin.seen);
    if (!checked.ok) {
      if ("protocol" in checked) return Effect.fail(finError("PLUGIN_PROTOCOL", `${name} returned something that is not a command result: ${checked.protocol}`, { name, error: checked.protocol }));
      return Effect.fail(txInvalid(name, [checked.invalid]));
    }
    return Effect.succeed(checked.kind === "data" ? { kind: "data" as const, value: checked.value } : { kind: "tx" as const, tx: checked.tx });
  });
}

export interface CommitTxArgs {
  readonly projectId: string;
  /** The checked transaction (`checkOutcome`). */
  readonly tx: Tx;
  /** The snapshot the plugin read: its rev is the transaction's base, its generation the commit's. */
  readonly pin: Pinned;
  readonly rights: JobRights;
  readonly via: TxFields["via"];
  readonly dryRun: boolean;
  /** An `agent` or `mcp` invoker's read cursor, read at invoke (`HostCommit.seen`). */
  readonly seenAt?: HostCommit["seen"];
  /** A person's own `seenRev` and the generation it was read at. */
  readonly seenRev?: number | null;
  readonly seenGeneration?: unknown;
  /**
   * The run's own authorization (8J Task 4 review, `egress-authorization.ts`): its egress rule
   * was decided for the run, so the commit is not asked about it again. Host-only.
   */
  readonly authorized?: RunAuthorization;
}

/** What a commit did: the run's answer, and the committed record when one was written (or the store answered one under its txId). */
export interface TxCommitted {
  readonly result: PluginCommandRunResult;
  readonly txId?: string;
  readonly record?: CommittedTx;
}

/** `a.tx` committed as the live invoker (module docs). */
export function commitTx(commit: CommitAsInvoker, a: CommitTxArgs): Effect.Effect<TxCommitted, FinError> {
  return Effect.gen(function* () {
    const denied = requirePermission(a.rights, "project:write");
    if (denied !== undefined) return yield* Effect.fail(denied);
    const { pin, dryRun } = a;
    const ops = a.tx.ops;
    // Nothing to commit: checked as the commit it would be, never written (no record, event
    // or audit row of one).
    const empty = ops.length === 0;
    // A person's `seenRev` is the transaction's own, read at the payload's generation (else
    // the pin's); a kept invoker's is stamped by the chain.
    const own = a.seenAt === undefined && a.seenRev != null;
    const sent = own ? { ...a.tx, seenRev: a.seenRev } : a.tx;
    const readAt = (a.seenGeneration ?? pin.generation) as Generation | undefined;
    const seenOpts = a.seenAt !== undefined ? { seen: a.seenAt } : own && readAt !== undefined ? { seenGeneration: readAt } : {};
    const committed = yield* commit(a.projectId, sent, pin.generation, { via: a.via, dryRun, ...(empty ? { empty } : {}), ...seenOpts, ...(a.authorized === undefined ? {} : { authorized: a.authorized }) }).pipe(
      Effect.map((c) => ({ c }) as const),
      // Only a CONFLICT is an outcome; HISTORY_REWOUND (a cursor of a rewound line) stays the RPC's error (#634).
      Effect.catchIf(
        (x) => x.code === "CONFLICT",
        (x) => Effect.succeed({ conflict: x } as const),
      ),
    );
    if ("conflict" in committed) {
      const details = committed.conflict.details;
      return { result: { outcome: "conflict", rev: pin.rev, ops, ...(details === undefined || details === null ? {} : { details }) } satisfies PluginCommandRunResult };
    }
    const c = committed.c;
    // A dry run's plan (or an empty transaction's `{dryRun: true}`): nothing was committed. The
    // plan's record goes with it: the store answers a txId already committed with that record
    // (`deduped`), which is not this transaction's plan.
    if (dryRun || "dryRun" in c) return { result: { outcome: "data", ...(dryRun ? { dryRun: true } : {}), rev: pin.rev, ops } satisfies PluginCommandRunResult, ...("tx" in c ? { record: c } : {}) };
    return { result: { outcome: c.rev === pin.rev + 1 ? "accepted" : "rebased", txId: c.tx.txId, rev: c.rev }, txId: c.tx.txId, record: c };
  });
}
