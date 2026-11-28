// `fin asset refresh <asset> --undo` (`media.refresh {action: undo}`; owner, 2026-11-28, the
// open question of 6E Task 29): a person reverts the latest automatic refresh of an asset that is
// still in effect on the branch. It writes a revert record by that person: the inverse
// `asset.update` (the asset's fields as the branch held them before the refresh, its location as
// it is), txId `refresh-undo-<ulid>.<refresh txId>` (`refresh-after.ts`' `revertTxId`). The
// aftermath takes that record as an undo of the refresh, as for an undo on its own stack: the
// refreshed fingerprint declined, the vetted row back on the old one, its `refresh:<txId>` pins
// (media and analysis) released.
//
// The refresh is found in the branch's log, newest first (the aftermath's list holds only this
// run's): a `system:refresh` edit with an `asset.update` of the asset, neither undone (a later
// `undo` names it and no `redo` put that undo back) nor reverted (a later revert record names it,
// itself not undone). A second `--undo` so goes one refresh further back. What the asset held
// before it is the newest older record with an `asset.add` or `asset.update` of the asset (an undo
// record's ops are the inverses it applied).
// - None: `INVALID_REQUEST {field: action, reason: nothingToUndo}`.
// - The asset's record no longer holds that refresh's fingerprint (something moved it on):
//   `INVALID_REQUEST {field: asset, reason: changed}`, nothing committed.
// - `expect` (the record's fingerprint the dry run showed) no longer the record's:
//   `INVALID_REQUEST {field: expect, reason: changed}`, nothing committed.
// - `dryRun`: what would be undone, planned (`tx.commit {dryRun}`), nothing written.
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import type { CallMeta } from "../diagnostics.ts";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { REFRESH_AUTHOR } from "./refresh.ts";
import { assetUpdates, revertedBy, revertTxId } from "./refresh-after.ts";
import { type AssetRecord, PROBE_FIELDS } from "./refresh-op.ts";

/** Records read per page of the log. */
const PAGE = 256;

export interface RefreshUndoDeps {
  readonly registry: Pick<ProjectRegistryShape, "snapshot" | "commit" | "historyLog">;
}

export interface RefreshUndoRequest {
  readonly projectId: string;
  /** The resolved branch id. */
  readonly branch: string;
  readonly asset: string;
  readonly author: string;
  readonly meta?: CallMeta | undefined;
  readonly dryRun?: boolean | undefined;
  /** The record's fingerprint the person saw (the dry run's `fingerprint`): refused as changed if it moved since. */
  readonly expect?: string | undefined;
}

/** What was (or, in a dry run, would be) undone: the refresh, and the revert record. */
export interface RefreshUndone {
  readonly asset: string;
  /** The record's fingerprint now (the refreshed file's). */
  readonly fingerprint: string;
  /** The fingerprint the asset goes back to. */
  readonly to: string;
  readonly refreshUndone: { readonly refreshTxId: string; readonly txId?: string; readonly rev?: number };
}

type Op = Record<string, unknown>;

/** The asset ops of `c` naming `asset` (an `asset.add` by its binding). */
function opsOf(c: CommittedTx, asset: string): Op[] {
  return (c.tx.ops as unknown as Op[]).filter((op) => typeof op.id === "string" && typeof op.op === "string" && op.op.startsWith("asset.") && (c.bindings[op.id] ?? op.id) === asset);
}

