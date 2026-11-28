// The automatic refreshes of an asset on a branch, read from the branch's log (6E Task 29; spec 6
// §31.2): the one reader both `fin asset refresh --undo` (`refresh-undo.ts`: the newest refresh in
// effect) and the aftermath (`refresh-after.ts`: pins, declines and the vetted row) use, so neither
// keeps a bookkeeping of its own that a restart or a chain of undos could lose.
//
// **A refresh on a branch** is one of its records with an `asset.update` of the asset: a
// `system:refresh` edit, or a merge or cherry-pick copy whose origin is one (followed through
// copies of copies, `txGet`). Each has the txId of that record on the branch's log.
//
// **In effect** comes from the records since the asset's `asset.add`, oldest first, each unit's
// effect on the refreshes (a refresh on or off) as fin-core's stacks pair them (`undo.rs`): a
// refresh, or a merge group holding copies of refreshes (its unit is the `mergeId`), puts them on;
// a person's revert (`refresh-revert.ts`) takes its refresh off; an `undo` applies the inverse of
// the units it names, a `redo` the inverse of its undo, and a `history.revert` the inverse of its
// merge group (an inverse runs its effects backwards, each flipped). So any chain of undos, redos,
// reverts and `fin undo --to` reads the same within a run, after a restart, and in either reader.
//
// **Read** a page of 256 records at a time from the head down (`history.log`, which serves a
// child branch's ancestors below its fork too), stopping at each asset's `asset.add` (an edit's,
// merge's or pick's: the inverse of a removal, in an undo, is no add) or at the log's start. More
// than `MAX_PAGES` pages, or a log that stops short (a gap), is not read: `complete: false`.
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import type { ProjectRegistryShape } from "../projects.ts";
import { assetAdds, assetUpdates, revertedBy } from "./refresh-revert.ts";

/** The author of an automatic refresh (`refresh.ts`' `REFRESH_AUTHOR`, kept here so this module imports no refresh). */
export const REFRESH_AUTHOR = "system:refresh";
/** Records read per page of the log. */
export const PAGE = 256;
/** The most pages one reading takes (16384 records): past it the reading is incomplete. */
export const MAX_PAGES = 64;
/** How many copies deep an origin is followed. */
const COPY_DEPTH = 4;

/** One refresh of an asset on a branch, and whether it is in effect at the head read. */
export interface ChainRefresh {
  readonly txId: string;
  readonly rev: number;
  /** The fingerprint it moved the asset to. */
  readonly to: string;
  readonly inEffect: boolean;
}

export type ChainRegistry = Pick<ProjectRegistryShape, "historyLog" | "txGet">;

/** What a reading found: each asset's refreshes, oldest first; or why it could not read far enough. */
export type Chains = { readonly complete: true; readonly chains: ReadonlyMap<string, ChainRefresh[]> } | { readonly complete: false; readonly why: "cap" | "gap" };

/** A `system:refresh` edit. */
export const isRefresh = (c: Pick<CommittedTx, "tx" | "link">): boolean => c.tx.author === REFRESH_AUTHOR && (c.link === undefined || c.link.kind === "edit");

/** The record a merge or cherry-pick copy copies. */
const originOf = (c: Pick<CommittedTx, "link">): string | undefined => (c.link?.kind === "merge" || c.link?.kind === "cherryPick" ? c.link.origin : undefined);

type Effects = ReadonlyArray<readonly [string, boolean]>;
/** The assets a record adds: an edit's, merge's or pick's (the inverse of a removal, in an undo or redo, is no add). */
const addsOf = (c: CommittedTx): string[] => (c.link === undefined || c.link.kind === "edit" || c.link.kind === "merge" || c.link.kind === "cherryPick" ? assetAdds(c) : []);
const inverse = (e: Effects): Effects => [...e].reverse().map(([r, on]) => [r, !on] as const);

/**
 * The refreshes of `asset` in `log` (a branch's records oldest first, from the asset's add on),
 * each with whether it is in effect after the last (module docs). `copies`: the txIds of the merge
 * and cherry-pick records among them that copy a refresh.
 */
