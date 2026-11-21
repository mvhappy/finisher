// Branch and history calls (plan 4B Task 18): which engine call serves each RPC, how a payload
// becomes the engine's request JSON, and which records of a result are published to which hub.
import type { BranchCreated, CommittedTx, DropManyReport, Generation, HistoryResult, MergeReport, RecoverReport, ReviewPlan } from "@finisher/core-types";
import { blake3Hex, type Engine } from "@finisher/fin-node";
import type { Hubs } from "./hubs.ts";

/** The engine calls that take a request JSON and write (or, for `recover`, may). */
export type HistoryOp =
  | "branchCreate"
  | "branchSet"
  | "undo"
  | "redo"
  | "checkpoint"
  | "merge"
  | "cherryPick"
  | "revert"
  | "drop"
  // Internal (#375): a review's drops in one store transaction; no RPC names it.
  | "dropMany"
  | "recover"
  // A read (5E Decision 7): the change list a merge would make now. Under the commit lock like
  // the writes, so a review never plans against a write half made; it publishes nothing.
  | "reviewPlan";

/** What each call answers (the generated types; the RPC success schemas check them). */
export interface HistoryResults {
  readonly branchCreate: BranchCreated;
  readonly branchSet: CommittedTx;
  readonly undo: HistoryResult;
  readonly redo: HistoryResult;
  readonly checkpoint: CommittedTx;
  readonly merge: MergeReport;
  readonly cherryPick: HistoryResult;
  readonly revert: HistoryResult;
  readonly drop: CommittedTx;
  readonly dropMany: DropManyReport;
  readonly recover: RecoverReport;
  readonly reviewPlan: ReviewPlan;
}

/** An RPC payload of a history call: the project, `dryRun` and the request's own fields. */
export interface HistoryPayload {
  readonly projectId: string;
  readonly dryRun?: boolean | undefined;
  readonly [field: string]: unknown;
}

/** The engine's request: the RPC payload less the project (the field names are the same). */
export function requestJson(payload: object): string {
  const { projectId: _projectId, ...request } = payload as { projectId?: unknown };
  return JSON.stringify(request);
}

/** A call's actor (`actorFor(principal, headers)`) as the engine's `metaJson`: its `log.commit` actor. */
export function metaJson(meta: { readonly actor: object } | undefined): string | undefined {
  return meta === undefined ? undefined : JSON.stringify(meta);
}

/**
 * A registry write's `metaJson`: the call's meta, and `generations: true`, so the engine answers
 * `Written` (NODE-6): its usual answer with the generation of each branch it wrote on.
 */
export function writeMetaJson(meta: { readonly actor: object } | undefined): string {
  return JSON.stringify({ ...meta, generations: true });
}

/** A write's answer as the engine gives it with `writeMetaJson`. */
export interface Written<A> {
  readonly result: A;
  readonly generations: Readonly<Record<string, Generation>>;
}

/**
 * `history.drop` always carries an `argsHash` (5E Task 2 review): a client's own (`fin` sends one
 * for every write), else one made here from the request's fields, so a retry of a `txId` with
 * other arguments is `IDEM_KEY_REUSED`, never the first record's answer. The origin lists are
 * sorted first: the order they were named in is not part of the request.
 *
 * The hash made here is not `fin`'s: `fin drop` hashes its own command input (`args_hash` over
 * `[{cmd: "drop", args: {from, into, drops|undrops}}]`, `into` as given or the current branch, only the list it sends),
 * this one `{cmd: "drop", args: {from, into, drops, undrops}}` with both lists. They are never
 * compared with each other: each is checked only against a retry of the same txId, which comes
 * from the same client and so carries the same form. A txId `fin` used and a raw client retries
 * without a hash is `IDEM_KEY_REUSED`, never a second record (Task 5 review, N3).
 */
export function dropPayload<P extends { readonly argsHash?: string | undefined }>(
  payload: P & { readonly from: string; readonly into: string; readonly drops?: ReadonlyArray<string> | undefined; readonly undrops?: ReadonlyArray<string> | undefined },
): P {
  if (payload.argsHash !== undefined) return payload;
  const sorted = (l: ReadonlyArray<string> | undefined) => [...new Set(l ?? [])].sort();
  const args = { cmd: "drop", args: { from: payload.from, into: payload.into, drops: sorted(payload.drops), undrops: sorted(payload.undrops) } };
  return { ...payload, argsHash: `blake3:${blake3Hex(Buffer.from(JSON.stringify(args)))}` };
}

/** A history call; resolves to `Written` JSON (`reviewPlan`, a read, with no generations). */
export async function callEngine(engine: Engine, op: HistoryOp, payload: object, meta: { readonly actor: object } | undefined): Promise<string> {
  if (op === "reviewPlan") return `{"result":${await engine.reviewPlan(requestJson(payload))},"generations":{}}`;
  return engine[op](requestJson(payload), writeMetaJson(meta));
}

const isRecord = (v: unknown): v is CommittedTx =>
  typeof v === "object" && v !== null && "rev" in v && "tx" in v && "bindings" in v;

/**
 * Every record a result wrote: the bare `CommittedTx` (`branch.set`, `history.checkpoint`), a
 * `BranchCreated`'s `record`, or the `committed` list of a `HistoryResult`, `MergeReport`,
 * `DropManyReport` or `RecoverReport`.
 */
export function committedOf(result: unknown): ReadonlyArray<CommittedTx> {
  if (isRecord(result)) return [result];
  if (typeof result !== "object" || result === null) return [];
  const r = result as { record?: unknown; committed?: unknown };
  if (isRecord(r.record)) return [r.record];
  return Array.isArray(r.committed) ? r.committed.filter(isRecord) : [];
}

/**
 * Publishes a write's records, each to its own branch's hub with that branch's generation
 * (NODE-6), in rev order (a recovery writes `branch` records on several parents and copies on
 * the new branches; per branch the order is what matters), and hands each to `onPublished` (the
 * registry's `onCommitted`: a merge's or cherry-pick's records get proxies and pcm48 as a
 * commit's do, NODE-4). A dry run wrote nothing: the result says so (`dryRun`), or, for a bare
 * record, the request did. Resolves to the write's own answer.
 */
export function publishResult<A>(
  hubs: Hubs,
  projectId: string,
  written: Written<A>,
  requestedDry: boolean,
  onPublished?: (committed: CommittedTx) => void,
): A {
  const { result, generations } = written;
  const dry = (result as { dryRun?: unknown } | null)?.dryRun;
  if (dry === true || (dry === undefined && requestedDry)) return result;
  const records = [...committedOf(result)].sort((a, b) => a.rev - b.rev);
  for (const c of records) hubs.publishTx(projectId, c, Object.hasOwn(generations, c.tx.branch) ? generations[c.tx.branch] : undefined);
  for (const c of records) onPublished?.(c);
  return result;
}
