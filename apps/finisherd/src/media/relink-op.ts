// "Import as a new asset and relink" (6E plan Task 28, OD2b, OD2d): when `asset.update` refuses a
// changed original (another frame rate, a layout, too short…), a person may keep both: the file as
// it is now becomes a new asset at the same location, and every item on the branch that showed the
// old one shows the new one, its id, range, effects and keyframes kept. One `tx.commit` by that
// person: `asset.add` of the probed file, then `item.relink` of each such item (fin-core's op,
// schema 14). A clip past the new file's end keeps its range (owner, 2026-11-28): evaluation warns
// `SOURCE_OUT_OF_RANGE`. The old asset stays as it was, so undo restores both.
// - The file is probed as the caller (its reach bounds what is read), and must still be the one the
//   person saw (`expect`): another file is `{changed}`, nothing committed.
// - An item fin-core will not repoint (a track whose stream the new file lacks, `TRACK_KIND_MISMATCH`;
//   a locked track) fails the whole commit: nothing changes, and the error is the caller's to show.
// - The commit is made on the head that was read (`expectRev`), tried again on a head that moved.
import type { FinError, Principal, Probe } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import type { CallMeta } from "../diagnostics.ts";
import { finError } from "../errors.ts";
import { probeFor } from "../probe.ts";
import { headMoved } from "./hash-fill.ts";
import { type AssetRecord, type RefreshDeps, refreshUpdate } from "./refresh-op.ts";
import { asLocation, assetFile } from "./roots.ts";

/** How many times the commit is tried again on a head that moved under it. */
const HEAD_TRIES = 3;
/** The item kinds `item.relink` repoints (fin-core): a clip and an image item. */
const RELINKABLE = new Set(["clip", "image"]);
/** The new asset's reference inside the transaction. */
const NEW = "$relinked";

export interface RelinkRequest {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  /** The new file's fingerprint the person saw. */
  readonly expect: string;
  readonly author: string;
  readonly principal?: Principal | undefined;
  readonly meta?: CallMeta | undefined;
}

export type RelinkOutcome =
  | { readonly relinked: { readonly asset: string; readonly txId: string; readonly rev: number; readonly items: ReadonlyArray<string> }; readonly probed: Probe; readonly path: string }
  | { readonly changed: true; readonly probed: Probe };

interface ItemJson {
  readonly id?: string;
  readonly kind?: string;
  readonly asset?: string;
}

/** The `asset.update` refusals relink answers (OD2b): the file's content, not its kind or its pins. */
export const RELINK_REASONS: ReadonlySet<string> = new Set(["tooShort", "frameRateChanged", "layoutChanged", "streamsMissing"]);
/** The asset kinds whose items `item.relink` repoints (a clip's media, an image item's picture). */
const RELINK_KINDS: ReadonlySet<string> = new Set(["media", "image", "svg"]);

/**
 * Whether every use of `asset` in `project` is one `item.relink` repoints (review of the wiring,
 * B1): at least one clip or image item shows it, and nothing else names it (an effect's `{asset}`
 * param such as a LUT, a mask's matte, a graphic's slot, a pin: any `asset`/`matte` value outside
 * the assets map and those items' own `asset`).
 */
export function relinkable(project: unknown, asset: string, kind: string | undefined): boolean {
  if (kind === undefined || !RELINK_KINDS.has(kind)) return false;
  const items = itemsShowing(project, asset).length;
  if (items === 0) return false;
  return usesOf(project, asset) === items;
}

/** Every `asset` or `matte` value naming `asset` in `project`, outside the assets map. */
function usesOf(project: unknown, asset: string): number {
  let n = 0;
  const walk = (v: unknown, top: boolean): void => {
    if (Array.isArray(v)) for (const x of v) walk(x, false);
    else if (v !== null && typeof v === "object") {
      for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
        if (top && k === "assets") continue;
        if ((k === "asset" || k === "matte") && x === asset) n += 1;
        else walk(x, false);
      }
    }
  };
  walk(project, true);
  return n;
}

/** The items of every timeline of `project` that show `asset` and `item.relink` repoints, in order. */
export function itemsShowing(project: unknown, asset: string): string[] {
  const out: string[] = [];
  const tls = (project as { timelines?: ReadonlyArray<{ tracks?: ReadonlyArray<{ items?: ReadonlyArray<ItemJson> }> }> } | null)?.timelines ?? [];
  for (const tl of tls) for (const tr of tl.tracks ?? []) for (const it of tr.items ?? []) if (it.asset === asset && typeof it.id === "string" && RELINKABLE.has(it.kind ?? "")) out.push(it.id);
  return out;
}

