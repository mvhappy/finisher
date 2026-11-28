// What follows an automatic refresh (6E plan Task 29; spec 6 §26.7, arch §6.7). Task 27's
// `AutoRefresh` commits one `asset.update` by `system:refresh`; this module then:
// - **writes the notice** to the server's log: `asset <id> refreshed: its file changed on disk;
//   duration a → b (<file name>)`, the file's name and never its path. Nothing else is written
//   anywhere: the record is the commit, and the diagnostics journal hears nothing of it;
// - **lists it for `fin status`** (`project.status`'s `autoRefreshed`): every `system:refresh` record
//   committed since the project opened on this server, from the registry's `onCommitted`,
//   oldest first (at most `REFRESHED_MAX` per project, the oldest dropped);
// - **pins the old content** in the media cache (proxies, thumbnails, waveforms, PCM feeds: every
//   entry made from the old fingerprint) for `refresh:<txId>`, so an undo finds its caches. The
//   pin goes once the refresh can no longer be undone: when it is undone, or a record removes
//   its asset on that branch. fin-store keeps no undo horizon (a unit stays on its stack while
//   the branch lives), so otherwise the pin lasts the server run: no media cache pin outlives a
//   run;
// - **declines what an undo took back**: an `undo` record that takes back a refresh (one on the
//   `system:refresh` stack: `Tx.stack`, which only server code names) adds the refreshed file's
//   fingerprint to `declined_files` for that asset (`declined.ts`), so
//   Task 27 never refreshes to it again (condition 7) and it is not offered again; the asset reads
//   `changed` while the file on disk is the new one. A refresh this run did not see (one before a
//   restart) is recognised by the vetted row (`how: refresh`, `by: system`) whose fingerprint the
//   undo moved the asset off.
// The new content's caches are queued by the media wiring's `onCommitted`, as for a new asset.
import { basename } from "node:path";
import type { CommittedTx } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import type { DeclinedFiles } from "./declined.ts";
import type { VettedOriginals } from "./vetted.ts";

/** The author of an automatic refresh (`refresh.ts`' `REFRESH_AUTHOR`, kept here so this module imports no refresh). */
const REFRESH_AUTHOR = "system:refresh";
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

export interface RefreshAfterDeps {
  readonly cache: () => Pick<MediaCache, "pinFingerprint" | "release"> | undefined;
  readonly declined?: Pick<DeclinedFiles, "add"> | undefined;
  readonly vetted?: Pick<VettedOriginals, "get"> | undefined;
  /** The server's log: the notice and what could not be done. */
  readonly log: (message: string) => void;
  readonly clock?: () => number;
}

/** A refresh whose old content is pinned: it may still be undone. */
interface Held {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  readonly to: string;
}

const holderOf = (txId: string): string => `refresh:${txId}`;

interface OpJson {
  readonly op?: unknown;
  readonly id?: unknown;
  readonly fingerprint?: unknown;
}

/** The `asset.update` ops of a record: asset id and the fingerprint it names. */
export function assetUpdates(c: Pick<CommittedTx, "tx">): Array<{ asset: string; fingerprint?: string }> {
  const out: Array<{ asset: string; fingerprint?: string }> = [];
  for (const op of c.tx.ops as unknown as OpJson[]) {
    if (op?.op !== "asset.update" || typeof op.id !== "string") continue;
    out.push(typeof op.fingerprint === "string" ? { asset: op.id, fingerprint: op.fingerprint } : { asset: op.id });
  }
  return out;
}

/** The txIds an `undo` record takes back; none for any other record. */
function takenBack(c: Pick<CommittedTx, "link">): string[] {
  return c.link?.kind === "undo" ? [...c.link.undoes] : [];
}

export class RefreshAftermath {
  readonly #deps: RefreshAfterDeps;
  readonly #clock: () => number;
  /** Per project: the `system:refresh` records since it opened here. */
  readonly #listed = new Map<string, Refreshed[]>();
  /** txId → the refresh whose old content is pinned. */
  readonly #held = new Map<string, Held>();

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

