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
//   is not refreshed to on its own nor offered again; `relink` is not built yet (OD2d: `item.relink` follows).
// - An agent session's or an MCP principal's call is refused (`SCOPE_DENIED {reason:
//   agentSession}`; sessions also by `SESSION_REFUSED_RPCS`).
import { actsForAgent, type FinError, type Principal, type Probe } from "@finisher/contracts";
import { Effect } from "effect";
import { canonicalPath } from "../chain/resolve.ts";
import type { CallMeta } from "../diagnostics.ts";
import { finError, toFinError } from "../errors.ts";
import { type AutoRefresh, fileHolds } from "./refresh.ts";
import { type AssetRecord, type RefreshDeps, type RefreshOutcome, refreshOp } from "./refresh-op.ts";
import { assetFile } from "./roots.ts";
import { fileIdOf, type VettedOriginals, vettedBy } from "./vetted.ts";
import type { DeclinedFiles } from "./declined.ts";

export interface MediaRefreshRequest {
  readonly projectId: string;
  readonly branch: string;
  readonly asset?: string | undefined;
  readonly all?: boolean | undefined;
  readonly expect?: ReadonlyArray<{ readonly asset: string; readonly fingerprint: string }> | undefined;
  readonly dryRun?: boolean | undefined;
  readonly action?: "keep" | "relink" | undefined;
  readonly author?: string | undefined;
}

export interface MediaRefreshDeps extends RefreshDeps {
  readonly vetted?: Pick<VettedOriginals, "refreshed">;
  /** Where a keep is remembered (`declined.ts`); without it a keep is refused as unavailable. */
  readonly declined?: Pick<DeclinedFiles, "add">;
  readonly auto?: Pick<AutoRefresh, "reasonsFor" | "changedOn" | "forget">;
}

type Change = { readonly from: unknown; readonly to: unknown };
type Reason = { readonly reason: string; readonly details?: Record<string, unknown> };

/** One asset's answer (contracts' `MediaRefreshAsset`). */
export interface MediaRefreshAssetAnswer {
  readonly asset: string;
  readonly fingerprint: string;
  readonly to?: string;
  readonly differs?: Record<string, Change>;
  readonly auto?: boolean;
  readonly reasons?: ReadonlyArray<Reason>;
  readonly refused?: { readonly code: string; readonly reason: string; readonly details?: Record<string, unknown>; readonly notice: string; readonly actions: ReadonlyArray<"keep" | "relink"> };
  readonly refreshed?: { readonly txId: string; readonly rev: number };
  readonly unchanged?: true;
  readonly kept?: boolean;
  readonly changed?: true;
  readonly error?: { readonly code: string; readonly message: string; readonly details?: Record<string, unknown> };
}

export interface MediaRefreshAnswer {
  readonly assets: ReadonlyArray<MediaRefreshAssetAnswer>;
  readonly dryRun?: boolean;
}

/** What a person may do about a refusal: `relink` joins once `item.relink` lands (OD2d). */
const ACTIONS = ["keep"] as const;

/** What differs between the record and the file probed (the dry run's list). */
export function differsOf(record: AssetRecord & { readonly duration?: unknown }, probed: Probe): Record<string, Change> {
  const out: Record<string, Change> = {};
  const put = (k: string, from: unknown, to: unknown) => {
    if (JSON.stringify(from ?? null) !== JSON.stringify(to ?? null)) out[k] = { from: from ?? null, to: to ?? null };
  };
  put("duration", record.duration, probed.duration);
  put("frameRate", record.video?.rate, probed.video?.rate);
  put("size", record.video === undefined ? null : { width: record.video.width, height: record.video.height }, probed.video === undefined ? null : { width: probed.video.width, height: probed.video.height });
  put("streams", [...(record.video == null ? [] : ["video"]), ...(record.audio == null ? [] : ["audio"])], [...(probed.video == null ? [] : ["video"]), ...(probed.audio == null ? [] : ["audio"])]);
  put("channels", record.audio?.channels, probed.audio?.channels);
  put("sampleRate", record.audio?.sampleRate, probed.audio?.sampleRate);
  return out;
}

const itemIds = (v: unknown): string[] => (Array.isArray(v) ? v.map((i) => (typeof i === "string" ? i : (i as { id?: unknown; item?: unknown } | null)?.id ?? (i as { item?: unknown } | null)?.item)).filter((i): i is string => typeof i === "string") : []);

