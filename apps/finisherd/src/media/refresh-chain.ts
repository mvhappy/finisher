// The automatic refreshes of an asset on a branch, read from the branch's log (6E Task 29; spec 6
// §31.2): the one reader both `fin asset refresh --undo` (`refresh-undo.ts`: the newest refresh in
// effect) and the aftermath (`refresh-after.ts`: pins, declines and the vetted row) use, so neither
// keeps a bookkeeping of its own that a restart or a chain of undos could lose.
//
// **A refresh on a branch** is one of its records with an `asset.update` of the asset: a
// `system:refresh` edit, or a merge or cherry-pick copy whose origin is one (followed through
// copies of copies, `txGet`). Each has the txId of that record on the branch's log, and its
// **root**: the `system:refresh` edit it is (or copies), with that edit's branch and rev.
//
// **In effect** comes from the records since the asset's `asset.add`, oldest first, each unit's
// effect on the refreshes (a refresh on or off) as fin-core's stacks pair them (`undo.rs`): a
// refresh, or a merge group holding copies of refreshes (its unit is the `mergeId`), puts them on;
// a person's revert (`refresh-revert.ts`) takes its refresh off; an `undo` applies the inverse of
// the units it names, a `redo` the inverse of its undo, and a `history.revert` the inverse of its
// merge group (an inverse runs its effects backwards, each flipped). A merge or cherry-pick copy
// of a person's revert, of an undo or of a redo does on this branch what its origin did on its
// own, by root: it takes off (or puts back) each refresh here with a root its origin took off
// (or put back), of the asset the origin names. So any chain of undos, redos, reverts and `fin
// undo --to` reads the same within a run, after a restart, and in either reader.
//
// **Read** only the asset's records (the registry's `assetLog`, fin-store's `log_of_asset`: the
// records whose stored record or diff names the asset, which every refresh, undo, redo, revert
// and copy of the asset does), a page of `PAGE` at a time from the head down (across the fork
// into the branch's ancestors), back to the asset's `asset.add` (an edit's, merge's or pick's:
// the inverse of a removal, in an undo, is no add; the store stops there too) or the log's start.
// A log with a gap (the store's `DB_ERROR` for one: `details.seq` expected and `found`, no
// `reason`; `isGap`) is not read: `complete: false`. Any other `DB_ERROR` (SQLite, decode, a lost
// connection, no snapshot) is the reader's error: the database is not known to need a rebuild.
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import type { ProjectRegistryShape } from "../projects.ts";
import { assetAdds, assetUpdates, revertedBy } from "./refresh-revert.ts";

/** The author of an automatic refresh (`refresh.ts` re-exports it; defined here so this module imports no refresh). */
export const REFRESH_AUTHOR = "system:refresh";
/** Records read per page of an asset's log. */
export const PAGE = 256;
/** How many records deep an origin is followed (copies of copies, an undo's units, a redo's undo). */
const ORIGIN_DEPTH = 4;

/** The `system:refresh` edit a refresh is or copies. */
export interface RefreshRoot {
  readonly txId: string;
  readonly branch: string;
  readonly rev: number;
}

/** One refresh of an asset on a branch, and whether it is in effect at the head read. */
export interface ChainRefresh {
  readonly txId: string;
  readonly rev: number;
  /** The fingerprint it moved the asset to. */
  readonly to: string;
  readonly inEffect: boolean;
  /** For a copy: the refresh it copies (followed through copies). */
  readonly root?: RefreshRoot | undefined;
}

export type ChainRegistry = Pick<ProjectRegistryShape, "assetLog" | "txGet">;

/** What a reading found: each asset's refreshes, oldest first; or why it could not read. */
export type Chains = { readonly complete: true; readonly chains: ReadonlyMap<string, ChainRefresh[]> } | { readonly complete: false; readonly why: "gap" };

/** An effect on the refreshes by root: root `root` (of `asset` alone, when named) on or off. */
export interface RootEffect {
  readonly root: string;
  readonly asset?: string | undefined;
  readonly on: boolean;
}

/** What an origin record is: a refresh (with its root), or what it does to refreshes by root. */
export type OriginOf = { readonly kind: "refresh"; readonly root: RefreshRoot } | { readonly kind: "effects"; readonly effects: ReadonlyArray<RootEffect> };

