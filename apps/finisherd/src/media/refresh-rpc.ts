// `media.refresh` (6E plan Task 28, OD2b; payloads in contracts' `media-refresh.ts`): a person
// refreshes the changed originals of a branch, one asset or `all`, each by one `asset.update`
// through Task 26's `refreshOp` as the caller (its reach bounds the probe). A person accepts what
// failed only Task 27's trust conditions (no vetted row, an agent write place, an unconfined
// session, a link changed on the way, a declined fingerprint, an audio rate change).
// - `dryRun`: per asset, what differs (duration, frame rate, picture size, streams, channels,
//   audio rate), whether it would refresh on its own and, if not, why (Task 27's reasons), and
//   what `asset.update` would refuse (planned only: nothing is written).
// - A real call binds what the person saw: `expect` names each asset's new file fingerprint, and
//   every file is checked against it before anything commits (`INVALID_REQUEST {field: expect,
//   reason: changed | missing}`); a file that changes during the call is answered `changed` and
//   left as it is. A refresh moves the vetted row to the new file (`how: refresh`, by the person).
// - A refusal of `asset.update` commits nothing and keeps the old caches: the answer names the
//   reason as a notice and offers `relink` and `keep`; nothing changes until one is asked for.
//   `keep` declines the new fingerprint for any asset (`declined.ts`, Task 27 condition 7), so it
//   is not refreshed to on its own nor offered again; `relink` imports the file as a new asset and
//   repoints every item that showed the old one, in one commit (`relink-op.ts`, OD2d).
// - `undo` (owner, 2026-11-28): reverts the asset's latest automatic refresh still in effect, as
//   the person (`refresh-undo.ts`); one asset, never `all`, and `dryRun` lists what it would undo.
// - An agent session's or an MCP principal's call is refused (`SCOPE_DENIED {reason:
//   agentSession}`; sessions also by `SESSION_REFUSED_RPCS`).
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { personOnly } from "../agent/reach.ts";
import { Effect } from "effect";
import { canonicalPath } from "../chain/resolve.ts";
import type { CallMeta } from "../diagnostics.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { finError, toFinError } from "../errors.ts";
import { type AutoRefresh, fileHolds } from "./refresh.ts";
import { type AssetRecord, type RefreshDeps, type RefreshOutcome, refreshOp } from "./refresh-op.ts";
import { assetFile } from "./roots.ts";
import { fileIdOf, type VettedOriginals, vettedBy } from "./vetted.ts";
import type { DeclinedFiles } from "./declined.ts";
import { RELINK_REASONS, type RelinkOutcome, relinkable, relinkOp } from "./relink-op.ts";
import { undoRefresh } from "./refresh-undo.ts";

export interface MediaRefreshRequest {
  readonly projectId: string;
  readonly branch: string;
  readonly asset?: string | undefined;
  readonly all?: boolean | undefined;
  readonly expect?: ReadonlyArray<{ readonly asset: string; readonly fingerprint: string; readonly refreshTxId?: string | undefined }> | undefined;
  readonly dryRun?: boolean | undefined;
  readonly action?: "keep" | "relink" | "undo" | undefined;
  readonly author?: string | undefined;
}

export interface MediaRefreshDeps extends RefreshDeps {
  /** The log too: `undo` finds the refresh there (`refresh-undo.ts`). */
  readonly registry: RefreshDeps["registry"] & Pick<ProjectRegistryShape, "historyLog" | "snapshotAt" | "txGet">;
  readonly vetted?: Pick<VettedOriginals, "refreshed">;
  /** Where a keep is remembered (`declined.ts`); without it a keep is refused as unavailable. */
  readonly declined?: Pick<DeclinedFiles, "add">;
  readonly auto?: Pick<AutoRefresh, "reasonsFor" | "changedOn" | "forget">;
  /** The refresh aftermath's reconciles of the project done (`refresh-after.ts`): awaited before a call reads, and after an undo writes. */
  readonly settled?: (projectId: string) => Promise<void>;
}

/** One thing that differs, each side as text (contracts' `MediaRefreshDiffer`). */
export interface Differ {
  readonly what: string;
  readonly from: string;
  readonly to: string;
}

