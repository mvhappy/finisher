// `fin asset refresh <asset> --undo` (`media.refresh {action: undo}`; owner, 2026-11-28, the
// open question of 6E Task 29): a person reverts the latest automatic refresh of an asset that is
// still in effect on the branch. It writes a revert record by that person: the inverse
// `asset.update` (the asset's fields as the branch held them just before the refresh, read at the
// rev before it, `snapshotAt`; its location as it is), txId `refresh-undo-<ulid>.<asset>.<refresh txId>`
// (`refresh-after.ts`' `revertTxId`; only the server writes one: the registry refuses it from any
// other request, `reservedTxId`). The aftermath takes that record as an undo of the refresh, as
// for an undo on its own stack: the refreshed fingerprint declined, the vetted row back on the old
// one, its `refresh:<txId>` pins (media and analysis) released.
//
// The refresh is found in the branch's log, newest first (the aftermath's list holds only this
// run's): a `system:refresh` edit with an `asset.update` of the asset, neither undone (a later
// `undo` names it and no `redo` put that undo back) nor reverted (a later revert record names it,
// itself not undone). A second `--undo` so goes one refresh further back. What the asset held
// before it is the project at the refresh's rev less one, as the store rebuilds it at the current
// model: every op since the asset was added counts (`asset.reprobe`, `asset.hash`, …).
// - None, or a state before it the store can no longer rebuild (`REV_UNAVAILABLE`, after a
//   compaction): `INVALID_REQUEST {field: action, reason: nothingToUndo}`.
// - The asset's record no longer holds that refresh's fingerprint (something moved it on):
//   `INVALID_REQUEST {field: asset, reason: changed}`, nothing committed.
// - `expect` (required on a real call: `{field: expect, reason: missing}`): the record's
//   fingerprint and the refresh the dry run showed; either no longer so is `INVALID_REQUEST
//   {field: expect, reason: changed}`, nothing committed.
// - `dryRun`: what would be undone, planned (`tx.commit {dryRun}`), nothing written.
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import type { CallMeta } from "../diagnostics.ts";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { REFRESH_AUTHOR } from "./refresh.ts";
import { assetUpdates, revertedBy, revertTxId, serverRevert } from "./refresh-after.ts";
import { type AssetRecord, PROBE_FIELDS } from "./refresh-op.ts";

/** Records read per page of the log. */
const PAGE = 256;

export interface RefreshUndoDeps {
  readonly registry: Pick<ProjectRegistryShape, "snapshot" | "snapshotAt" | "commit" | "historyLog">;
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
  /** The refresh the person saw undone (the dry run's `refreshUndone.refreshTxId`): refused as changed if another is now the latest. */
  readonly expectRefresh?: string | undefined;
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

/** The refresh to undo, from the log of `branch` (module docs). */
function findRefresh(deps: RefreshUndoDeps, projectId: string, branch: string, asset: string): Effect.Effect<{ refresh: CommittedTx; to: string } | undefined, FinError> {
  return Effect.gen(function* () {
    const takenBack = new Set<string>();
    const redone = new Set<string>();
    const reverted = new Set<string>();
    let before: number | undefined;
    for (;;) {
      const page = yield* deps.registry.historyLog(projectId, branch, before, PAGE);
      const records = [...((page as { records?: CommittedTx[] }).records ?? [])].reverse();
      for (const c of records) {
        // A redo itself taken back puts nothing back.
        if (c.link?.kind === "redo" && !takenBack.has(c.tx.txId)) redone.add(c.link.redoes);
        if (c.link?.kind === "undo" && !redone.has(c.tx.txId)) for (const u of c.link.undoes) takenBack.add(u);
        // A revert of this asset's refresh (a forged one of another asset names none).
        const r = revertedBy(c);
        if (r !== undefined && r.asset === asset && !takenBack.has(c.tx.txId)) reverted.add(r.refresh);
        if (c.tx.author !== REFRESH_AUTHOR || (c.link !== undefined && c.link.kind !== "edit") || takenBack.has(c.tx.txId) || reverted.has(c.tx.txId)) continue;
        const u = assetUpdates(c).find((x) => x.asset === asset);
        if (u?.fingerprint !== undefined) return { refresh: c, to: u.fingerprint };
      }
      const oldest = records[records.length - 1];
      if (oldest === undefined || records.length < PAGE || oldest.rev <= 1) break;
      before = oldest.rev;
    }
    return undefined;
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
    if (req.expectRefresh !== undefined && req.expectRefresh !== refreshTxId) {
      return yield* Effect.fail(finError("INVALID_REQUEST", `the latest refresh of asset ${req.asset} is ${refreshTxId}, not the one shown`, { field: "expect", reason: "changed", asset: req.asset, txId: refreshTxId, expected: req.expectRefresh }, "run fin asset refresh --undo again and confirm what it lists now"));
    }
    if (record.fingerprint !== found.to) {
      return yield* Effect.fail(
        finError("INVALID_REQUEST", `asset ${req.asset} changed since its refresh ${refreshTxId}`, { field: "asset", reason: "changed", asset: req.asset, txId: refreshTxId, expected: found.to, actual: record.fingerprint }, "fin log shows what moved it; undo that first"),
      );
    }
    const prior = yield* deps.registry.snapshotAt(req.projectId, req.branch, found.refresh.rev - 1).pipe(Effect.catchIf((e) => e.code === "REV_UNAVAILABLE", () => Effect.succeed(undefined)));
    const b = ((prior?.project ?? {}) as { assets?: Record<string, Op> }).assets?.[req.asset];
    if (b === undefined || typeof b.fingerprint !== "string") return yield* Effect.fail(nothing(req.asset, ": what it held before can no longer be read"));
    const op: Op = { op: "asset.update", id: req.asset, kind: b.kind ?? record.kind, location: record.location, fingerprint: b.fingerprint };
    if (b.contentHash !== undefined) op.contentHash = b.contentHash;
    for (const f of PROBE_FIELDS) if (b[f] != null) op[f] = b[f];
    const txId = revertTxId(ulid(), req.asset, refreshTxId);
    // The one request the registry lets name a revert's txId (`reservedTxId`).
    const tx = serverRevert({ txId, author: req.author, branch: req.branch, baseRev: snap.rev, schemaVersion: project.schemaVersion as number, ops: [op] });
    const meta: CallMeta = { ...(req.meta ?? { actor: { kind: "system" } }), expectRev: snap.rev };
    const done = yield* deps.registry.commit(req.projectId, tx, undefined, meta, undefined, req.dryRun === true);
    const base = { asset: req.asset, fingerprint: record.fingerprint, to: b.fingerprint };
    return req.dryRun === true ? { ...base, refreshUndone: { refreshTxId } } : { ...base, refreshUndone: { refreshTxId, txId: done.tx.txId, rev: done.rev } };
  });
}
