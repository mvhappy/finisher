// Converting `legacy` assets (arch D40, plan arch-schema9 Task 15). A layout-2 project made at
// schema 8 opens writable with each asset's schema-8 path upcast to a `legacy` location and its
// `fp1` fingerprint (Task 8 point 8). At open (every live branch of a writable project: never a
// merged or archived one, whose record would make it active again, #639) and from
// `fin asset relink <id>` (`asset.relink`), each `legacy` asset whose file is where schema 8
// found it, unchanged (its `fp1` still matches), is re-rooted:
//
// - the root by Task 7's rule (the deepest of the project folder, a library and a linked folder;
//   else a new linked folder at the file's parent: `vetted.ts` `noteProbe`, whose pending folder
//   the commit gate registers);
// - one `asset.update` per asset, by the system author `system:media`, with the new `location`,
//   the file's `fp2` and, for a file of at most `RELINK_HASH_MAX` (8 MiB), its `contentHash` (a
//   larger one is left to `hash-fill.ts`'s pass after the commit), so the stat and the reads
//   (under the limiter for originals, #218) end within `RELINK_MS`, inside `fin`'s 30 s call; every probe field as the record holds it (the file is the same, so the
//   stream and length policies pass, and `sameContent` does not fire: the fingerprints differ);
// - a file that is not found, or whose `fp1` no longer matches (6E's refresh owns a changed
//   file), stays `legacy`; an undo of the update restores the `legacy` location (internal apply).
// - Never over another's edit (review B4): the op is built from the asset as one snapshot holds
//   it, and committed only while the head still holds it so (`expectRev` at a head read just
//   before, which holds the asset unchanged). An asset edited meanwhile is skipped (`moved`) and
//   tried again at the next open; one another relink converted meanwhile is `unchanged`.
// - A read-only project (`OLD_LAYOUT`, or any other `readOnly` status) is never converted, nor is
//   a branch with a reason of its own (`branches[].readOnly`: its lease held elsewhere, …). At
//   open, a branch catching up on a seed rebuild (#578, `CATCHING_UP`) is skipped; the store's
//   `rebuilt` event runs the open's conversion again (`wiring.ts`, #762).
import { open, stat } from "node:fs/promises";
import { isBusy, ORIGINAL_FS } from "./original-fs.ts";
import { isDeepStrictEqual } from "node:util";
import type { FinError } from "@finisher/contracts";
import type { AssetLocation } from "@finisher/core-types";
import { Effect } from "effect";
import { ulid } from "../control/ulid.ts";
import { finError, toFinError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { contentHashOf, fingerprintMatches, sampledFingerprintOf } from "./asset-url.ts";
import { branchMerged, catchingUp, HASH_AUTHOR, headMoved, ON_HEAD, readOnlyOf } from "./hash-fill.ts";
import { asLocation, locationPath, type Roots, rootsOfProject } from "./roots.ts";
import type { BigIntStats } from "node:fs";

/** The fields of an asset `asset.update` carries over (its probe's). */
const PROBE_FIELDS = ["duration", "video", "audio", "image", "lottie", "font", "lut"] as const;

export interface LegacyRelinkDeps {
  readonly registry: Pick<ProjectRegistryShape, "snapshot" | "commit" | "dirOf" | "status" | "branches"> & { readonly rootsOf?: ((projectId: string) => Roots | undefined) | undefined };
  /** The location a record names for the file at `path` (`fingerprint` its `fp2`), by Task 7's rule; `undefined`: no root. */
  readonly locate: (projectId: string, path: string, fingerprint: string) => Promise<AssetLocation | undefined>;
  readonly log?: (message: string) => void;
}

/** One asset's outcome. */
export type RelinkOutcome =
  | { readonly asset: string; readonly relinked: true; readonly location: AssetLocation; readonly fingerprint: string; readonly rev: number; readonly txId: string }
  | { readonly asset: string; readonly unchanged: true }
  | { readonly asset: string; readonly skipped: "missing" | "changed" | "noRoot" | "moved" | "inactive" };

interface AssetJson {
  readonly kind?: string;
  readonly location?: unknown;
  readonly fingerprint?: string;
  readonly [k: string]: unknown;
}

interface Snap {
  readonly rev: number;
  readonly project: { readonly schemaVersion?: number; readonly assets?: Record<string, AssetJson> };
}

const run = <A>(e: Effect.Effect<A, FinError>): Promise<A> => Effect.runPromise(e);

/** How long one asset's stat and reads may take (`asset.relink` answers within `fin`'s 30 s call). */
export const RELINK_MS = 25_000;
/** The largest file hashed whole while it is relinked; a larger one is hashed by `hash-fill.ts` after the commit. */
export const RELINK_HASH_MAX = 8 * 1024 * 1024;

/** The file's sampled `fp2` and, up to `RELINK_HASH_MAX`, its whole hash, when its `fp1` is still `fp1`; else why not. */
async function readFile(path: string, fp1: string): Promise<{ fingerprint: string; contentHash?: string } | "missing" | "changed"> {
  // Under the shared limiter (#218), within `RELINK_MS` in all: the stat, then the open and its
  // reads as one call. A stalled volume throws `MEDIA_BUSY`, never "missing".
  const asked = Date.now();
  const s = await ORIGINAL_FS.call(path, () => stat(path, { bigint: true })).catch((e: unknown) => {
    if (isBusy(e)) throw e;
    return undefined;
  });
  if (s === undefined || !s.isFile()) return "missing";
  return ORIGINAL_FS.call(path, () => readOriginal(path, fp1, s), { deadlineMs: Math.max(1, RELINK_MS - (Date.now() - asked)) });
}

async function readOriginal(path: string, fp1: string, s: BigIntStats): Promise<{ fingerprint: string; contentHash?: string } | "missing" | "changed"> {
  const fh = await open(path, "r").catch(() => undefined);
  if (fh === undefined) return "missing";
  try {
    if (!(await fingerprintMatches(fp1, fh, s.size, s.mtimeNs, { maxWholeBytes: 0 }))) return "changed";
    const fingerprint = await sampledFingerprintOf(fh, s.size, s.mtimeNs, "fp2");
    const contentHash = s.size <= BigInt(RELINK_HASH_MAX) ? await contentHashOf(fh, s.size) : undefined;
    return { fingerprint, ...(contentHash === undefined ? {} : { contentHash }) };
  } catch {
    return "changed";
  } finally {
    await fh.close();
  }
}

export class LegacyRelink {
  readonly #deps: LegacyRelinkDeps;
  readonly #log: (message: string) => void;

  constructor(deps: LegacyRelinkDeps) {
    this.#deps = deps;
    this.#log = deps.log ?? (() => undefined);
  }

  /** At open: every active branch of a writable project (module docs). Never fails: refusals are logged. */
  async atOpen(projectId: string): Promise<void> {
    try {
      const status = await run(this.#deps.registry.status(projectId));
      if (status.readOnly != null) return;
      const held = catchingUp(status);
      const { branches } = await run(this.#deps.registry.branches(projectId, false));
      // Live branches only: a merged one stays merged (#639), an archived one as it is.
      for (const b of branches) if (b.state === "active" && !held.has(b.id) && readOnlyOf(status, b.id) === undefined) await this.branch(projectId, b.id);
    } catch (e) {
      this.#log(`media: legacy assets of a project were not converted: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  /** Converts the `legacy` assets of `branch` (`only`: that one), one commit each. */
  async branch(projectId: string, branch: string, only?: string): Promise<RelinkOutcome[]> {
    const snap = (await run(this.#deps.registry.snapshot(projectId, branch))) as unknown as Snap;
    const out: RelinkOutcome[] = [];
    for (const [id, a] of Object.entries(snap.project.assets ?? {})) {
      if (only !== undefined && id !== only) continue;
      if (asLocation(a.location)?.root.kind !== "legacy") {
        if (only !== undefined) out.push({ asset: id, unchanged: true });
        continue;
      }
      try {
        out.push(await this.#one(projectId, branch, id, a, only !== undefined));
      } catch (e) {
        if (only !== undefined) throw e;
        this.#log(`media: legacy asset ${id} was not converted: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    return out;
  }

  /**
   * `asset.relink`: converts `asset` of `branch` now. `ASSET_NOT_FOUND`; `ORIGINALS_MISSING` when
   * its file is not where schema 8 found it; `ASSET_CHANGED` when the file there is not the one
   * its `fp1` names (`fin asset update` points it at a file); `unchanged: true` for an asset that
   * is not `legacy` (also one another relink converted meanwhile); `CONFLICT {reason:
   * "assetEdited"}` when another edit of the asset landed meanwhile; `PROJECT_READ_ONLY` for a
   * read-only project.
   */
  relink(projectId: string, branch: string, asset: string): Effect.Effect<RelinkOutcome, FinError> {
    return Effect.tryPromise({
      try: async () => {
        const status = await run(this.#deps.registry.status(projectId));
        const ro = readOnlyOf(status, branch);
        if (ro !== undefined) {
          throw finError("PROJECT_READ_ONLY", "the project is read-only: its legacy assets are not converted", { projectId, reason: ro.reason, ...(ro.branch === undefined ? {} : { branch: ro.branch }) }, ro.fix);
        }
        const [r] = await this.branch(projectId, branch, asset);
        if (r === undefined) throw finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, { asset, branch }, "use the id of an existing asset");
        if ("skipped" in r) {
          if (r.skipped === "moved") throw finError("CONFLICT", `asset ${asset} was edited while it was relinked`, { asset, reason: "assetEdited" }, `fin asset relink ${asset} again`);
          if (r.skipped === "changed") {
            throw finError("ASSET_CHANGED", `the file of asset ${asset} changed since it was added`, { asset, reason: "fingerprint" }, `point the asset at its file: fin asset update ${asset} <path>`);
          }
          throw finError("ORIGINALS_MISSING", `the original of asset ${asset} is not where it was`, { asset, reason: r.skipped }, `point the asset at its file: fin asset update ${asset} <path>`);
        }
        return r;
      },
      catch: toFinError,
    });
  }

  /** `explicit`: asked by `asset.relink`; else (at open) committed only on an active branch, the store's guard (#639). */
  async #one(projectId: string, branch: string, id: string, a: AssetJson, explicit: boolean): Promise<RelinkOutcome> {
    const roots = rootsOfProject(this.#deps.registry, projectId);
    const path = roots === undefined ? undefined : locationPath(roots, a.location);
    if (path === undefined || typeof a.fingerprint !== "string") return { asset: id, skipped: "missing" };
    const file = await readFile(path, a.fingerprint);
    if (typeof file === "string") return { asset: id, skipped: file };
    const location = await this.#deps.locate(projectId, path, file.fingerprint);
    if (location === undefined) return { asset: id, skipped: "noRoot" };
    const op: Record<string, unknown> = { op: "asset.update", id, kind: a.kind, location, fingerprint: file.fingerprint };
    if (file.contentHash !== undefined) op.contentHash = file.contentHash;
    for (const f of PROBE_FIELDS) if (a[f] !== undefined) op[f] = a[f];
    // At the head now (an earlier asset's conversion moved it), which must hold the asset as the
    // op was built from it; committed only on that head (module docs).
    for (let attempt = 0; ; attempt++) {
      const snap = (await run(this.#deps.registry.snapshot(projectId, branch))) as unknown as Snap;
      const now = snap.project.assets?.[id];
      if (now === undefined || !isDeepStrictEqual(now, a)) return asLocation(now?.location)?.root.kind === "legacy" || now === undefined ? { asset: id, skipped: "moved" } : { asset: id, unchanged: true };
      const tx = { txId: ulid(), author: HASH_AUTHOR, branch, baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops: [op] };
      const commit = Effect.catchIf(this.#deps.registry.commit(projectId, tx, undefined, ON_HEAD(snap.rev, !explicit)), branchMerged, () => Effect.succeed("inactive" as const));
      const c = await run(Effect.catchIf(commit, (e) => attempt < 2 && headMoved(e), () => Effect.succeed(undefined)));
      if (c === "inactive") return { asset: id, skipped: "inactive" };
      if (c !== undefined) return { asset: id, relinked: true, location, fingerprint: file.fingerprint, rev: c.rev, txId: c.tx.txId };
    }
  }
}
