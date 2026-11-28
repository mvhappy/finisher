// What follows an automatic refresh (6E plan Task 29; spec 6 §26.7, arch §6.7). Task 27's
// `AutoRefresh` commits one `asset.update` by `system:refresh`; this module then:
// - **writes the notice** to the server's log: `asset <id> refreshed: its file changed on disk;
//   duration a → b (<file name>)`, the file's name and never its path. Nothing else is written
//   anywhere: the record is the commit, and the diagnostics journal hears nothing of it;
// - **lists it for `fin status`** (`project.status`'s `autoRefreshed`): every `system:refresh` record
//   committed since the project opened on this server, from the registry's `onCommitted`,
//   oldest first (at most `REFRESHED_MAX` per project, the oldest dropped);
// - **pins the old content** in the media cache (proxies, thumbnails, waveforms, PCM feeds) and
//   the analysis cache (every artifact made from the old fingerprint) for `refresh:<txId>`, so an
//   undo finds its caches. The pin goes once the refresh can no longer be undone: when it is
//   undone, or a record removes its asset on that branch. fin-store keeps no undo horizon (a unit
//   stays on its stack while the branch lives), so otherwise the pin lasts the server run: no
//   cache pin outlives a run. A redo of the undo pins the old content again;
// - **declines what an undo took back**: an `undo` record that takes back a refresh (one on the
//   `system:refresh` stack: `Tx.stack`, which only server code names) adds the refreshed file's
//   fingerprint to `declined_files` for that asset (`declined.ts`), so Task 27 never refreshes to
//   it again (condition 7) and it is not offered again; the asset reads `changed` while the file
//   on disk is the new one. The vetted row follows the asset back to the old fingerprint (and
//   forward again on a redo), so a later change of the file is still refreshed on its own
//   (condition 1) and a second undo declines the right file. A refresh this run did not see (one
//   before a restart) is recognised by the vetted row (`how: refresh`, `by: system`) whose
//   fingerprint the undo moved the asset off.
// A person's `fin asset refresh <asset> --undo` (owner, 2026-11-28; `refresh-undo.ts`) is a revert
// record by that person, txId `refresh-undo-<ulid>.<asset>.<txId>` (only the server writes one: the
// registry refuses it from any other caller, `reservedTxId`): it is taken as an undo of that
// refresh here (declined, the row back, the pins released), the person's own undo of it as a redo,
// and so on down any chain of undos and redos (`#undone`, `#redone`). After a restart a revert is
// recognised by the vetted row, as an undo is, and the person's undo of reverts from before it by
// the revert txIds it names (each its refresh and asset): the row follows the asset forward again
// and nothing is declined.
// Only `system:refresh` records are this module's: a person's confirmed refresh (Task 28, `by:
// person`) is that person's edit, undone on their own stack, and is neither noticed, listed nor
// declined here (spec 6 §31.2).
// The new content's caches are queued by the media wiring's `onCommitted`, as for a new asset.
import { basename } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import type { AnalysisCache, MediaCache } from "@finisher/fin-node";
import { isReservedAuthor } from "../chain/client-via.ts";
import { finError } from "../errors.ts";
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
  /** The analysis cache (its artifacts of the old content are pinned too). */
  readonly analysis?: (() => Pick<AnalysisCache, "pinFingerprint" | "release"> | undefined) | undefined;
  readonly declined?: Pick<DeclinedFiles, "add"> | undefined;
  readonly vetted?: Pick<VettedOriginals, "get" | "followed"> | undefined;
  /** The server's log: the notice and what could not be done. */
  readonly log: (message: string) => void;
  readonly clock?: () => number;
}

/** A refresh whose old content is pinned: it may still be undone. */
interface Held {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  readonly from: string;
  readonly to: string;
}

type Pinner = Pick<MediaCache | AnalysisCache, "pinFingerprint" | "release">;