/** The notice a refusal of `asset.update` names (OD2b). */
export function refusalNotice(reason: string, d: Record<string, unknown>): string {
  const change = `${String(d.from)} → ${String(d.to)}`;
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

function refusedOf(e: FinError): NonNullable<MediaRefreshAssetAnswer["refused"]> {
  const details = (e.details ?? {}) as Record<string, unknown>;
  const reason = typeof details.reason === "string" ? details.reason : e.code;
  return { code: e.code, reason, details, notice: refusalNotice(reason, details), actions: ACTIONS };
}

/** Only a person confirms a file (review S2): an agent session, an MCP client or a plugin is refused. */
const refusedToAgents = (p: Principal): FinError =>
  finError("SCOPE_DENIED", "media.refresh is only for a person", { tag: "media.refresh", scopes: [], principal: p.kind, reason: actsForAgent(p) ? "agentSession" : "notAPerson" }, "ask a person to run `fin asset refresh <asset>` (or `--all`)");

export function mediaRefresh(deps: MediaRefreshDeps, principal: Principal | undefined, meta: CallMeta | undefined, req: MediaRefreshRequest): Effect.Effect<MediaRefreshAnswer, FinError> {
  return Effect.gen(function* () {
    if (principal !== undefined && vettedBy(principal) !== "person") return yield* Effect.fail(refusedToAgents(principal));
    if (req.action === "keep" && req.dryRun === true) return yield* Effect.fail(finError("INVALID_REQUEST", "keep is a decision, not a dry run", { field: "action", reason: "dryRun" }, "run the dry run without --keep, then keep what it lists"));
    if (req.action === "relink") {
      return yield* Effect.fail(finError("INVALID_REQUEST", "importing the file as a new asset and relinking its clips is not built yet", { field: "action", reason: "notYet" }, "keep the old file (`--keep`), or add the changed file as a new asset with `fin asset add` and use it in the timeline"));
    }
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch);
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const records = ((snap.project ?? {}) as { assets?: Record<string, AssetRecord> }).assets ?? {};
    const assets = yield* assetsOf(deps, req, branch, records);
    const recordOf = (a: string) => records[a] as AssetRecord & { fingerprint: string };
    const expected = new Map((req.expect ?? []).map((e) => [e.asset, e.fingerprint]));
    const author = req.author ?? (principal === undefined ? "local" : `${principal.kind}:${principal.id}`);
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
    const out: MediaRefreshAssetAnswer[] = [];
    for (const asset of assets) {
      const record = recordOf(asset);
      const base = { projectId: req.projectId, branch, asset, fingerprint: record.fingerprint, author, principal, meta };
      // Each asset is answered on its own (review S1): one that fails is named, the others go on.
      const want = expected.get(asset);
      const one: Effect.Effect<MediaRefreshAssetAnswer, FinError> =
        req.dryRun === true
          ? Effect.flatMap(refreshOp(deps, { ...base, dryRun: true }), (o) => Effect.tryPromise({ try: () => dryAnswer(deps, req.projectId, branch, asset, record, o), catch: toFinError }))
          : Effect.flatMap(refreshOp(deps, { ...base, accept: async (p) => (p.fingerprint === want ? [] : [{ reason: "changed" }]) }), (o) => Effect.tryPromise({ try: () => realAnswer(deps, req.projectId, branch, asset, record, principal, o), catch: toFinError }));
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

async function dryAnswer(deps: MediaRefreshDeps, projectId: string, branch: string, asset: string, record: AssetRecord & { fingerprint: string }, o: RefreshOutcome): Promise<MediaRefreshAssetAnswer> {
  if ("unchanged" in o) return { asset, fingerprint: record.fingerprint, unchanged: true };
  if (!("probed" in o)) return { asset, fingerprint: record.fingerprint };
  const probed = o.probed;
  const reasons = deps.auto === undefined ? [{ reason: "unavailable" }] : await deps.auto.reasonsFor(projectId, branch, asset, record, probed);
  const common = { asset, fingerprint: record.fingerprint, to: probed.fingerprint, differs: differsOf(record, probed), reasons: reasons.map((r) => ({ reason: r.reason, ...(r.details === undefined ? {} : { details: { ...r.details } }) })) };
  if ("refused" in o) return { ...common, auto: false, refused: refusedOf(o.refused) };
  return { ...common, auto: reasons.length === 0 };
}

async function realAnswer(deps: MediaRefreshDeps, projectId: string, branch: string, asset: string, record: AssetRecord & { fingerprint: string }, principal: Principal | undefined, o: RefreshOutcome): Promise<MediaRefreshAssetAnswer> {
  const base = { asset, fingerprint: record.fingerprint };
  if ("unchanged" in o) return { ...base, unchanged: true };
  if ("held" in o) return { ...base, to: o.probed.fingerprint, changed: true };
  if ("refused" in o) return { ...base, to: o.probed.fingerprint, refused: refusedOf(o.refused) };
  if (!("refreshed" in o)) return base;
  // The person confirmed the file the server probed for them: the row moves to it.
  const path = await canonicalPath(o.path).catch(() => undefined);
  const fileId = path === undefined ? undefined : await fileIdOf(path);
  if (path !== undefined && fileId !== undefined) deps.vetted?.refreshed(projectId, asset, { path, fileId, fingerprint: o.fingerprint, by: "person" });
  deps.auto?.forget(projectId, branch, asset);
  return { ...base, to: o.fingerprint, refreshed: { txId: o.txId, rev: o.rev } };
}