export function relinkOp(deps: RefreshDeps, req: RelinkRequest): Effect.Effect<RelinkOutcome, FinError> {
  return Effect.gen(function* () {
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch);
    const head = yield* headOf(deps, req, branch);
    // A schema-8 `legacy` root no client may write (fin-core `legacyRoot`): as `refreshOp` refuses it.
    if (asLocation(head.record.location)?.root.kind === "legacy") {
      return yield* Effect.fail(finError("ASSET_CHANGED", `the file of asset ${req.asset} changed since it was added`, { asset: req.asset, reason: "legacy" }, `point the asset at its file: fin asset update ${req.asset} <path>`));
    }
    if (!relinkable(head.project, req.asset, head.record.kind)) return yield* Effect.fail(notRelinkable(req.asset));
    const path = yield* assetFile(deps.registry, req.projectId, req.asset, head.record);
    const worker = deps.mediaProbes === undefined ? undefined : { probes: deps.mediaProbes };
    const probed: Probe = yield* probeFor(req.principal, deps.projects, req.projectId, path, head.record.kind === "matte" ? "matte" : undefined, undefined, worker);
    if (probed.fingerprint !== req.expect) return { changed: true, probed };
    // The new asset sits beside the one it stands in for (its bin).
    const bin = (head.record as { bin?: unknown }).bin;
    const add = { ...refreshUpdate(NEW, head.record.location, probed), op: "asset.add", ...(typeof bin === "string" ? { bin } : {}) };
    const meta: CallMeta = req.meta ?? { actor: { kind: "system" } };
    let at = head;
    for (let attempt = 1; ; attempt++) {
      if (!relinkable(at.project, req.asset, at.record.kind)) return yield* Effect.fail(notRelinkable(req.asset));
      const items = itemsShowing(at.project, req.asset);
      const ops = [add, ...items.map((item) => ({ op: "item.relink", item, asset: NEW }))];
      const tx = { txId: ulid(), author: req.author, branch, baseRev: at.rev, schemaVersion: at.schemaVersion, ops };
      const out: CommittedTx | "moved" = yield* deps.registry.commit(req.projectId, tx, undefined, { ...meta, expectRev: at.rev }).pipe(Effect.catchIf((e) => attempt < HEAD_TRIES && headMoved(e), () => Effect.succeed("moved" as const)));
      if (out === "moved") {
        at = yield* headOf(deps, req, branch);
        continue;
      }
      const asset = out.bindings[NEW];
      if (asset === undefined) return yield* Effect.fail(finError("INTERNAL", "the relink's new asset has no id", { asset: req.asset }));
      return { relinked: { asset, txId: out.tx.txId, rev: out.rev, items }, probed, path };
    }
  });
}

/** A relink that would leave a use of the asset on the old file, or repoint nothing. */
const notRelinkable = (asset: string): FinError =>
  finError("INVALID_REQUEST", `asset ${asset} is used where a relink cannot repoint it (a LUT, a matte, a graphic's slot, a pin) or by no clip or image`, { field: "action", reason: "notRelinkable", asset }, `keep the old file: fin asset refresh ${asset} --keep`);

interface Head {
  readonly rev: number;
  readonly schemaVersion: number;
  readonly project: unknown;
  readonly record: AssetRecord;
}

function headOf(deps: RefreshDeps, req: RelinkRequest, branch: string): Effect.Effect<Head, FinError> {
  return Effect.gen(function* () {
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const project = (snap.project ?? {}) as { schemaVersion?: unknown; assets?: Record<string, AssetRecord> };
    const assets = project.assets ?? {};
    const record = Object.hasOwn(assets, req.asset) ? assets[req.asset] : undefined;
    if (record === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${branch}`, { asset: req.asset, branch }, "use the id of an existing asset"));
    if (typeof project.schemaVersion !== "number") return yield* Effect.fail(finError("INTERNAL", "the branch head has no schemaVersion", { projectId: req.projectId, branch }));
    return { rev: snap.rev, schemaVersion: project.schemaVersion, project, record };
  });
}
