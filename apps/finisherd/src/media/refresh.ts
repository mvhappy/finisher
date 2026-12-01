// Automatic refresh on vetted paths (6E plan Task 27, OD2, OD2c; spec 6 §26.7). When an asset's
// original changed on disk, the server points the asset at the file as it is now on its own, by
// one `asset.update` through Task 26's `refreshOp` (author `system:refresh`, its own `txId`), but
// only when **every** condition holds:
// 1. a vetted row (Task 25) whose fingerprint is the model's, and the asset's location still
//    leads to the row's canonical path on the row's device (a link changed on the way: no);
// 2. that path is outside every place an agent can write (`writeRoots`: every project's
//    `workspace/`, the server's session folders, the CLI sign-in stores);
// 3. no agent session ran unconfined since the row was vetted (`lastUnconfinedSessionAt`);
// 4. the new file, probed by the server (`refreshOp`), is a `media` asset of the same kind with the
//    same frame rate, the same streams (video, audio), channel count and audio rate (a picture
//    size change is `asset.update`'s to refuse: OD12 keeps the dimensions);
// 5–6. `asset.update`'s own checks pass (its `tooShort` is condition 5: every clip's source range
//    on every timeline of the branch; `refreshOp` answers a refusal, nothing committed);
// 7. the new fingerprint is not one a person declined (`declined.ts`, and the row's `declined`).
// It is never done on a protected branch (5E) nor on a branch in a live agent session's subtree.
// Any failed condition commits nothing and lists the asset (`listed`) with its reasons, for Task
// 28's one-click refresh; `refreshable` tells the export preflight whether a changed original
// would refresh on its own (`auto`), with a person's confirmation (`confirm`), or not (`no`).
//
// What asks: the export preflight (render facts with an original whose fingerprint is not the
// model's, `preflight.ts`, never inline: the refresh runs in the background and the next render
// sees the new rev), a media job that failed `ASSET_CHANGED` (`changedOfJob`, on its branch), and
// a background sweep of the project's vetted rows when it opens (`sweep`, on `main`, the branch
// every project has; one file at a time under the originals' limiter). Other branches are
// considered when they are next used. Runs of one project are serialised.
//
// The probe reads the vetted row's canonical path, not the path the location spells (a link on
// the way could be swapped between the checks and the probe), and the file must still be the one
// checked (device and inode) once it has been read. The row is one per asset (Task 25): once one
// branch refreshes it, another branch still on the old fingerprint has no vetted row for it and
// needs a person (Task 28).
import { open } from "node:fs/promises";
import path from "node:path";
import type { FinError, Probe } from "@finisher/contracts";
import { Effect } from "effect";
import { canonicalPath } from "../chain/resolve.ts";
import { toFinError } from "../errors.ts";
import { under } from "../mounts.ts";
import { fingerprintMatches } from "./asset-url.ts";
import { isBusy, ORIGINAL_FS } from "./original-fs.ts";
import { type AssetRecord, type RefreshDeps, type RefreshHeld, refreshOp } from "./refresh-op.ts";
import { REFRESH_AUTHOR } from "./refresh-chain.ts";
import { assetFile } from "./roots.ts";
import type { DeclinedFiles } from "./declined.ts";
import type { RefreshDone } from "./refresh-after.ts";
import { type FileId, fileIdOf, type UnconfinedSessions, type VettedOriginals, type VettedRow } from "./vetted.ts";

/** The author of an automatic refresh (defined once, in `refresh-chain.ts`). */
export { REFRESH_AUTHOR };
/** The branch the open's sweep considers. */
const OPEN_BRANCH = "main";

/** What a person could not take either (`asset.update` refuses the file): `refreshable: no`. */
const HARD: ReadonlySet<string> = new Set(["refused", "mediaKindChanged", "notMedia", "frameRateChanged", "streamsChanged", "channelLayoutChanged"]);