/** Why a refresh was held, its details as text (contracts' `MediaRefreshHold`). */
export interface Hold {
  readonly reason: string;
  readonly branch?: string;
  readonly fingerprint?: string;
  readonly code?: string;
  readonly from?: string;
  readonly to?: string;
}

/** What `asset.update` refused (contracts' `MediaRefreshRefusal`). */
export interface Refusal {
  readonly code: string;
  readonly reason: string;
  readonly notice: string;
  readonly actions: ReadonlyArray<"keep" | "relink">;
  readonly items?: ReadonlyArray<string>;
  readonly needed?: string;
  readonly got?: string;
  readonly what?: string;
  readonly from?: string;
  readonly to?: string;
}

/** One asset's answer (contracts' `MediaRefreshAsset`). */
export interface MediaRefreshAssetAnswer {
  readonly asset: string;
  readonly fingerprint: string;
  readonly to?: string;
  readonly differs?: ReadonlyArray<Differ>;
  readonly auto?: boolean;
  readonly holds?: ReadonlyArray<Hold>;
  readonly refusal?: Refusal;
  readonly refreshed?: { readonly txId: string; readonly rev: number };
  readonly relinkedTo?: { readonly asset: string; readonly txId: string; readonly rev: number; readonly items: ReadonlyArray<string> };
  readonly unchanged?: true;
  readonly kept?: boolean;
  readonly refreshUndone?: { readonly refreshTxId: string; readonly txId?: string; readonly rev?: number };
  readonly changed?: true;
  readonly error?: { readonly code: string; readonly message: string; readonly details?: Record<string, unknown> };
}

export interface MediaRefreshAnswer {
  readonly assets: ReadonlyArray<MediaRefreshAssetAnswer>;
  readonly dryRun?: boolean;
}

/** What a person may do about a refusal (OD2b): import it as a new asset and relink, or keep the old file. */
const ACTIONS = ["relink", "keep"] as const;

/** A value as text: a rational or a string as it is, a number in decimal, anything else as JSON. */
const text = (v: unknown): string => (v === null || v === undefined ? "none" : typeof v === "string" ? v : typeof v === "number" || typeof v === "boolean" ? String(v) : JSON.stringify(v));

/** What differs between the record and the file probed (the dry run's list), each side as text. */
export function differsOf(record: AssetRecord & { readonly duration?: unknown }, probed: Probe): Differ[] {
  const out: Differ[] = [];
  const put = (what: string, from: string, to: string) => {
    if (from !== to) out.push({ what, from, to });
  };
  const size = (v: { readonly width?: number; readonly height?: number } | undefined | null) => (v == null ? "none" : `${v.width}x${v.height}`);
  const streams = (v: unknown, a: unknown) => [...(v == null ? [] : ["video"]), ...(a == null ? [] : ["audio"])].join(",") || "none";
  put("duration", text(record.duration), text(probed.duration));
  put("frameRate", text(record.video?.rate), text(probed.video?.rate));
  put("size", size(record.video), size(probed.video));
  put("streams", streams(record.video, record.audio), streams(probed.video, probed.audio));
  put("channels", text(record.audio?.channels), text(probed.audio?.channels));
  put("sampleRate", text(record.audio?.sampleRate), text(probed.audio?.sampleRate));
  return out;
}

/** A held reason with its details as the contract's text fields. */
export function holdOf(r: { readonly reason: string; readonly details?: Readonly<Record<string, unknown>> }): Hold {
  const d = r.details ?? {};
  const str = (k: string) => (d[k] === undefined ? {} : { [k]: text(d[k]) });
  return { reason: r.reason, ...str("branch"), ...str("fingerprint"), ...str("code"), ...str("from"), ...str("to") };
}

const itemIds = (v: unknown): string[] => (Array.isArray(v) ? v.map((i) => (typeof i === "string" ? i : (i as { id?: unknown; item?: unknown } | null)?.id ?? (i as { item?: unknown } | null)?.item)).filter((i): i is string => typeof i === "string") : []);

/** The notice a refusal of `asset.update` names (OD2b). */
export function refusalNotice(reason: string, d: Record<string, unknown>): string {
  const change = `${text(d.from)} → ${text(d.to)}`;
  switch (reason) {
    case "tooShort": {
      const items = itemIds(d.items);
      return `the new file is too short for ${items.length === 1 ? "clip" : "clips"} ${items.join(", ")}`;
    }
    case "frameRateChanged":
      return `the frame rate changed ${change}`;
    case "layoutChanged":
      return `the ${d.what === "channelLayout" ? "channel layout" : String(d.what)} changed ${change}`;
    case "streamsMissing":
      return "a stream is missing from the new file";
    case "kindChanged":
      return "the new file is another kind of media";
    default:
      return `the new file cannot replace the old one (${reason})`;
  }
}