/** Whether `e` is the store's `DB_ERROR` for a log with a gap (fin-store's `check_contiguous`: `seq` and `found`, no `reason`). */
export function isGap(e: FinError): boolean {
  if (e.code !== "DB_ERROR" || typeof e.details !== "object" || e.details === null) return false;
  const d = e.details as Record<string, unknown>;
  return typeof d.seq === "number" && Object.hasOwn(d, "found") && !Object.hasOwn(d, "reason");
}

/** A `system:refresh` edit. */
export const isRefresh = (c: Pick<CommittedTx, "tx" | "link">): boolean => c.tx.author === REFRESH_AUTHOR && (c.link === undefined || c.link.kind === "edit");

/** The record a merge or cherry-pick copy copies. */
const originOf = (c: Pick<CommittedTx, "link">): string | undefined => (c.link?.kind === "merge" || c.link?.kind === "cherryPick" ? c.link.origin : undefined);

type Effects = ReadonlyArray<readonly [string, boolean]>;
/** The assets a record adds: an edit's, merge's or pick's (the inverse of a removal, in an undo or redo, is no add). */
const addsOf = (c: CommittedTx): string[] => (c.link === undefined || c.link.kind === "edit" || c.link.kind === "merge" || c.link.kind === "cherryPick" ? assetAdds(c) : []);
const inverse = (e: Effects): Effects => [...e].reverse().map(([r, on]) => [r, !on] as const);
const inverseRoots = (e: ReadonlyArray<RootEffect>): RootEffect[] => [...e].reverse().map((x) => ({ ...x, on: !x.on }));
const asEffects = (o: OriginOf): ReadonlyArray<RootEffect> => (o.kind === "refresh" ? [{ root: o.root.txId, on: true }] : o.effects);

/**
 * The refreshes of `asset` in `log` (a branch's records oldest first, from the asset's add on),
 * each with whether it is in effect after the last (module docs). `copies`: what the origin of each
 * merge and cherry-pick record among them is (`OriginOf`), when it is a refresh or does anything.
 */
export function refreshesOf(log: ReadonlyArray<CommittedTx>, asset: string, copies: ReadonlyMap<string, OriginOf> = new Map()): ChainRefresh[] {
  const units = new Map<string, Effects>();
  const on = new Map<string, boolean>();
  const found: Array<{ txId: string; rev: number; to: string; root?: RefreshRoot }> = [];
  const rootOf = new Map<string, string>();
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
      const origin = copy ? copies.get(c.tx.txId) : undefined;
      if (u !== undefined && (copy ? origin?.kind === "refresh" : isRefresh(c))) {
        const root = origin?.kind === "refresh" ? origin.root : undefined;
        found.push({ txId: c.tx.txId, rev: c.rev, to: u.fingerprint!, ...(root === undefined ? {} : { root }) });
        rootOf.set(c.tx.txId, root?.txId ?? c.tx.txId);
        apply(unit, [[c.tx.txId, true]]);
        continue;
      }
      if (origin?.kind === "effects") {
        // Each refresh here with that root, of this asset, flipped to what the origin made it (only one not so already).
        const e: Array<readonly [string, boolean]> = [];
        for (const x of origin.effects) {
          if (x.asset !== undefined && x.asset !== asset) continue;
          for (const f of found) if (rootOf.get(f.txId) === x.root && on.get(f.txId) === !x.on) e.push([f.txId, x.on]);
        }
        if (e.length > 0) apply(unit, e);
        continue;
      }
      const r = copy ? undefined : revertedBy(c);
      if (r !== undefined && r.asset === asset && on.get(r.refresh) === true) apply(unit, [[r.refresh, false]]);
    }
  }
  return found.map((f) => ({ ...f, inEffect: on.get(f.txId) === true }));
}