export interface AutoRefreshDeps extends RefreshDeps {
  readonly vetted: Pick<VettedOriginals, "get" | "list" | "refreshed">;
  /** What a person kept the old file over (Task 28, `declined.ts`), with the row's own `declined`. */
  readonly declined?: Pick<DeclinedFiles, "list">;
  readonly unconfined: Pick<UnconfinedSessions, "lastAt">;
  /** Every place an agent can write, canonical (module docs, condition 2). */
  readonly writeRoots: () => Promise<ReadonlyArray<string>>;
  /** The project's protected branch ids (5E policy). */
  readonly protectedBranches: (projectId: string) => ReadonlyArray<string>;
  /** Whether branch id `branch` lies in a live agent session's subtree. */
  readonly inSession: (projectId: string, branch: string) => Effect.Effect<boolean, FinError>;
  readonly log?: (message: string) => void;
  readonly clock?: () => number;
  /** Task 29: a refresh committed (its notice, the old content pinned: `refresh-after.ts`). */
  readonly refreshed?: (done: RefreshDone) => Promise<void> | void;
  /** Task 29: the refresh aftermath's reconciles of the project done (declined files and the vetted row current), awaited before each run. */
  readonly settled?: (projectId: string) => Promise<void>;
}

/** An asset a refresh did not take on its own, and why (Task 28 lists it). */
export interface Listed {
  readonly asset: string;
  readonly branch: string;
  /** The model's fingerprint when it was considered. */
  readonly fingerprint: string;
  readonly reasons: ReadonlyArray<RefreshHeld>;
  readonly at: number;
}

/** What considering one asset did. */
export type Considered =
  | { readonly asset: string; readonly refreshed: { readonly txId: string; readonly fingerprint: string; readonly rev: number } }
  | { readonly asset: string; readonly unchanged: true }
  /** A person kept the old file: its new file is not offered again (Task 28, OD2b). */
  | { readonly asset: string; readonly declined: true }
  | { readonly asset: string; readonly listed: ReadonlyArray<RefreshHeld> };

export type Refreshable = "auto" | "confirm" | "no";

const held = (reason: string, details?: Record<string, unknown>): RefreshHeld => (details === undefined ? { reason } : { reason, details });

/** Condition 4: the new file against the record (`media` only; a picture size change is `asset.update`'s). */
export function formatHeld(record: AssetRecord, probed: Probe): RefreshHeld[] {
  if (record.kind !== "media") return [held("notMedia", { kind: record.kind ?? null })];
  if (probed.kind !== record.kind) return [held("mediaKindChanged", { from: record.kind, to: probed.kind })];
  const out: RefreshHeld[] = [];
  const streams = (v: unknown, a: unknown) => [...(v == null ? [] : ["video"]), ...(a == null ? [] : ["audio"])];
  const from = streams(record.video, record.audio);
  const to = streams(probed.video, probed.audio);
  if (from.join() !== to.join()) out.push(held("streamsChanged", { from, to }));
  if (record.video != null && probed.video != null && record.video.rate !== probed.video.rate) out.push(held("frameRateChanged", { from: record.video.rate ?? null, to: probed.video.rate }));
  if (record.audio != null && probed.audio != null) {
    if (record.audio.channels !== probed.audio.channels) out.push(held("channelLayoutChanged", { from: record.audio.channels ?? null, to: probed.audio.channels }));
    if (record.audio.sampleRate !== probed.audio.sampleRate) out.push(held("audioRateChanged", { from: record.audio.sampleRate ?? null, to: probed.audio.sampleRate }));
  }
  return out;
}

const sep = { platform: process.platform, path };

/** What conditions 1–3 found: the row and the vetted file's identity, or why not. */
type Trust = { readonly held: ReadonlyArray<RefreshHeld> } | { readonly row: VettedRow; readonly ident: FileId };

/**
 * A media job that failed because an original's file is not the model's (`ASSET_CHANGED`, from
 * fin-node's `locate` or a job's own check): the project, branch and assets to consider.
 */