/** `asset.update`'s refusal; relink is offered only for a file's content and when every use repoints. */
function refusalOf(e: FinError, canRelink: boolean): Refusal {
  const d = (e.details ?? {}) as Record<string, unknown>;
  const reason = typeof d.reason === "string" ? d.reason : e.code;
  const str = (k: string) => (d[k] === undefined ? {} : { [k]: text(d[k]) });
  const items = itemIds(d.items);
  const actions = canRelink && RELINK_REASONS.has(reason) ? ACTIONS : (["keep"] as const);
  return { code: e.code, reason, notice: refusalNotice(reason, d), actions, ...(items.length === 0 ? {} : { items }), ...str("needed"), ...str("got"), ...str("what"), ...str("from"), ...str("to") };
}

/** Only a person confirms a file (review S2): an agent session, an MCP client or a plugin is refused. */
const refusedToAgents = (p: Principal): FinError => personOnly("media.refresh", p, "ask a person to run `fin asset refresh <asset>` (or `--all`)");

export function mediaRefresh(deps: MediaRefreshDeps, principal: Principal | undefined, meta: CallMeta | undefined, req: MediaRefreshRequest): Effect.Effect<MediaRefreshAnswer, FinError> {
  return Effect.gen(function* () {
    if (principal !== undefined && vettedBy(principal) !== "person") return yield* Effect.fail(refusedToAgents(principal));
    if (req.action === "keep" && req.dryRun === true) return yield* Effect.fail(finError("INVALID_REQUEST", "keep is a decision, not a dry run", { field: "action", reason: "dryRun" }, "run the dry run without --keep, then keep what it lists"));
    if (req.action === "relink" && req.dryRun === true) return yield* Effect.fail(finError("INVALID_REQUEST", "relink is a decision, not a dry run", { field: "action", reason: "dryRun" }, "run the dry run without --relink, then relink what it lists"));
    // What earlier records declined and moved is current (the aftermath reconciles after commit).
    const settle = Effect.promise(() => deps.settled?.(req.projectId).catch(() => undefined) ?? Promise.resolve());
    yield* settle;
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch);
    const author = req.author ?? (principal === undefined ? "local" : `${principal.kind}:${principal.id}`);
    if (req.action === "undo") {
      if (req.asset === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", "an undo names one asset", { field: "asset", reason: "missing" }, "pass the asset whose refresh to undo: fin asset refresh <asset> --undo"));
      const seen = req.expect?.find((e) => e.asset === req.asset);
      // A real undo binds what the dry run showed, as a refresh, a keep and a relink do.
      if (req.dryRun !== true && seen === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", `expect names nothing for asset ${req.asset}`, { field: "expect", reason: "missing", asset: req.asset }, "run fin asset refresh <asset> --undo --dry-run and pass what it lists"));
      const undone = yield* undoRefresh(deps, { projectId: req.projectId, branch, asset: req.asset, author, meta, dryRun: req.dryRun, expect: seen?.fingerprint, expectRefresh: seen?.refreshTxId });
      // The revert's decline and the vetted row's move are done when the call answers.
      if (req.dryRun !== true) yield* settle;
      return req.dryRun === true ? { assets: [undone], dryRun: true } : { assets: [undone] };
    }
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const records = ((snap.project ?? {}) as { assets?: Record<string, AssetRecord> }).assets ?? {};
    const assets = yield* assetsOf(deps, req, branch, records);
    const recordOf = (a: string) => records[a] as AssetRecord & { fingerprint: string };
    const expected = new Map((req.expect ?? []).map((e) => [e.asset, e.fingerprint]));
    if (req.dryRun !== true) yield* checkExpect(deps, req.projectId, assets, records, expected);
    if (req.action === "keep") {
      const declined = deps.declined;
      if (declined === undefined) return yield* Effect.fail(finError("SERVER_UNAVAILABLE", "a keep is not remembered here", { feature: "mediaRefresh" }));
      return {
        assets: assets.map((asset) => {
          const to = expected.get(asset)!;
          // Remembered for any asset, vetted or not (owner, 2026-11-27): never refreshed to on its own.
          declined.add(req.projectId, asset, to);
          deps.auto?.forget(req.projectId, branch, asset);
          return { asset, fingerprint: recordOf(asset).fingerprint, to, kept: true };
        }),
      };
    }
    if (req.action === "relink") {
      const out: MediaRefreshAssetAnswer[] = [];
      for (const asset of assets) {
        const r = yield* Effect.result(Effect.flatMap(relinkOp(deps, { projectId: req.projectId, branch, asset, expect: expected.get(asset)!, author, principal, meta }), (o) => Effect.tryPromise({ try: () => relinkAnswer(deps, req.projectId, branch, asset, recordOf(asset), o), catch: toFinError })));
        out.push(r._tag === "Success" ? r.success : { asset, fingerprint: recordOf(asset).fingerprint, error: { code: r.failure.code, message: r.failure.message, ...(r.failure.details == null ? {} : { details: { ...(r.failure.details as Record<string, unknown>) } }) } });
      }
      return { assets: out };
    }
    const out: MediaRefreshAssetAnswer[] = [];
    for (const asset of assets) {
      const record = recordOf(asset);
      const base = { projectId: req.projectId, branch, asset, fingerprint: record.fingerprint, author, principal, meta };
      // Each asset is answered on its own (review S1): one that fails is named, the others go on.
      const want = expected.get(asset);
      const one: Effect.Effect<MediaRefreshAssetAnswer, FinError> =
        req.dryRun === true
          ? Effect.flatMap(refreshOp(deps, { ...base, dryRun: true }), (o) => Effect.tryPromise({ try: () => dryAnswer(deps, req.projectId, branch, asset, record, o, relinkable(snap.project, asset, record.kind)), catch: toFinError }))
          : Effect.flatMap(refreshOp(deps, { ...base, accept: async (p) => (p.fingerprint === want ? [] : [{ reason: "changed" }]) }), (o) => Effect.tryPromise({ try: () => realAnswer(deps, req.projectId, branch, asset, record, principal, o, relinkable(snap.project, asset, record.kind)), catch: toFinError }));
      const r = yield* Effect.result(one);
      out.push(r._tag === "Success" ? r.success : { asset, fingerprint: record.fingerprint, error: { code: r.failure.code, message: r.failure.message, ...(r.failure.details == null ? {} : { details: { ...(r.failure.details as Record<string, unknown>) } }) } });
    }
    return req.dryRun === true ? { assets: out, dryRun: true } : { assets: out };
  });
}

/** The assets asked for: `asset` (it must exist), or every changed one with `all`. */
function assetsOf(deps: MediaRefreshDeps, req: MediaRefreshRequest, branch: string, records: Record<string, AssetRecord>): Effect.Effect<string[], FinError> {
  if (req.asset !== undefined) {
    if (!Object.hasOwn(records, req.asset) || typeof records[req.asset]!.fingerprint !== "string") {
      return Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${req.branch}`, { asset: req.asset, branch: req.branch }, "use the id of an existing asset"));
    }
    return Effect.succeed([req.asset]);
  }
  if (req.all !== true) return Effect.fail(finError("INVALID_REQUEST", "name an asset, or ask for all of them", { field: "asset", reason: "missing" }, "pass `asset`, or `all: true`"));
  // A real call of `all` refreshes what the person confirmed (`expect`): an asset that changed
  // only since the dry run was not shown, and one whose dry run failed has no `to` to confirm.
  if (req.dryRun !== true && req.expect !== undefined) {
    return Effect.succeed([...new Set(req.expect.map((e) => e.asset))].filter((a) => Object.hasOwn(records, a) && typeof records[a]!.fingerprint === "string"));
  }
  const auto = deps.auto;
  if (auto === undefined) return Effect.fail(finError("SERVER_UNAVAILABLE", "the refresh is not served here", { feature: "mediaRefresh" }));
  return Effect.tryPromise({ try: () => auto.changedOn(req.projectId, branch), catch: (e) => finError("INTERNAL", `the changed assets could not be listed: ${e instanceof Error ? e.message : String(e)}`, {}) });
}

/** Before anything commits: every asset's file is still the one the person saw (`expect`). */
function checkExpect(deps: MediaRefreshDeps, projectId: string, assets: ReadonlyArray<string>, records: Record<string, AssetRecord>, expected: ReadonlyMap<string, string>): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    for (const asset of assets) {
      const want = expected.get(asset);
      if (want === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", `expect names no fingerprint for asset ${asset}`, { field: "expect", reason: "missing", asset }, "run the dry run again and pass what it lists"));
      const path = yield* assetFile(deps.registry, projectId, asset, records[asset]);
      const same = yield* Effect.promise(() => fileHolds(path, want).catch(() => false));
      // A file that is gone "holds" any fingerprint: it is refused here as changed too.
      const there = yield* Effect.promise(() => fileIdOf(path).then((id) => id !== undefined));
      if (!same || !there) return yield* Effect.fail(finError("INVALID_REQUEST", `the file of asset ${asset} changed since it was shown`, { field: "expect", reason: "changed", asset }, "run the dry run again and confirm what it lists now"));
    }
  });
}

async function dryAnswer(deps: MediaRefreshDeps, projectId: string, branch: string, asset: string, record: AssetRecord & { fingerprint: string }, o: RefreshOutcome, canRelink: boolean): Promise<MediaRefreshAssetAnswer> {
  if ("unchanged" in o) return { asset, fingerprint: record.fingerprint, unchanged: true };
  if (!("probed" in o)) return { asset, fingerprint: record.fingerprint };
  const probed = o.probed;
  const reasons = deps.auto === undefined ? [{ reason: "unavailable" }] : await deps.auto.reasonsFor(projectId, branch, asset, record, probed);
  const common = { asset, fingerprint: record.fingerprint, to: probed.fingerprint, differs: differsOf(record, probed), holds: reasons.map(holdOf) };
  if ("refused" in o) return { ...common, auto: false, refusal: refusalOf(o.refused, canRelink) };
  return { ...common, auto: reasons.length === 0 };
}

async function realAnswer(deps: MediaRefreshDeps, projectId: string, branch: string, asset: string, record: AssetRecord & { fingerprint: string }, principal: Principal | undefined, o: RefreshOutcome, canRelink: boolean): Promise<MediaRefreshAssetAnswer> {
  const base = { asset, fingerprint: record.fingerprint };
  if ("unchanged" in o) return { ...base, unchanged: true };
  if ("held" in o) return { ...base, to: o.probed.fingerprint, changed: true };
  if ("refused" in o) return { ...base, to: o.probed.fingerprint, refusal: refusalOf(o.refused, canRelink) };
  if (!("refreshed" in o)) return base;
  // The person confirmed the file the server probed for them: the row moves to it.
  const path = await canonicalPath(o.path).catch(() => undefined);
  const fileId = path === undefined ? undefined : await fileIdOf(path);
  if (path !== undefined && fileId !== undefined) deps.vetted?.refreshed(projectId, asset, { path, fileId, fingerprint: o.fingerprint, by: "person" });
  deps.auto?.forget(projectId, branch, asset);
  return { ...base, to: o.fingerprint, refreshed: { txId: o.txId, rev: o.rev } };
}

async function relinkAnswer(deps: MediaRefreshDeps, projectId: string, branch: string, asset: string, record: AssetRecord & { fingerprint: string }, o: RelinkOutcome): Promise<MediaRefreshAssetAnswer> {
  const base = { asset, fingerprint: record.fingerprint, to: o.probed.fingerprint };
  if ("changed" in o) return { ...base, changed: true };
  // The person confirmed the file the server probed for them: the new asset is vetted.
  const path = await canonicalPath(o.path).catch(() => undefined);
  const fileId = path === undefined ? undefined : await fileIdOf(path);
  if (path !== undefined && fileId !== undefined) deps.vetted?.refreshed(projectId, o.relinked.asset, { path, fileId, fingerprint: o.probed.fingerprint, by: "person" });
  // The old asset now names a file it no longer holds: the person chose the new asset over it, so
  // its new fingerprint is declined (it is neither offered again nor refreshed to on its own).
  deps.declined?.add(projectId, asset, o.probed.fingerprint);
  deps.auto?.forget(projectId, branch, asset);
  return { ...base, relinkedTo: o.relinked };
}
