// What follows an automatic refresh (6E plan Task 29; spec 6 §26.7, §31.2, arch §6.7). Task 27's
// `AutoRefresh` commits one `asset.update` by `system:refresh`; this module then:
// - **writes the notice** to the server's log: `asset <id> refreshed: its file changed on disk;
//   duration a → b (<file name>)`, the file's name and never its path. Nothing else is written
//   anywhere: the record is the commit, and the diagnostics journal hears nothing of it;
// - **lists it for `fin status`** (`project.status`'s `autoRefreshed`): every `system:refresh` record
//   committed since the project opened on this server, from the registry's `onCommitted`,
//   oldest first (at most `REFRESHED_MAX` per project, the oldest dropped);
// - **reconciles the asset with its log** after every record that updates or removes it, or adds
//   it other than by a plain edit (a refresh, an undo or redo, which carry the inverse ops, a
//   person's revert, a merge or pick; an import adds an asset with no refreshes): its
//   refreshes on that branch are read from the log (`refresh-chain.ts`, the reader `fin asset
//   refresh --undo` uses too), and from them, nothing kept in memory across records:
//   - the **old content** of each refresh in effect (the asset's fingerprint at the rev before it,
//     `snapshotAt`) is pinned in the media cache (proxies, thumbnails, waveforms, PCM feeds) and
//     the analysis cache for `refresh:<branch>:<key>` (`holderOf`: `<key>` the first 32 hex digits
//     of the SHA-256 of the project id and the txId, as a holder's parts are ids, a copy's txId may
//     hold any character its merge id or pick key does, and the caches are the server's: two
//     projects' copies share a txId when their merges share an idem key), so an undo finds its
//     caches; a pin is this run's only once
//     both caches took it (one refused is released and tried again by the next reconcile); this run's
//     other `refresh:` pins of the asset on that branch go (an undone or reverted refresh, a
//     removed asset). No cache pin outlives a run, and fin-store keeps no undo horizon, so a pin
//     otherwise lasts the run;
//   - the **refreshed file** of each refresh not in effect (undone, reverted, its merge undone) is
//     added to `declined_files` for the asset (`declined.ts`), so Task 27 never refreshes to it
//     again (condition 7) and it is not offered again. Declining only adds: a refresh put back
//     keeps its file declined;
//   - the **vetted row** follows the asset to its fingerprint now, only while it is a refresh's
//     (`how: refresh`, `by: system`) and both its fingerprint and the asset's are of the asset's
//     refreshes: one's new content, or one's old content where a refresh moved from it (a
//     `system:refresh` edit's, or a copy's that is its root's own: a copy's old content is
//     whatever the branch held, maybe a person's file no one vetted). So a later change of the
//     file is still refreshed on its own (condition 1); a person's `asset.update` to a file no one
//     vetted never becomes vetted, through a copy either.
//   The vetted row and `declined_files` are per project, not per branch (a schema change for the
//   owner): a reconcile of one branch moves them for all.
// - **frees what a review drops**: a `history.drop` record frees this run's pins of the refreshes
//   it drops (an undrop pins them again).
// Reconciles run in a serialised, coalescing queue per project and branch (`onCommitted` is
// synchronous, the log is read in Effects); `settle` waits for it. Only `system:refresh` records
// and their copies are this module's: a person's confirmed refresh (Task 28, `by: person`) is that
// person's edit, undone on their own stack, and is neither noticed, listed, pinned nor declined
// here (spec 6 §31.2). The new content's caches are queued by the media wiring's `onCommitted`.
import { createHash } from "node:crypto";
import { basename } from "node:path";
import type { CommittedTx } from "@finisher/core-types";
import type { AnalysisCache, MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import type { ProjectRegistryShape } from "../projects.ts";
import type { DeclinedFiles } from "./declined.ts";
import { type ChainRefresh, type OriginOf, readChains, REFRESH_AUTHOR } from "./refresh-chain.ts";
import { assetUpdates } from "./refresh-revert.ts";
import type { VettedOriginals } from "./vetted.ts";

/** The most refreshes a project's status lists. */
export const REFRESHED_MAX = 256;

/** One automatic refresh in `project.status` (fin-store's `Refreshed`). */
export interface Refreshed {
  readonly asset: string;
  /** Unix ms the record was committed here. */
  readonly refreshedAt: number;
  readonly txId: string;
  /** The branch id it was written on. */
  readonly branch: string;
}

/** What `AutoRefresh` committed (Task 27): the asset moved from fingerprint `from` to `to`. */
export interface RefreshDone {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  readonly txId: string;
  readonly from: string;
  readonly to: string;
  readonly fromDuration?: string | undefined;
  readonly toDuration?: string | undefined;
  /** The file's canonical path: only its name is ever written. */
  readonly path: string;
}

/** What a reconcile reads (the project registry, bound once it runs; a part of one reconciles nothing). */
export type AftermathRegistry = Partial<Pick<ProjectRegistryShape, "snapshot" | "snapshotAt" | "assetLog" | "txGet">>;

export interface RefreshAfterDeps {
  readonly cache: () => Pick<MediaCache, "pinFingerprint" | "release"> | undefined;
  /** The analysis cache (its artifacts of the old content are pinned too). */
  readonly analysis?: (() => Pick<AnalysisCache, "pinFingerprint" | "release"> | undefined) | undefined;
  readonly declined?: Pick<DeclinedFiles, "add" | "list"> | undefined;
  readonly vetted?: Pick<VettedOriginals, "get" | "followed"> | undefined;
  readonly registry?: (() => AftermathRegistry | undefined) | undefined;
  /** The server's log: the notice and what could not be done. */
  readonly log: (message: string) => void;
  readonly clock?: () => number;
}

/** One of this run's pins: the old content of refresh `txId` of `asset` on `branch`, for `holder`. */
interface Pin {
  readonly holder: string;
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  readonly txId: string;
  readonly fingerprint: string;
}

const keyOf = (projectId: string, rest: string): string => `${projectId}\0${rest}`;
/** The pin holder of refresh `txId` of project `projectId` on `branch` (module docs): `refresh:<branch>:<first 32 hex of SHA-256(projectId \0 txId)>`. */
export const holderOf = (projectId: string, branch: string, txId: string): string => `refresh:${branch}:${createHash("sha256").update(keyOf(projectId, txId)).digest("hex").slice(0, 32)}`;
/** An error for the server's log: one with a code (a `FinError`, what a failed read rejects with; an `Error` too) as `<code>: <message>` (a Node system error's message starts so already). */
const message = (e: unknown): string => {
  const f = e as { code?: unknown; message?: unknown } | null;
  if (typeof f !== "object" || f === null || typeof f.message !== "string") return String(e);
  return typeof f.code === "string" && !f.message.startsWith(`${f.code}:`) ? `${f.code}: ${f.message}` : f.message;
};

export class RefreshAftermath {
  readonly #deps: RefreshAfterDeps;
  readonly #clock: () => number;
  /** Per project: the `system:refresh` records since it opened here. */
  readonly #listed = new Map<string, Refreshed[]>();
  /** Project and holder → this run's pin. */
  readonly #pins = new Map<string, Pin>();
  /** Pins (project and holder) kept while no cache was up: pinned once one is. */
  readonly #bare = new Set<string>();
  /** Project and refresh txId → the asset's fingerprint before it (`null`: no longer readable). */
  readonly #from = new Map<string, string | null>();
  /** Per project: what an origin txId is (`refresh-chain.ts`' `originEffect` memo). */
  readonly #origins = new Map<string, Map<string, OriginOf>>();
  /** Per project: the refreshes a `history.drop` dropped this run, and where each was pinned. */
  readonly #dropped = new Map<string, Map<string, Array<{ branch: string; asset: string }>>>();
  /** Project and branch → the assets waiting for a reconcile, and the run draining them. */
  readonly #pending = new Map<string, { projectId: string; branch: string; assets: Set<string> }>();
  readonly #running = new Map<string, Promise<void>>();

  constructor(deps: RefreshAfterDeps) {
    this.#deps = deps;
    this.#clock = deps.clock ?? Date.now;
  }

  /** The project opened here: its list starts again. */
  opened(projectId: string): void {
    this.#listed.delete(projectId);
  }

  /** `fin status`'s list: the project's automatic refreshes since it opened, oldest first. */
  list(projectId: string): Refreshed[] {
    return [...(this.#listed.get(projectId) ?? [])];
  }

  /** Whether this run pins the old content of refresh `txId` of `projectId` (on `branch`, or any). */
  holds(projectId: string, txId: string, branch?: string): boolean {
    for (const p of this.#pins.values()) if (p.projectId === projectId && p.txId === txId && (branch === undefined || p.branch === branch)) return true;
    return false;
  }

  /** Task 27 committed a refresh: the notice, and the asset reconciled (its old content pinned). */
  async done(d: RefreshDone): Promise<void> {
    const duration = d.fromDuration === d.toDuration ? `duration ${d.toDuration ?? "unknown"}` : `duration ${d.fromDuration ?? "unknown"} → ${d.toDuration ?? "unknown"}`;
    this.#deps.log(`asset ${d.asset} refreshed: its file changed on disk; ${duration} (${basename(d.path)})`);
    await this.#enqueue(d.projectId, d.branch, [d.asset]);
  }

  /** Any record written (the registry's `onCommitted`): the status list, a drop, the assets it updates or removes reconciled. */
  committed(projectId: string, c: CommittedTx): void {
    try {
      this.#note(projectId, c);
      this.#drop(projectId, c);
      // Removed, or added by anything but a plain edit (an undo of a removal, a redo, a revert or a
      // copy may put the asset back with its refreshes; an import adds one that has none).
      const readd = c.link !== undefined && c.link.kind !== "edit";
      const comeOrGone = c.diff.changes.filter((ch) => ch.kind === "asset" && (ch.change === "removed" || (readd && ch.change === "added"))).map((ch) => ch.id);
      const touched = [...new Set([...assetUpdates(c).map((u) => u.asset), ...comeOrGone])];
      if (touched.length > 0) void this.#enqueue(projectId, c.tx.branch, touched);
    } catch (e) {
      this.#deps.log(`media: a refresh's aftermath was not updated for a record: ${message(e)}`);
    }
  }

  /** Until the reconciles running when called (of `projectId`, and on `branch`, when given) are done, with what each had queued; not the ones started since. */
  async settle(projectId?: string, branch?: string): Promise<void> {
    const want = projectId === undefined ? undefined : branch === undefined ? `${projectId}\0` : keyOf(projectId, branch);
    const runs = [...this.#running].filter(([k]) => want === undefined || (branch === undefined ? k.startsWith(want) : k === want)).map(([, p]) => p);
    await Promise.all(runs);
  }

  #note(projectId: string, c: CommittedTx): void {
    if (c.tx.author !== REFRESH_AUTHOR || (c.link !== undefined && c.link.kind !== "edit")) return;
    let list = this.#listed.get(projectId);
    if (list === undefined) this.#listed.set(projectId, (list = []));
    for (const u of assetUpdates(c)) list.push({ asset: u.asset, refreshedAt: this.#clock(), txId: c.tx.txId, branch: c.tx.branch });
    if (list.length > REFRESHED_MAX) list.splice(0, list.length - REFRESHED_MAX);
  }

  /** A `history.drop` record: the refreshes it drops lose this run's pins, the ones it undrops are pinned again (each by a reconcile). */
  #drop(projectId: string, c: CommittedTx): void {
    if (c.link?.kind !== "drop") return;
    let dropped = this.#dropped.get(projectId);
    if (dropped === undefined) this.#dropped.set(projectId, (dropped = new Map()));
    for (const txId of c.link.drops ?? []) {
      const at = [...this.#pins.values()].filter((p) => p.projectId === projectId && p.txId === txId).map((p) => ({ branch: p.branch, asset: p.asset }));
      dropped.set(txId, [...(dropped.get(txId) ?? []), ...at]);
      for (const p of at) void this.#enqueue(projectId, p.branch, [p.asset]);
    }
    for (const txId of c.link.undrops ?? []) {
      const at = dropped.get(txId) ?? [];
      dropped.delete(txId);
      for (const p of at) void this.#enqueue(projectId, p.branch, [p.asset]);
    }
  }

  /** Queues a reconcile of `assets` on `branch`; resolves once that branch's queue is idle. */
  #enqueue(projectId: string, branch: string, assets: ReadonlyArray<string>): Promise<void> {
    const k = keyOf(projectId, branch);
    let p = this.#pending.get(k);
    if (p === undefined) this.#pending.set(k, (p = { projectId, branch, assets: new Set() }));
    for (const a of assets) p.assets.add(a);
    if (!this.#running.has(k)) this.#running.set(k, this.#drain(k));
    return this.settle(projectId, branch);
  }

  async #drain(k: string): Promise<void> {
    // A burst of records (a merge's copies) coalesces into one reconcile.
    await Promise.resolve();
    for (;;) {
      const p = this.#pending.get(k);
      if (p === undefined) break;
      this.#pending.delete(k);
      await this.#reconcile(p.projectId, p.branch, [...p.assets]).catch((e: unknown) => this.#deps.log(`media: a refresh's aftermath was not reconciled on branch ${p.branch}: ${message(e)}`));
    }
    this.#running.delete(k);
  }

  /** `assets` on `branch` against the branch's log (module docs). */
  async #reconcile(projectId: string, branch: string, assets: ReadonlyArray<string>): Promise<void> {
    const r = this.#deps.registry?.();
    if (r?.snapshot === undefined || r.snapshotAt === undefined || r.assetLog === undefined || r.txGet === undefined) return;
    const registry = r as Required<AftermathRegistry>;
    let origins = this.#origins.get(projectId);
    if (origins === undefined) this.#origins.set(projectId, (origins = new Map()));
    const self = this;
    const memo = origins;
    await Effect.runPromise(
      Effect.gen(function* () {
        const snap = yield* registry.snapshot(projectId, branch);
        const records = ((snap.project ?? {}) as { assets?: Record<string, { fingerprint?: unknown }> }).assets ?? {};
        const now = (a: string) => (Object.hasOwn(records, a) && typeof records[a]?.fingerprint === "string" ? (records[a].fingerprint as string) : undefined);
        const present = assets.filter((a) => now(a) !== undefined);
        // A removed asset: its pins on this branch go.
        for (const a of assets) if (now(a) === undefined) yield* Effect.promise(() => self.#keep(projectId, branch, a, new Map()));
        if (present.length === 0) return;
        const read = yield* readChains(registry, projectId, branch, snap.rev, present, memo);
        if (!read.complete) {
          self.#deps.log(`media: the refreshes of ${present.length === 1 ? `asset ${present[0]}` : `assets ${present.join(", ")}`} on branch ${branch} were not reconciled: its log has a gap (the project database needs a rebuild); their pins, declined files and vetted row are left as they are`);
          return;
        }
        for (const a of present) {
          const chain = read.chains.get(a) ?? [];
          const from = new Map<string, string>();
          // The fingerprints a refresh moved from: a `system:refresh` edit's, and a copy's that is its root's own.
          const vetted = new Set<string>();
          for (const x of chain) {
            const f = yield* self.#fromOf(registry, projectId, branch, a, x.txId, x.rev);
            if (f === undefined) continue;
            from.set(x.txId, f);
            const root = x.root === undefined ? f : yield* self.#fromOf(registry, projectId, x.root.branch, a, x.root.txId, x.root.rev);
            if (root === f) vetted.add(f);
          }
          yield* Effect.promise(() => self.#apply(projectId, branch, a, now(a)!, chain, from, vetted));
        }
      }),
    );
  }

  /** The fingerprint of `asset` on `branch` before record `txId` at `rev` (the rev before it), memoised; `undefined` when the store can no longer rebuild it. */
  #fromOf(registry: Required<AftermathRegistry>, projectId: string, branch: string, asset: string, txId: string, rev: number): Effect.Effect<string | undefined> {
    const k = keyOf(projectId, txId);
    if (this.#from.has(k)) return Effect.succeed(this.#from.get(k) ?? undefined);
    return registry.snapshotAt(projectId, branch, rev - 1).pipe(
      Effect.map((s) => {
        const f = ((s.project ?? {}) as { assets?: Record<string, { fingerprint?: unknown }> }).assets?.[asset]?.fingerprint;
        const from = typeof f === "string" ? f : null;
        this.#from.set(k, from);
        return from ?? undefined;
      }),
      Effect.catch((e) => {
        if (e.code === "REV_UNAVAILABLE") this.#from.set(k, null);
        return Effect.succeed(undefined);
      }),
    );
  }

  /** One asset's pins, declines and vetted row from its refreshes on `branch` (module docs). */
  async #apply(projectId: string, branch: string, asset: string, current: string, chain: ReadonlyArray<ChainRefresh>, from: ReadonlyMap<string, string>, movedFrom: ReadonlySet<string>): Promise<void> {
    const dropped = this.#dropped.get(projectId);
    const want = new Map<string, Pin>();
    for (const x of chain) {
      const f = from.get(x.txId);
      const holder = holderOf(projectId, branch, x.txId);
      if (x.inEffect && f !== undefined && !dropped?.has(x.txId)) want.set(keyOf(projectId, holder), { holder, projectId, branch, asset, txId: x.txId, fingerprint: f });
    }
    await this.#keep(projectId, branch, asset, want);
    for (const x of chain) if (!x.inEffect) this.#decline(projectId, asset, x.to);
    const vetted = this.#deps.vetted;
    const row = vetted?.get(projectId, asset);
    const known = new Set([...chain.map((x) => x.to), ...movedFrom]);
    if (row !== undefined && row.how === "refresh" && row.by === "system" && row.fingerprint !== current && known.has(row.fingerprint) && known.has(current)) vetted!.followed(projectId, asset, row.fingerprint, current);
  }

  /** This run's pins of `asset` on `branch` become `want` (by project and holder): the others released, the missing pinned. */
  async #keep(projectId: string, branch: string, asset: string, want: ReadonlyMap<string, Pin>): Promise<void> {
    const work: Array<Promise<unknown>> = [];
    for (const [k, p] of this.#pins) if (p.projectId === projectId && p.branch === branch && p.asset === asset && !want.has(k)) work.push(this.#release(k, p.holder));
    for (const [k, p] of want) if (!this.#pins.has(k) || this.#bare.has(k)) work.push(this.#pin(k, p));
    await Promise.all(work);
  }

  /**
   * The old content `p` pinned in both caches for `p.holder`, this run's (under `k`, its project
   * and holder) once both took it; one refused is logged and released, and the next reconcile
   * tries again. Kept without a cache, and pinned by a later reconcile once one is up.
   */
  async #pin(k: string, p: Pin): Promise<void> {
    const caches = [[this.#deps.cache(), "caches"], [this.#deps.analysis?.(), "analysis artifacts"]] as const;
    if (caches.every(([c]) => c === undefined)) {
      this.#pins.set(k, p);
      this.#bare.add(k);
      return;
    }
    const took = await Promise.all(
      caches.map(([c, what]) =>
        c === undefined
          ? true
          : c.pinFingerprint(p.fingerprint, p.holder).then(
              () => true,
              (e: unknown) => {
                this.#deps.log(`media: the old ${what} of asset ${p.asset} were not kept for an undo: ${message(e)}`);
                return false;
              },
            ),
      ),
    );
    if (took.every(Boolean)) {
      this.#pins.set(k, p);
      this.#bare.delete(k);
    } else await this.#release(k, p.holder);
  }

  async #release(k: string, holder: string): Promise<void> {
    this.#pins.delete(k);
    this.#bare.delete(k);
    await Promise.all([this.#deps.cache(), this.#deps.analysis?.()].map((c) => c?.release(holder).catch(() => undefined)));
  }

  /** The refreshed file of an undone refresh, declined (once: declining only adds). */
  #decline(projectId: string, asset: string, fingerprint: string): void {
    const declined = this.#deps.declined;
    if (declined === undefined || declined.list(projectId, asset).includes(fingerprint)) return;
    declined.add(projectId, asset, fingerprint);
    this.#deps.log(`asset ${asset}: its refresh was undone; the file now on disk is not refreshed to again`);
  }
}