export function changedOfJob(job: { readonly kind: string; readonly params: unknown; readonly error?: { readonly code: string; readonly details?: unknown } | undefined }): { projectId: string; branch: string; assets: string[] } | undefined {
  if (!job.kind.startsWith("media.") || job.error?.code !== "ASSET_CHANGED") return undefined;
  const p = (job.params ?? {}) as { projectId?: unknown; branch?: unknown };
  if (typeof p.projectId !== "string") return undefined;
  const d = (job.error.details ?? {}) as { asset?: unknown; assets?: ReadonlyArray<{ asset?: unknown }> };
  const assets = [...new Set([d.asset, ...(Array.isArray(d.assets) ? d.assets.map((a) => a?.asset) : [])].filter((a): a is string => typeof a === "string"))];
  return assets.length === 0 ? undefined : { projectId: p.projectId, branch: typeof p.branch === "string" ? p.branch : OPEN_BRANCH, assets };
}

export class AutoRefresh {
  readonly #deps: AutoRefreshDeps;
  readonly #clock: () => number;
  readonly #log: (message: string) => void;
  /** Per project: `branch\0asset` → why it was not refreshed. */
  readonly #listed = new Map<string, Map<string, Listed>>();
  /** Per project: the run in flight, so runs of one project are serialised. */
  readonly #runs = new Map<string, Promise<unknown>>();

  constructor(deps: AutoRefreshDeps) {
    this.#deps = deps;
    this.#clock = deps.clock ?? Date.now;
    this.#log = deps.log ?? (() => undefined);
  }

