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
import { assetFile } from "./roots.ts";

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
    const path = yield* assetFile(deps.registry, req.projectId, req.asset, head.record);
    const worker = deps.mediaProbes === undefined ? undefined : { probes: deps.mediaProbes };
    const probed: Probe = yield* probeFor(req.principal, deps.projects, req.projectId, path, head.record.kind === "matte" ? "matte" : undefined, undefined, worker);
    if (probed.fingerprint !== req.expect) return { changed: true, probed };
    const add = { ...refreshUpdate(NEW, head.record.location, probed), op: "asset.add" };
    const meta: CallMeta = req.meta ?? { actor: { kind: "system" } };
    let at = head;
    for (let attempt = 1; ; attempt++) {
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