/** The refresh to undo and what the asset held before it, from the log of `branch` (module docs). */
function findRefresh(deps: RefreshUndoDeps, projectId: string, branch: string, asset: string): Effect.Effect<{ refresh: CommittedTx; to: string; before: Op | undefined } | undefined, FinError> {
  return Effect.gen(function* () {
    const takenBack = new Set<string>();
    const redone = new Set<string>();
    const reverted = new Set<string>();
    let refresh: { c: CommittedTx; to: string } | undefined;
    let before: number | undefined;
    for (;;) {
      const page = yield* deps.registry.historyLog(projectId, branch, before, PAGE);
      const records = [...((page as { records?: CommittedTx[] }).records ?? [])].reverse();
      for (const c of records) {
        if (refresh !== undefined) {
          const set = opsOf(c, asset).filter((op) => op.op === "asset.add" || op.op === "asset.update");
          if (set.length > 0) return { refresh: refresh.c, to: refresh.to, before: set[set.length - 1] };
          continue;
        }
        if (c.link?.kind === "redo") redone.add(c.link.redoes);
        if (c.link?.kind === "undo" && !redone.has(c.tx.txId)) for (const u of c.link.undoes) takenBack.add(u);
        const r = revertedBy(c);
        if (r !== undefined && !takenBack.has(c.tx.txId)) reverted.add(r);
        if (c.tx.author !== REFRESH_AUTHOR || (c.link !== undefined && c.link.kind !== "edit") || takenBack.has(c.tx.txId) || reverted.has(c.tx.txId)) continue;
        const u = assetUpdates(c).find((x) => x.asset === asset);
        if (u?.fingerprint !== undefined) refresh = { c, to: u.fingerprint };
      }
      const oldest = records[records.length - 1];
      if (oldest === undefined || records.length < PAGE || oldest.rev <= 1) break;
      before = oldest.rev;
    }
    return refresh === undefined ? undefined : { refresh: refresh.c, to: refresh.to, before: undefined };
  });
}

const nothing = (asset: string, why: string): FinError =>
  finError("INVALID_REQUEST", `asset ${asset} has no automatic refresh to undo${why}`, { field: "action", reason: "nothingToUndo", asset }, "fin log shows the asset's records; fin asset refresh lists what changed on disk");

/** Reverts the latest refresh of `req.asset` still in effect, as the person (module docs). */
export function undoRefresh(deps: RefreshUndoDeps, req: RefreshUndoRequest): Effect.Effect<RefreshUndone, FinError> {
  return Effect.gen(function* () {
    const snap = yield* deps.registry.snapshot(req.projectId, req.branch);
    const project = (snap.project ?? {}) as { schemaVersion?: number; assets?: Record<string, AssetRecord> };
    const record = project.assets?.[req.asset];
    if (record === undefined || typeof record.fingerprint !== "string") {
      return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${req.branch}`, { asset: req.asset, branch: req.branch }, "use the id of an existing asset"));
    }
    if (req.expect !== undefined && req.expect !== record.fingerprint) {
      return yield* Effect.fail(finError("INVALID_REQUEST", `asset ${req.asset} changed since it was shown`, { field: "expect", reason: "changed", asset: req.asset }, "run fin asset refresh --undo again and confirm what it lists now"));
    }
    const found = yield* findRefresh(deps, req.projectId, req.branch, req.asset);
    if (found === undefined) return yield* Effect.fail(nothing(req.asset, ""));
    const refreshTxId = found.refresh.tx.txId;
    if (record.fingerprint !== found.to) {
      return yield* Effect.fail(
        finError("INVALID_REQUEST", `asset ${req.asset} changed since its refresh ${refreshTxId}`, { field: "asset", reason: "changed", asset: req.asset, txId: refreshTxId, expected: found.to, actual: record.fingerprint }, "fin log shows what moved it; undo that first"),
      );
    }
    const b = found.before;
    if (b === undefined || typeof b.fingerprint !== "string") return yield* Effect.fail(nothing(req.asset, ": what it held before is not in the log"));
    const op: Op = { op: "asset.update", id: req.asset, kind: b.kind ?? record.kind, location: record.location, fingerprint: b.fingerprint };
    if (b.contentHash !== undefined) op.contentHash = b.contentHash;
    for (const f of PROBE_FIELDS) if (b[f] != null) op[f] = b[f];
    const txId = revertTxId(ulid(), refreshTxId);
    const tx = { txId, author: req.author, branch: req.branch, baseRev: snap.rev, schemaVersion: project.schemaVersion as number, ops: [op] };
    const meta: CallMeta = { ...(req.meta ?? { actor: { kind: "system" } }), expectRev: snap.rev };
    const done = yield* deps.registry.commit(req.projectId, tx, undefined, meta, undefined, req.dryRun === true);
    const base = { asset: req.asset, fingerprint: record.fingerprint, to: b.fingerprint };
    return req.dryRun === true ? { ...base, refreshUndone: { refreshTxId } } : { ...base, refreshUndone: { refreshTxId, txId: done.tx.txId, rev: done.rev } };
  });
}
