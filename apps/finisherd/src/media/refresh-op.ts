// Refresh through `asset.update` (6E plan Task 26, OD2a: there is no `asset.refresh` op). When an
// asset's original changed on disk at its own location, `refreshOp` points the asset at the
// file's new content: one `asset.update` with the asset's id and location unchanged and the
// fingerprint, content hash and probe fields of the file as it is now. Undo, rebase, merge and
// history are `asset.update`'s (its inverse restores the old fields). Tasks 27 (automatic, by
// `system:refresh`) and 28 (one click, by the person) call it; the author is theirs.
//
// - The caller names the fingerprint it saw. The head's asset must still carry it, else
//   `INVALID_REQUEST {asset, reason: changed}` and nothing is probed: another edit got there
//   first. The same holds at the commit: it is made only on the head that was read
//   (`expectRev`); a head that moved is read again, so a refresh is never committed over another.
// - The file is probed at the asset's current path (`probeFor`, as `asset.reprobe` probes it; a
//   catalogued library file through its catalogue's opener, a matte as a matte), as the caller's
//   principal when it names one (Task 28: a person's reach bounds what is read for them), else
//   as the server's own (Task 27, which refreshes only originals the server vetted). A file
//   whose fingerprint (or, for a `blake3:` record, whose content hash) is the record's is
//   `unchanged`, nothing committed.
// - A `legacy` asset (a schema-8 record upcast with its `fp1`, `legacy-relink.ts`) whose file
//   changed is refused before anything is read, `ASSET_CHANGED {reason: legacy}`: a client may
//   not write that root (fin-core `legacyRoot`), and the person points it at its file with
//   `fin asset update`, which roots it.
// - `asset.update`'s refusals (`ASSET_UPDATE_INVALID`, each with its `details.reason`) commit
//   nothing and come back as `{refused}` with the error unchanged, for Task 28's notice;
//   `sameContent` reads as `unchanged`. Any other error, or an unknown reason, fails the effect:
//   it is never a fallback.
// - Task 27 adds its own conditions on the new file (`accept`, after the probe, before the
//   commit): what it lists comes back as `{held}`, nothing committed.
import type { FinError, Principal, Probe } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import type { ChainProjects } from "../chain/resolve.ts";
import { ulid } from "../control/ulid.ts";
import type { CallMeta } from "../diagnostics.ts";
import { finError, toFinError } from "../errors.ts";
import { probeFor } from "../probe.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { headMoved } from "./hash-fill.ts";
import type { MediaProbeWorker } from "./probe-worker.ts";
import { asLocation, assetFile } from "./roots.ts";

/** The `asset.update` reasons a refresh falls back on (fin-core `ops/asset_update.rs`), `sameContent` aside. */
export const REFRESH_REFUSALS: ReadonlySet<string> = new Set(["tooShort", "frameRateChanged", "layoutChanged", "streamsMissing", "kindChanged", "fontPinned", "slotsMissing"]);

/** The probe fields an `asset.update` carries; one the probe lacks is cleared, as the file has none. */
export const PROBE_FIELDS = ["duration", "video", "audio", "image", "lottie", "font", "lut"] as const;

/** How many times a commit is tried again on a head that moved under it. */
const HEAD_TRIES = 3;

/**
 * The server's own principal for the probe: every project, and every library through its
 * catalogue's opener (`library.read`). It authorizes nothing else; the commit is the caller's.
 */
const REFRESH_PRINCIPAL: Principal = Object.freeze({ kind: "local", id: "system:refresh", scopes: ["library.read"] as const, projects: "*", branches: "*", human: false });