/** The vetted row of `asset` follows it from fingerprint `from` to `to`. */
interface Move {
  readonly asset: string;
  readonly from: string;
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

/** The txId prefix of a person's revert of a refresh (`fin asset refresh --undo`): `refresh-undo-<ulid>.<asset>.<txId>`. */
export const REFRESH_UNDO_PREFIX = "refresh-undo-";

/**
 * The txId of a person's revert of refresh `txId` of `asset` (a new one each time: a txId names
 * one record). It names the asset too: after a restart a record that takes reverts back names
 * only their txIds, and each is matched to its own asset (an asset id holds no dot).
 */
export const revertTxId = (unique: string, asset: string, txId: string): string => `${REFRESH_UNDO_PREFIX}${unique}.${asset}.${txId}`;

/** A person's revert of a refresh: the refresh's txId and the asset it reverts. */
export interface Revert {
  readonly refresh: string;
  readonly asset: string;
}

/** The refresh and asset a revert's txId names (`refresh-undo-<ulid>.<asset>.<txId>`), if it is one; the txId alone says no more. */
export function revertTxIdOf(txId: string): Revert | undefined {
  if (!txId.startsWith(REFRESH_UNDO_PREFIX)) return undefined;
  const [unique, asset, ...refresh] = txId.slice(REFRESH_UNDO_PREFIX.length).split(".");
  return unique === undefined || asset === undefined || asset === "" || refresh.length === 0 || refresh.join(".") === "" ? undefined : { refresh: refresh.join("."), asset };
}

/**
 * The refresh a person's revert record takes back, if it is one: an edit by a person (no reserved
 * author kind: an agent, MCP client or plugin never writes one) under the revert's txId, which only
 * the server writes (`reservedTxId` refuses it from any other caller), of the one `asset.update`
 * `refresh-undo.ts` writes, of the asset the txId names. The caller binds `asset` to the refresh's own.
 */
export function revertedBy(c: Pick<CommittedTx, "link" | "tx">): Revert | undefined {
  if ((c.link !== undefined && c.link.kind !== "edit") || isReservedAuthor(c.tx.author) || c.tx.ops.length !== 1) return undefined;
  const r = revertTxIdOf(c.tx.txId);
  const [u] = assetUpdates(c);
  return r === undefined || u === undefined || u.asset !== r.asset ? undefined : r;
}

/** The requests `refresh-undo.ts` minted: the only ones a revert's txId may name. */
const minted = new WeakSet<object>();

/** `tx`, a person's revert the server writes (`refresh-undo.ts`): the registry lets its txId through. */
export function serverRevert<T extends object>(tx: T): T {
  minted.add(tx);
  return tx;
}

/**
 * The registry's refusal of a caller's txId under a revert's prefix (`INVALID_OP {path: txId,
 * reason: reserved}`, as the native boundary refuses `stack`), for any commit, dry too (a client's
 * `tx.commit`, `asset.reprobe`, a plugin's), and any history write: only a request
 * `refresh-undo.ts` minted (`serverRevert`) may name one. Undefined for any other request.
 */
export function reservedTxId(request: unknown): FinError | undefined {
  const txId = (request as { txId?: unknown } | null)?.txId;
  if (typeof txId !== "string" || !txId.startsWith(REFRESH_UNDO_PREFIX) || minted.has(request as object)) return undefined;
  return finError("INVALID_OP", `a transaction's txId may not start with ${REFRESH_UNDO_PREFIX}`, { path: "txId", field: "txId", reason: "reserved", txId }, "write under a txId of your own; a person undoes a refresh with fin asset refresh <asset> --undo");
}

export class RefreshAftermath {
  readonly #deps: RefreshAfterDeps;
  readonly #clock: () => number;
  /** Per project: the `system:refresh` records since it opened here. */
  readonly #listed = new Map<string, Refreshed[]>();
  /** txId → the refresh whose old content is pinned. */
  readonly #held = new Map<string, Held>();
  /** A record's txId → the refreshes it took back this run (what its own undo or redo puts back). */
  readonly #undoneBy = new Map<string, Array<readonly [string, Held]>>();
  /** A record's txId → the refreshes it put back (a redo, a person's undo of a revert): its own undo or redo takes them back. */
  readonly #alias = new Map<string, string[]>();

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
    const h = { projectId: d.projectId, branch: d.branch, asset: d.asset, from: d.from, to: d.to };
    this.#held.set(d.txId, h);
    await this.#pin(d.txId, h);
  }