  /** Whether the old content of refresh `txId` is pinned (tests). */
  holds(txId: string): boolean {
    return this.#held.has(txId);
  }

  /** Task 27 committed a refresh: the notice, and the old content pinned (module docs). */
  async done(d: RefreshDone): Promise<void> {
    const duration = d.fromDuration === d.toDuration ? `duration ${d.toDuration ?? "unknown"}` : `duration ${d.fromDuration ?? "unknown"} → ${d.toDuration ?? "unknown"}`;
    this.#deps.log(`asset ${d.asset} refreshed: its file changed on disk; ${duration} (${basename(d.path)})`);
    this.#held.set(d.txId, { projectId: d.projectId, branch: d.branch, asset: d.asset, to: d.to });
    const cache = this.#deps.cache();
    if (cache === undefined) return;
    await cache.pinFingerprint(d.from, holderOf(d.txId)).catch((e: unknown) => this.#deps.log(`media: the old caches of asset ${d.asset} were not kept for an undo: ${e instanceof Error ? e.message : String(e)}`));
  }

  /** Any record written (the registry's `onCommitted`): the status list, an undo of a refresh, a removed asset. */
  committed(projectId: string, c: CommittedTx): void {
    try {
      this.#note(projectId, c);
      this.#undone(projectId, c);
      this.#removed(projectId, c);
    } catch (e) {
      this.#deps.log(`media: a refresh's aftermath was not updated for a record: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  #note(projectId: string, c: CommittedTx): void {
    if (c.tx.author !== REFRESH_AUTHOR || (c.link !== undefined && c.link.kind !== "edit")) return;
    let list = this.#listed.get(projectId);
    if (list === undefined) this.#listed.set(projectId, (list = []));
    for (const u of assetUpdates(c)) list.push({ asset: u.asset, refreshedAt: this.#clock(), txId: c.tx.txId, branch: c.tx.branch });
    if (list.length > REFRESHED_MAX) list.splice(0, list.length - REFRESHED_MAX);
  }

  /** An `undo` that took a refresh back: its fingerprint declined, its pin released. */
  #undone(projectId: string, c: CommittedTx): void {
    const ids = takenBack(c);
    if (ids.length === 0) return;
    const done = new Set<string>();
    for (const id of ids) {
      const h = this.#held.get(id);
      if (h === undefined || h.projectId !== projectId) continue;
      this.#decline(projectId, h.asset, h.to);
      done.add(h.asset);
      this.#release(id);
    }
    // A refresh this run did not see: the vetted row it moved, which the undo moved the asset off.
    for (const u of assetUpdates(c)) {
      if (done.has(u.asset) || u.fingerprint === undefined) continue;
      const row = this.#deps.vetted?.get(projectId, u.asset);
      if (row !== undefined && row.how === "refresh" && row.by === "system" && row.fingerprint !== u.fingerprint) this.#decline(projectId, u.asset, row.fingerprint);
    }
  }

  #decline(projectId: string, asset: string, fingerprint: string): void {
    this.#deps.declined?.add(projectId, asset, fingerprint);
    this.#deps.log(`asset ${asset}: its refresh was undone; the file now on disk is not refreshed to again`);
  }

  /** A record that removed an asset: the pins of its refreshes on that branch go. */
  #removed(projectId: string, c: CommittedTx): void {
    const gone = new Set(c.diff.changes.filter((ch) => ch.kind === "asset" && ch.change === "removed").map((ch) => ch.id));
    if (gone.size === 0) return;
    for (const [id, h] of this.#held) if (h.projectId === projectId && h.branch === c.tx.branch && gone.has(h.asset)) this.#release(id);
  }

  #release(txId: string): void {
    this.#held.delete(txId);
    void this.#deps
      .cache()
      ?.release(holderOf(txId))
      .catch(() => undefined);
  }
}