export function refreshesOf(log: ReadonlyArray<CommittedTx>, asset: string, copies: ReadonlySet<string> = new Set()): ChainRefresh[] {
  const units = new Map<string, Effects>();
  const on = new Map<string, boolean>();
  const found: Array<{ txId: string; rev: number; to: string }> = [];
  const apply = (unit: string, e: Effects) => {
    units.set(unit, [...(units.get(unit) ?? []), ...e]);
    for (const [r, v] of e) on.set(r, v);
  };
  for (const c of log) {
    const link = c.link;
    if (link?.kind === "undo") apply(c.tx.txId, inverse([...link.undoes].reverse().flatMap((u) => units.get(u) ?? [])));
    else if (link?.kind === "redo") apply(c.tx.txId, inverse(units.get(link.redoes) ?? []));
    else if (link?.kind === "revert") apply(c.tx.txId, inverse(units.get(link.reverts) ?? []));
    else if (link === undefined || link.kind === "edit" || link.kind === "merge" || link.kind === "cherryPick") {
      const unit = link?.kind === "merge" ? link.mergeId : c.tx.txId;
      const u = assetUpdates(c).find((x) => x.asset === asset && x.fingerprint !== undefined);
      const copy = link?.kind === "merge" || link?.kind === "cherryPick";
      if (u !== undefined && (copy ? copies.has(c.tx.txId) : isRefresh(c))) {
        found.push({ txId: c.tx.txId, rev: c.rev, to: u.fingerprint! });
        apply(unit, [[c.tx.txId, true]]);
        continue;
      }
      const r = copy ? undefined : revertedBy(c);
      if (r !== undefined && r.asset === asset && on.has(r.refresh)) apply(unit, [[r.refresh, false]]);
    }
  }
  return found.map((f) => ({ ...f, inEffect: on.get(f.txId) === true }));
}

/** The records of `branch` through rev `through` (its head when absent), oldest first, back to the `asset.add` of each of `assets` (module docs). */
function readLog(registry: ChainRegistry, projectId: string, branch: string, through: number | undefined, assets: ReadonlySet<string>): Effect.Effect<{ records: CommittedTx[] } | { why: "cap" | "gap" }, FinError> {
  return Effect.gen(function* () {
    const left = new Set(assets);
    const pages: CommittedTx[][] = [];
    let before = through === undefined ? undefined : through + 1;
    for (let n = 0; n < MAX_PAGES; n++) {
      const page = yield* registry.historyLog(projectId, branch, before, PAGE);
      const records = (page as { records?: CommittedTx[] }).records ?? [];
      pages.unshift(records);
      for (const c of records) for (const a of addsOf(c)) left.delete(a);
      const oldest = records[0];
      if (left.size === 0 || oldest === undefined || oldest.rev <= 1) return { records: pages.flat() };
      if (records.length < PAGE) return { why: "gap" as const };
      before = oldest.rev;
    }
    return { why: "cap" as const };
  });
}

/** Whether record `txId` is a refresh, or a copy (of a copy …) of one; `memo` keeps each answer. */
function copiesRefresh(registry: ChainRegistry, projectId: string, txId: string, memo: Map<string, boolean>, depth = 0): Effect.Effect<boolean> {
  return Effect.gen(function* () {
    const known = memo.get(txId);
    if (known !== undefined) return known;
    const r = yield* registry.txGet(projectId, txId).pipe(Effect.orElseSucceed(() => null));
    const c = r === null || "setAside" in r ? undefined : r;
    const origin = c === undefined ? undefined : originOf(c);
    const yes = c !== undefined && (isRefresh(c) || (origin !== undefined && depth < COPY_DEPTH && (yield* copiesRefresh(registry, projectId, origin, memo, depth + 1))));
    memo.set(txId, yes);
    return yes;
  });
}

/**
 * The refreshes of each of `assets` on `branch`, read through rev `through` (module docs).
 * `memo`: what each origin txId was (a refresh or not), kept across readings by the caller.
 */
export function readChains(registry: ChainRegistry, projectId: string, branch: string, through: number | undefined, assets: ReadonlyArray<string>, memo = new Map<string, boolean>()): Effect.Effect<Chains, FinError> {
  return Effect.gen(function* () {
    const read = yield* readLog(registry, projectId, branch, through, new Set(assets));
    if ("why" in read) return { complete: false, why: read.why } as const;
    const copies = new Set<string>();
    for (const c of read.records) {
      const origin = originOf(c);
      if (origin !== undefined && assetUpdates(c).some((u) => assets.includes(u.asset)) && (yield* copiesRefresh(registry, projectId, origin, memo))) copies.add(c.tx.txId);
    }
    const chains = new Map<string, ChainRefresh[]>();
    for (const asset of assets) {
      const added = read.records.findLastIndex((c) => addsOf(c).includes(asset));
      chains.set(asset, refreshesOf(read.records.slice(Math.max(added, 0)), asset, copies));
    }
    return { complete: true, chains } as const;
  });
}