  /** The old content of refresh `txId` pinned in both caches (each best effort, logged). */
  async #pin(txId: string, h: Held): Promise<void> {
    const pin = (c: Pinner | undefined, what: string) => c?.pinFingerprint(h.from, holderOf(txId)).catch((e: unknown) => this.#deps.log(`media: the old ${what} of asset ${h.asset} were not kept for an undo: ${e instanceof Error ? e.message : String(e)}`));
    await Promise.all([pin(this.#deps.cache(), "caches"), pin(this.#deps.analysis?.(), "analysis artifacts")]);
  }

  /** Any record written (the registry's `onCommitted`): the status list, an undo of a refresh, a removed asset. */
  committed(projectId: string, c: CommittedTx): void {
    try {
      this.#note(projectId, c);
      this.#undone(projectId, c);
      this.#redone(projectId, c);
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

  /**
   * A record that took something back (an `undo`, or a person's revert of a refresh). Each record
   * it names is one of four: a record that had taken refreshes back this run (`#undoneBy`: an undo
   * of them, a revert, a redo of a person's undo of a revert), so they are in effect again; a
   * person's revert this run did not see (before a restart), whose refresh is in effect again
   * (`#unseen`); a record that had put refreshes back (`#alias`: a redo, a person's undo of a
   * revert), or a refresh itself, so they are taken back.
   */
  #undone(projectId: string, c: CommittedTx): void {
    const revert = revertedBy(c);
    const named = revert !== undefined ? [revert.refresh] : c.link?.kind === "undo" ? [...c.link.undoes] : [];
    if (named.length === 0) return;
    const back = named.filter((n) => this.#undoneBy.has(n));
    const unseen = named.filter((n) => !this.#undoneBy.has(n) && revertTxIdOf(n) !== undefined);
    const moves = this.#unseen(projectId, c, unseen);
    for (const n of back) this.#reapply(projectId, n, c.tx.txId, moves);
    const ids = named.filter((n) => !back.includes(n) && !unseen.includes(n)).flatMap((n) => this.#alias.get(n) ?? [n]);
    const done = this.#takeBack(projectId, ids, c.tx.txId, moves, revert?.asset);
    this.#follow(projectId, moves);
    // It undoes a record that took refreshes back: it puts them back, and declines nothing.
    if (back.length > 0 || unseen.length > 0) return;
    // A refresh this run did not see (a revert or an undo of it): the vetted row it moved, which this record moved the asset off.
    for (const u of assetUpdates(c)) {
      if (done.has(u.asset) || u.fingerprint === undefined) continue;
      const row = this.#deps.vetted?.get(projectId, u.asset);
      if (row === undefined || row.how !== "refresh" || row.by !== "system" || row.fingerprint === u.fingerprint) continue;
      this.#decline(projectId, u.asset, row.fingerprint);
      this.#deps.vetted?.followed(projectId, u.asset, row.fingerprint, u.fingerprint);
    }
  }

  /**
   * A `redo` of a record: of one that had taken refreshes back (an undo of them), they are in
   * effect again; of one that had put them back (a person's undo of their revert), the redo takes
   * them back again, as the revert did.
   */
  #redone(projectId: string, c: CommittedTx): void {
    if (c.link?.kind !== "redo") return;
    const r = c.link.redoes;
    const moves: Move[] = [];
    if (this.#undoneBy.has(r)) this.#reapply(projectId, r, c.tx.txId, moves);
    else if (this.#alias.has(r)) this.#takeBack(projectId, this.#alias.get(r)!, c.tx.txId, moves);
    this.#follow(projectId, moves);
  }

  /**
   * An undo of person's reverts `reverts` this run did not see: each one's refresh is in effect
   * again, as after a redo. The record's ops are the units' inverses, newest first, one per op
   * (fin-core's `plan_undo_to`), so a revert's is the asset's op in its place among that asset's:
   * the vetted row (`how: refresh`, `by: system`) is where the asset stood before the record, and
   * each refresh goes from the fingerprint before its op to the one its op names. Each refresh's
   * old content is pinned again and this record's own undo or redo takes them back (`#alias`); the
   * refreshed files stay declined and the original files are not declined. An asset whose ops in
   * the record are not one per revert of it (another edit of it taken back too) is left as it is.
   * Returns the vetted rows' moves, done by the caller.
   */
  #unseen(projectId: string, c: CommittedTx, reverts: ReadonlyArray<string>): Move[] {
    const moves: Move[] = [];
    if (reverts.length === 0) return moves;
    const byAsset = new Map<string, string[]>();
    for (const r of reverts.map((n) => revertTxIdOf(n)!)) byAsset.set(r.asset, [...(byAsset.get(r.asset) ?? []), r.refresh]);
    const ops = assetUpdates(c);
    const put: string[] = [];
    for (const [asset, refreshes] of byAsset) {
      const fingerprints = ops.filter((u) => u.asset === asset).map((u) => u.fingerprint);
      const row = this.#deps.vetted?.get(projectId, asset);
      if (row === undefined || row.how !== "refresh" || row.by !== "system" || fingerprints.length !== refreshes.length) continue;
      let from = row.fingerprint;
      for (const [i, refresh] of refreshes.entries()) {
        const to = fingerprints[i];
        if (to === undefined || to === from) break;
        const h = { projectId, branch: c.tx.branch, asset, from, to };
        moves.push({ asset, from, to });
        this.#held.set(refresh, h);
        put.push(refresh);
        void this.#pin(refresh, h);
        from = to;
      }
    }
    this.#aliasOf(c.tx.txId, put);
    return moves;
  }

  /**
   * Refreshes `ids` taken back by record `byTxId`: declined, the vetted row back (onto `moves`),
   * the pins released; what its own undo or redo puts back. `asset`: a revert's, which takes back
   * only a refresh of that asset.
   */
  #takeBack(projectId: string, ids: ReadonlyArray<string>, byTxId: string, moves: Move[], asset?: string): Set<string> {
    const done = new Set<string>();
    const undone: Array<readonly [string, Held]> = [];
    for (const id of ids) {
      const h = this.#held.get(id);
      if (h === undefined || h.projectId !== projectId || (asset !== undefined && h.asset !== asset)) continue;
      this.#decline(projectId, h.asset, h.to);
      moves.push({ asset: h.asset, from: h.to, to: h.from });
      done.add(h.asset);
      undone.push([id, h]);
      this.#release(id);
    }
    if (undone.length > 0) this.#undoneBy.set(byTxId, [...(this.#undoneBy.get(byTxId) ?? []), ...undone]);
    return done;
  }

  /** Record `byTxId` took back `undoTxId`, which had taken refreshes back: they are in effect again (the rows onto `moves`). */
  #reapply(projectId: string, undoTxId: string, byTxId: string, moves: Move[]): void {
    const undone = this.#undoneBy.get(undoTxId);
    if (undone === undefined || undone[0]?.[1].projectId !== projectId) return;
    this.#undoneBy.delete(undoTxId);
    this.#aliasOf(byTxId, undone.map(([id]) => id));
    for (const [id, h] of undone) {
      this.#held.set(id, h);
      moves.push({ asset: h.asset, from: h.from, to: h.to });
      void this.#pin(id, h);
    }
  }

  /** Record `byTxId` put refreshes `ids` back: added to what it put back (a record may put back several, from several records). */
  #aliasOf(byTxId: string, ids: ReadonlyArray<string>): void {
    if (ids.length > 0) this.#alias.set(byTxId, [...(this.#alias.get(byTxId) ?? []), ...ids]);
  }

  /**
   * The vetted rows follow one record's `moves`, in whichever order chains them: a record that
   * moves one asset through several refreshes lists them newest first or oldest first by how it
   * was made (an undo takes back the newest first; a redo puts back in the undo's order), and a
   * row follows only while it names a move's `from`.
   */
  #follow(projectId: string, moves: Move[]): void {
    const vetted = this.#deps.vetted;
    if (vetted === undefined) return;
    for (;;) {
      const i = moves.findIndex((m) => vetted.get(projectId, m.asset)?.fingerprint === m.from);
      if (i < 0) return;
      const [m] = moves.splice(i, 1);
      vetted.followed(projectId, m!.asset, m!.from, m!.to);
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
    for (const c of [this.#deps.cache(), this.#deps.analysis?.()]) void c?.release(holderOf(txId)).catch(() => undefined);
  }
}