  /**
   * Task 28's dry run: why the file `probed` (asset `asset`'s, on branch id `branch`) would not be
   * refreshed on its own; empty when it would. Never fails: what cannot be read is `unreadable`.
   */
  async reasonsFor(projectId: string, branch: string, asset: string, record: AssetRecord, probed: Probe): Promise<RefreshHeld[]> {
    const b = await Effect.runPromise(Effect.result(this.#branchHeld(projectId, branch)));
    if (b._tag === "Failure") return [held("unreadable", { code: b.failure.code })];
    if (b.success.length > 0) return b.success;
    const t = await this.#trust(projectId, asset, record, this.#rootsOnce()).catch((e: unknown) => ({ held: [held("unreadable", { code: toFinError(e).code })] }));
    if ("held" in t) return [...t.held];
    const out = formatHeld(record, probed);
    if (this.#declinedOf(projectId, asset).includes(probed.fingerprint)) out.push(held("declined", { fingerprint: probed.fingerprint }));
    return out;
  }

  /** The assets of branch id `branch` whose file no longer holds the record's fingerprint (`fin asset refresh --all`). */
  async changedOn(projectId: string, branch: string): Promise<string[]> {
    const snap = await Effect.runPromise(this.#deps.registry.snapshot(projectId, branch));
    const records = ((snap.project ?? {}) as { assets?: Record<string, AssetRecord> }).assets ?? {};
    const out: string[] = [];
    for (const [asset, record] of Object.entries(records)) {
      if (typeof record.fingerprint !== "string" || (await this.#fileHolds(projectId, asset, record))) continue;
      // A file a person kept the old one over is not offered again (Task 28).
      if (await this.#declinedNow(projectId, asset, record)) continue;
      out.push(asset);
    }
    return out;
  }

  /** The fingerprints a person declined for the asset: `declined_files` and the vetted row's own. */
  #declinedOf(projectId: string, asset: string): string[] {
    return [...new Set([...(this.#deps.declined?.list(projectId, asset) ?? []), ...(this.#deps.vetted.get(projectId, asset)?.declined ?? [])])];
  }

  /** Whether the asset's file now is one a person declined. */
  async #declinedNow(projectId: string, asset: string, record: AssetRecord): Promise<boolean> {
    const declined = this.#declinedOf(projectId, asset);
    if (declined.length === 0) return false;
    const file = await Effect.runPromise(Effect.result(assetFile(this.#deps.registry, projectId, asset, record)));
    if (file._tag === "Failure") return false;
    for (const d of declined) if (await fileHolds(file.success, d).catch(() => false)) return true;
    return false;
  }

  /** A person refreshed or kept the asset (Task 28): it is no longer listed. */
  forget(projectId: string, branch: string, asset: string): void {
    this.#forget(projectId, branch, asset);
  }

  /** The assets of `projectId` not refreshed on their own, with their reasons (Task 28). */
  listed(projectId: string): Listed[] {
    return [...(this.#listed.get(projectId)?.values() ?? [])];
  }

  /**
   * Considers `assets` on `branch` (module docs): each refreshed, unchanged or listed. Never fails:
   * an asset that could not be considered (a stalled volume, an unreadable file) is listed with
   * the error's code, and a project or branch that cannot be read is logged and answers nothing.
   * `fileChanged`: only the assets whose file no longer holds the model's fingerprint (a job's
   * `ASSET_CHANGED` may say the model moved under it, not the file: review of the fixes).
   */
  consider(projectId: string, branch: string, assets: ReadonlyArray<string>, opts: { readonly fileChanged?: boolean } = {}): Promise<Considered[]> {
    return this.#serial(projectId, () => this.#consider(projectId, branch, assets, opts.fileChanged === true));
  }

  /** The open's sweep (module docs): every vetted row whose file no longer holds its fingerprint, considered on `main`. */
  sweep(projectId: string): Promise<Considered[]> {
    return this.#serial(projectId, async () => {
      const changed: string[] = [];
      for (const row of this.#deps.vetted.list(projectId)) {
        try {
          if (!(await fileHolds(row.path, row.fingerprint))) changed.push(row.asset);
        } catch (e) {
          this.#log(`media: the refresh sweep could not read an original: ${e instanceof Error ? e.message : String(e)}`);
        }
      }
      return changed.length === 0 ? [] : this.#consider(projectId, OPEN_BRANCH, changed);
    });
  }

  /**
   * Whether each changed asset would refresh on its own (`auto`), with a person (`confirm`) or not
   * at all (`no`: the file was found unfit when it was last considered). No file is probed.
   */
  refreshable(projectId: string, branch: string, assets: ReadonlyArray<string>): Effect.Effect<Record<string, Refreshable>, FinError> {
    const self = this;
    return Effect.gen(function* () {
      const deps = self.#deps;
      const id = yield* deps.registry.resolveBranch(projectId, branch);
      const snap = yield* deps.registry.snapshot(projectId, id);
      const records = ((snap.project ?? {}) as { assets?: Record<string, AssetRecord> }).assets ?? {};
      const branchHeld = yield* self.#branchHeld(projectId, id);
      const roots = self.#rootsOnce();
      const out: Record<string, Refreshable> = {};
      for (const asset of assets) {
        const record = Object.hasOwn(records, asset) ? records[asset] : undefined;
        if (record === undefined) continue;
        const last = self.#listed.get(projectId)?.get(key(id, asset));
        if (last !== undefined && last.fingerprint === record.fingerprint && last.reasons.some((r) => HARD.has(r.reason))) {
          out[asset] = "no";
          continue;
        }
        const reasons = branchHeld.length > 0 ? branchHeld : yield* Effect.promise(() => self.#trust(projectId, asset, record, roots).then((t) => ("held" in t ? t.held : []), () => [held("unreadable")]));
        out[asset] = reasons.length === 0 ? "auto" : "confirm";
      }
      return out;
    });
  }

  #serial<T>(projectId: string, f: () => Promise<T>): Promise<T> {
    const before = this.#runs.get(projectId) ?? Promise.resolve();
    const settled = async () => {
      await this.#deps.settled?.(projectId).catch(() => undefined);
      return f();
    };
    const run = before.then(settled, settled);
    const tail = run.catch(() => undefined);
    this.#runs.set(projectId, tail);
    void tail.then(() => {
      if (this.#runs.get(projectId) === tail) this.#runs.delete(projectId);
    });
    return run;
  }

  /** The write places, read once for a run (each read resolves the CLI homes again). */
  #rootsOnce(): () => Promise<ReadonlyArray<string>> {
    let roots: Promise<ReadonlyArray<string>> | undefined;
    return () => (roots ??= this.#deps.writeRoots());
  }

  async #consider(projectId: string, branchRef: string, assets: ReadonlyArray<string>, fileChanged = false): Promise<Considered[]> {
    const deps = this.#deps;
    const read = await Effect.runPromise(
      Effect.result(
        Effect.gen({ self: this }, function* () {
          const branch = yield* deps.registry.resolveBranch(projectId, branchRef);
          const snap = yield* deps.registry.snapshot(projectId, branch);
          return { branch, records: ((snap.project ?? {}) as { assets?: Record<string, AssetRecord> }).assets ?? {}, branchHeld: yield* this.#branchHeld(projectId, branch) };
        }),
      ),
    );
    if (read._tag === "Failure") {
      this.#log(`media: the refresh of project ${projectId} could not read branch ${branchRef}: ${read.failure.code}`);
      return [];
    }
    const { branch, records, branchHeld } = read.success;
    const roots = this.#rootsOnce();
    const out: Considered[] = [];
    for (const asset of assets) {
      const record = Object.hasOwn(records, asset) ? records[asset] : undefined;
      if (record === undefined || typeof record.fingerprint !== "string") continue;
      if (fileChanged && (await this.#fileHolds(projectId, asset, record))) continue;
      const done = await this.#one(projectId, branch, asset, record, branchHeld, roots);
      if (done !== undefined) out.push(done);
    }
    return out;
  }

  /** Conditions in order, cheapest first; one asset's outcome (`undefined`: another edit got there first). */
  async #one(projectId: string, branch: string, asset: string, record: AssetRecord, branchHeld: ReadonlyArray<RefreshHeld>, roots: () => Promise<ReadonlyArray<string>>): Promise<Considered | undefined> {
    const fingerprint = record.fingerprint as string;
    const list = (reasons: ReadonlyArray<RefreshHeld>): Considered => {
      this.#note(projectId, { asset, branch, fingerprint, reasons, at: this.#clock() });
      return { asset, listed: reasons };
    };
    if (branchHeld.length > 0) return list(branchHeld);
    // A file a person kept the old one over is never refreshed to nor listed again, vetted or not (Task 28).
    if (await this.#declinedNow(projectId, asset, record).catch(() => false)) return { asset, declined: true };
    let trust: Trust;
    try {
      trust = await this.#trust(projectId, asset, record, roots);
    } catch (e) {
      return list([held("unreadable", { code: toFinError(e).code })]);
    }
    if ("held" in trust) return list(trust.held);
    const { row, ident } = trust;
    // The vetted path itself is probed (canonical: no link on it to swap, and none of its folders
    // an agent writes, condition 2), and must still be the file checked (device and inode) once
    // the probe has read it (review B1).
    const accept = async (probed: Probe, rec: AssetRecord): Promise<RefreshHeld[]> => {
      const now = await canonicalPath(row.path).catch(() => undefined);
      const id = now === row.path ? await fileIdOf(row.path) : undefined;
      if (id === undefined || id.dev !== ident.dev || id.ino !== ident.ino) return [held("linkChanged", { during: "probe" })];
      const h = formatHeld(rec, probed);
      if (this.#declinedOf(projectId, asset).includes(probed.fingerprint)) h.push(held("declined", { fingerprint: probed.fingerprint }));
      return h;
    };
    const ran = await Effect.runPromise(Effect.result(refreshOp(this.#deps, { projectId, branch, asset, fingerprint, author: REFRESH_AUTHOR, path: row.path, accept })));
    if (ran._tag === "Failure") {
      const e = ran.failure;
      const d = (e.details ?? {}) as { reason?: unknown };
      // Another edit moved the asset on since it was read: it is considered again when next used.
      if (e.code === "INVALID_REQUEST" && d.reason === "changed") return undefined;
      return list([held("unreadable", { code: e.code })]);
    }
    const o = ran.success;
    // Declined by a person: not listed again, the notice is not repeated (Task 28).
    if ("held" in o && o.held.some((h) => h.reason === "declined")) return { asset, declined: true };
    if ("held" in o) return list(o.held);
    if ("refused" in o) return list([held("refused", { code: o.refused.code, ...((o.refused.details ?? {}) as Record<string, unknown>) })]);
    this.#forget(projectId, branch, asset);
    if ("unchanged" in o) return { asset, unchanged: true };
    if (!("refreshed" in o)) return undefined;
    // The row moves to the new file (`how: refresh`): its path, and the identity the probe read.
    this.#deps.vetted.refreshed(projectId, asset, { path: row.path, fileId: ident, fingerprint: o.fingerprint, by: "system" });
    await Promise.resolve(this.#deps.refreshed?.({ projectId, branch, asset, txId: o.txId, from: fingerprint, to: o.fingerprint, fromDuration: record.duration, toDuration: o.probed.duration ?? undefined, path: row.path })).catch((e: unknown) => this.#log(`media: after the refresh of asset ${asset}: ${e instanceof Error ? e.message : String(e)}`));
    return { asset, refreshed: { txId: o.txId, fingerprint: o.fingerprint, rev: o.rev } };
  }

  /** A protected branch, or one in a live agent session's subtree: never refreshed on its own. */
  #branchHeld(projectId: string, branch: string): Effect.Effect<RefreshHeld[], FinError> {
    const deps = this.#deps;
    return Effect.gen(function* () {
      if (deps.protectedBranches(projectId).includes(branch)) return [held("protectedBranch", { branch })];
      if (yield* deps.inSession(projectId, branch)) return [held("agentSessionBranch", { branch })];
      return [];
    });
  }

  /**
   * Conditions 1–3 (module docs): the row, and the vetted file's identity now; or why not. Both the
   * path as the location spells it and the canonical one are held against the write places (a
   * link inside a workspace may lead outside it). Throws when the file's place cannot be read now
   * (a stalled volume).
   */
  async #trust(projectId: string, asset: string, record: AssetRecord, writeRoots: () => Promise<ReadonlyArray<string>>): Promise<Trust> {
    const deps = this.#deps;
    const row = deps.vetted.get(projectId, asset);
    if (row === undefined || row.fingerprint !== record.fingerprint) return { held: [held("noVettedRow")] };
    const file = await Effect.runPromise(Effect.result(assetFile(deps.registry, projectId, asset, record)));
    if (file._tag === "Failure") return { held: [held("linkChanged")] };
    const written = path.resolve(file.success);
    const real = await canonicalPath(written).catch((e: unknown) => {
      if (isBusy(e)) throw e;
      return undefined;
    });
    const ident = real === undefined ? undefined : await fileIdOf(real);
    if (real !== row.path || ident === undefined || ident.dev !== row.fileId.dev) return { held: [held("linkChanged")] };
    const out: RefreshHeld[] = [];
    const roots = await writeRoots();
    if (roots.some((r) => under(row.path, r, sep) || under(written, r, sep))) out.push(held("agentWriteRoot"));
    const last = deps.unconfined.lastAt();
    if (last !== undefined && last >= row.vettedAt) out.push(held("unconfinedSession"));
    return out.length > 0 ? { held: out } : { row, ident };
  }

  /** Whether the file the record's location leads to holds its fingerprint (a file that cannot be read counts as holding it). */
  async #fileHolds(projectId: string, asset: string, record: AssetRecord): Promise<boolean> {
    const file = await Effect.runPromise(Effect.result(assetFile(this.#deps.registry, projectId, asset, record)));
    return file._tag === "Failure" || (await fileHolds(file.success, record.fingerprint as string).catch(() => true));
  }

  #note(projectId: string, l: Listed): void {
    let m = this.#listed.get(projectId);
    if (m === undefined) this.#listed.set(projectId, (m = new Map()));
    m.set(key(l.branch, l.asset), l);
  }

  #forget(projectId: string, branch: string, asset: string): void {
    this.#listed.get(projectId)?.delete(key(branch, asset));
  }
}

const key = (branch: string, asset: string): string => `${branch}\0${asset}`;

/** Whether the file at `at` still holds `fingerprint` (one sampled read, under the originals' limiter); a file that is gone does. */
export async function fileHolds(at: string, fingerprint: string): Promise<boolean> {
  return ORIGINAL_FS.call(at, async () => {
    const fh = await open(at, "r").catch(() => undefined);
    // A file that is gone is not refreshed: its asset is offline, not changed.
    if (fh === undefined) return true;
    try {
      const s = await fh.stat({ bigint: true });
      return !s.isFile() || (await fingerprintMatches(fingerprint, fh, s.size, s.mtimeNs));
    } finally {
      await fh.close();
    }
  });
}