export interface RefreshRequest {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  /** The fingerprint the caller saw the asset with: the refresh is refused if the record moved on. */
  readonly fingerprint: string;
  /** The transaction's author: `system:refresh` (Task 27) or the person (Task 28). */
  readonly author: string;
  /** Whose reach the probe is opened with (Task 28's person); the server's own when absent (module docs). */
  readonly principal?: Principal | undefined;
  /** The commit's call meta (its actor); the server's own when absent. */
  readonly meta?: CallMeta | undefined;
  /**
   * Task 27's own conditions on the new file, asked after the probe and before the commit, with
   * the asset's record and the path probed: what it lists holds the refresh (`{held}`), and
   * nothing is committed. Absent: every file `asset.update` takes.
   */
  readonly accept?: ((probed: Probe, record: AssetRecord, path: string) => Promise<ReadonlyArray<RefreshHeld>>) | undefined;
  /** Task 28: the commit is only planned (`tx.commit {dryRun}`): `{planned}` or `{refused}`, nothing written. */
  readonly dryRun?: boolean | undefined;
  /** Task 27: the canonical path to probe (the vetted row's), in place of the one the record's location leads to now. */
  readonly path?: string | undefined;
}

/** Why a refresh was held before its commit (Task 27's conditions), with what differs. */
export interface RefreshHeld {
  readonly reason: string;
  readonly details?: Readonly<Record<string, unknown>>;
}

export interface RefreshDeps {
  readonly registry: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "commit" | "dirOf" | "rootsOf">;
  readonly projects: ChainProjects;
  /** A file over the in-process probe limit is probed by a cold `media.probe` job (MEDIAIO-2 part 2). */
  readonly mediaProbes?: MediaProbeWorker;
}

/** What a refresh did: committed, nothing to do, or refused by `asset.update` (nothing committed). */
export type RefreshOutcome =
  | { readonly refreshed: true; readonly asset: string; readonly fingerprint: string; readonly rev: number; readonly txId: string; readonly probed: Probe; readonly path: string }
  | { readonly unchanged: true; readonly asset: string; readonly rev: number }
  | { readonly refused: FinError; readonly probed: Probe }
  | { readonly held: ReadonlyArray<RefreshHeld>; readonly fingerprint: string; readonly probed: Probe }
  /** `dryRun`: `asset.update` would take the file; nothing committed. */
  | { readonly planned: true; readonly asset: string; readonly probed: Probe };

/** An asset's record as a refresh reads it from the head. */
export interface AssetRecord {
  readonly kind?: string;
  readonly location?: unknown;
  readonly fingerprint?: string;
  readonly contentHash?: string;
  readonly duration?: string;
  readonly video?: { readonly rate?: string; readonly width?: number; readonly height?: number };
  readonly audio?: { readonly channels?: number; readonly sampleRate?: number };
}
type AssetJson = AssetRecord;

interface Head {
  readonly rev: number;
  readonly schemaVersion: number;
  readonly asset: AssetJson;
}