/** The records of `branch` naming `asset` through rev `through` (its head when absent), oldest first, from its `asset.add` (module docs). */
function readLog(registry: ChainRegistry, projectId: string, branch: string, through: number | undefined, asset: string): Effect.Effect<CommittedTx[], FinError> {
  return Effect.gen(function* () {
    const pages: CommittedTx[][] = [];
    let before = through === undefined ? undefined : through + 1;
    for (;;) {
      const page = yield* registry.assetLog(projectId, branch, asset, before, PAGE);
      const records = (page as { records?: CommittedTx[] }).records ?? [];
      pages.unshift(records);
      const oldest = records[0];
      if (records.some((c) => addsOf(c).includes(asset)) || oldest === undefined || records.length < PAGE || oldest.rev <= 1) break;
      before = oldest.rev;
    }
    const all = pages.flat();
    return all.slice(Math.max(all.findLastIndex((c) => addsOf(c).includes(asset)), 0));
  });
}

/**
 * What record `txId` is to the refreshes (`OriginOf`), followed through copies, an undo's units
 * and a redo's undo; `memo` keeps each answer read in full. `undefined` (and nothing kept) for a
 * record not known here, a failed read or one past `ORIGIN_DEPTH`.
 */
export function originEffect(registry: Pick<ChainRegistry, "txGet">, projectId: string, txId: string, memo: Map<string, OriginOf>, depth = 0): Effect.Effect<OriginOf | undefined> {
  return Effect.gen(function* () {
    const known = memo.get(txId);
    if (known !== undefined) return known;
    if (depth > ORIGIN_DEPTH) return undefined;
    const r = yield* registry.txGet(projectId, txId).pipe(Effect.orElseSucceed(() => null));
    const c = r === null || "setAside" in r ? undefined : (r as CommittedTx);
    if (c === undefined) return undefined;
    const next = (id: string) => originEffect(registry, projectId, id, memo, depth + 1);
    let out: OriginOf | undefined;
    const origin = originOf(c);
    const reverted = revertedBy(c);
    if (isRefresh(c)) out = { kind: "refresh", root: { txId: c.tx.txId, branch: c.tx.branch, rev: c.rev } };
    else if (origin !== undefined) out = yield* next(origin);
    else if (reverted !== undefined) {
      const of = yield* next(reverted.refresh);
      out = of === undefined ? undefined : { kind: "effects", effects: of.kind === "refresh" ? [{ root: of.root.txId, asset: reverted.asset, on: false }] : [] };
    } else if (c.link?.kind === "undo") {
      // Each unit it undoes, newest first; a unit not a record here (a merge group's id) does nothing known.
      const effects: RootEffect[] = [];
      for (const u of [...c.link.undoes].reverse()) {
        const of = yield* next(u);
        if (of === undefined) {
          const exists = yield* registry.txGet(projectId, u).pipe(Effect.orElseSucceed(() => undefined));
          if (exists !== null) return undefined;
          continue;
        }
        effects.push(...asEffects(of));
      }
      out = { kind: "effects", effects: inverseRoots(effects) };
    } else if (c.link?.kind === "redo") {
      const of = yield* next(c.link.redoes);
      out = of === undefined ? undefined : { kind: "effects", effects: inverseRoots(asEffects(of)) };
    } else out = { kind: "effects", effects: [] };
    if (out !== undefined) memo.set(txId, out);
    return out;
  });
}

/**
 * The refreshes of each of `assets` on `branch`, read through rev `through` (module docs).
 * `memo`: what each origin txId is (`originEffect`), kept across readings by the caller.
 */
export function readChains(registry: ChainRegistry, projectId: string, branch: string, through: number | undefined, assets: ReadonlyArray<string>, memo = new Map<string, OriginOf>()): Effect.Effect<Chains, FinError> {
  return Effect.gen(function* () {
    const chains = new Map<string, ChainRefresh[]>();
    for (const asset of assets) {
      const read = yield* readLog(registry, projectId, branch, through, asset).pipe(
        Effect.map((records) => ({ records })),
        Effect.catchIf(isGap, () => Effect.succeed(undefined)),
      );
      if (read === undefined) return { complete: false, why: "gap" } as const;
      const copies = new Map<string, OriginOf>();
      for (const c of read.records) {
        const origin = originOf(c);
        if (origin === undefined) continue;
        const of = yield* originEffect(registry, projectId, origin, memo);
        if (of !== undefined) copies.set(c.tx.txId, of);
      }
      chains.set(asset, refreshesOf(read.records, asset, copies));
    }
    return { complete: true, chains } as const;
  });
}