/** The head of `branch` and its asset, which must still carry the fingerprint the caller saw. */
function headOf(deps: RefreshDeps, req: RefreshRequest, branch: string): Effect.Effect<Head, FinError> {
  return Effect.gen(function* () {
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const project = (snap.project ?? {}) as { schemaVersion?: unknown; assets?: Record<string, AssetJson> };
    const assets = project.assets ?? {};
    const a = Object.hasOwn(assets, req.asset) ? assets[req.asset] : undefined;
    if (a === undefined) {
      return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${branch}`, { asset: req.asset, branch }, "use the id of an existing asset"));
    }
    // A location never moves alone (`asset.update` refuses the same fingerprint), so the
    // fingerprint also keeps the file probed the one at this asset's location.
    if (a.fingerprint !== req.fingerprint) {
      return yield* Effect.fail(
        finError("INVALID_REQUEST", `asset ${req.asset} changed since it was read`, { asset: req.asset, reason: "changed", expected: req.fingerprint, actual: a.fingerprint ?? null }, "read the asset again and refresh what it holds now"),
      );
    }
    if (typeof project.schemaVersion !== "number") {
      return yield* Effect.fail(finError("INTERNAL", "the branch head has no schemaVersion", { projectId: req.projectId, branch }));
    }
    return { rev: snap.rev, schemaVersion: project.schemaVersion, asset: a };
  });
}

/** The one `asset.update` pointing asset `id` (at `location`, unchanged) at the file `probed` found. */
export function refreshUpdate(id: string, location: unknown, probed: Probe): Record<string, unknown> {
  const op: Record<string, unknown> = { op: "asset.update", id, kind: probed.kind, location, fingerprint: probed.fingerprint };
  if (probed.contentHash !== undefined) op.contentHash = probed.contentHash;
  for (const f of PROBE_FIELDS) if (probed[f] != null) op[f] = probed[f];
  return op;
}

/** Whether `probed` is the file the record `a` names: its fingerprint, or a `blake3:` record's whole-file hash. */
const sameFile = (a: AssetJson, probed: Probe): boolean =>
  probed.fingerprint === a.fingerprint || (probed.contentHash !== undefined && (probed.contentHash === a.fingerprint || probed.contentHash === a.contentHash));

const reasonOf = (e: FinError): unknown => (e.details as { reason?: unknown } | null | undefined)?.reason;

/** `refreshOp`'s commit: refusals it falls back on become outcomes; every other error stays one. */
const refusal = (e: FinError): boolean => e.code === "ASSET_UPDATE_INVALID" && typeof reasonOf(e) === "string" && (REFRESH_REFUSALS.has(reasonOf(e) as string) || reasonOf(e) === "sameContent");

/**
 * Refreshes asset `req.asset` to its file as it is now (module docs). Errors: `BRANCH_NOT_FOUND`,
 * `ASSET_NOT_FOUND`, `INVALID_REQUEST {reason: changed}`, the probe's (`ASSET_UNREADABLE`,
 * `ORIGINALS_MISSING`, …) and the commit's other than the refusals it answers with.
 */
export function refreshOp(deps: RefreshDeps, req: RefreshRequest): Effect.Effect<RefreshOutcome, FinError> {
  return Effect.gen(function* () {
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch);
    let head = yield* headOf(deps, req, branch);
    if (asLocation(head.asset.location)?.root.kind === "legacy") {
      return yield* Effect.fail(
        finError("ASSET_CHANGED", `the file of asset ${req.asset} changed since it was added`, { asset: req.asset, reason: "legacy" }, `point the asset at its file: fin asset update ${req.asset} <path>`),
      );
    }
    const path = req.path ?? (yield* assetFile(deps.registry, req.projectId, req.asset, head.asset));
    const worker = deps.mediaProbes === undefined ? undefined : { probes: deps.mediaProbes };
    const probed: Probe = yield* probeFor(req.principal ?? REFRESH_PRINCIPAL, deps.projects, req.projectId, path, head.asset.kind === "matte" ? "matte" : undefined, undefined, worker);
    if (sameFile(head.asset, probed)) return { unchanged: true, asset: req.asset, rev: head.rev };
    const accept = req.accept;
    const held = accept === undefined ? [] : yield* Effect.tryPromise({ try: () => accept(probed, head.asset, path), catch: toFinError });
    if (held.length > 0) return { held, fingerprint: probed.fingerprint, probed };
    const op = refreshUpdate(req.asset, head.asset.location, probed);
    const meta: CallMeta = req.meta ?? { actor: { kind: "system" } };
    for (let attempt = 1; ; attempt++) {
      const tx = { txId: ulid(), author: req.author, branch, baseRev: head.rev, schemaVersion: head.schemaVersion, ops: [op] };
      const committed = deps.registry.commit(req.projectId, tx, undefined, { ...meta, expectRev: head.rev }, undefined, req.dryRun === true);
      const out: CommittedTx | FinError | "moved" = yield* committed.pipe(
        Effect.catchIf(refusal, (e) => Effect.succeed(e)),
        Effect.catchIf((e) => attempt < HEAD_TRIES && headMoved(e), () => Effect.succeed("moved" as const)),
      );
      if (out === "moved") {
        head = yield* headOf(deps, req, branch);
        continue;
      }
      // `sameContent` cannot meet a fresh probe (`sameFile` returned first); kept as nothing to do.
      if ("code" in out) return reasonOf(out) === "sameContent" ? { unchanged: true, asset: req.asset, rev: head.rev } : { refused: out, probed };
      if (req.dryRun === true) return { planned: true, asset: req.asset, probed };
      return { refreshed: true, asset: req.asset, fingerprint: probed.fingerprint, rev: out.rev, txId: out.tx.txId, probed, path };
    }
  });
}
