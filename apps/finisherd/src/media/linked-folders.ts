// The linked folders (arch D40, plan arch-schema9 Task 7, owner decision 1 of 2026-11-23): the
// roots of files outside the project and every library, in `control.db` chain `media`
// (`linked_folders`, migration 0002), never in a project. A record names one as
// `{root: {kind: "folder", id}, path}`; this server maps the id to a folder of its own.
//
// - **Registered** when a commit names the pending folder a live probe chose (`register`, from
//   `vetted.ts`, before the commit, for any principal: a folder grants nothing): the probe
//   ledger holds the pending id until then, and an unclaimed one is dropped with its entry.
//   Registering an id already here keeps its row. One directory is one linked folder: a second
//   id at a registered root is refused (review of batch 2, B1).
// - **Mapped** by the owner (`map`, `media.folder.map {id, root}`): another server's id under
//   this server's folder, or a known id at a new folder, which relinks every asset under it
//   at once, audited (`media.folder.map {folderId, moved?}`, #641; never the root, as
//   `library.*`). The id is a ULID in either case, kept lower-case; the root an existing directory
//   given by its canonical path (the chain's `folderRoot` hands on the folder it checked) and
//   written as given: a root whose real path is another (a link, or one retargeted after the
//   check) is refused, never resolved again, and so is one whose real path has no UTF-8
//   spelling (its string names a sibling). Absolute is the host's rule, as the chain's.
// - A linked folder is not scanned, indexed or searchable, and grants nothing by itself: reach
//   stays the vetted-originals rule (6E Task 25). `LIBRARY_OVERLAP` does not apply to it: a
//   library may be added around or inside one later, and the rows stay as they are.
import { isAbsolute } from "node:path";
import type { DatabaseSync, StatementSync } from "node:sqlite";
import type { FinError, MediaFolderMapRequest, MediaFolderMapResult } from "@finisher/contracts";
import { Effect } from "effect";
import { PathNotUtf8, realPathUtf8 } from "../chain/resolve.ts";
import type { Audit } from "../control/audit.ts";
import { registerChain } from "../control/migrations.ts";
import { media0001 } from "../control/migrations/media/0001.ts";
import { media0002 } from "../control/migrations/media/0002.ts";
import { media0003 } from "../control/migrations/media/0003.ts";
import { media0004 } from "../control/migrations/media/0004.ts";
import { isUlid } from "../control/ulid.ts";
import { finError, toFinError } from "../errors.ts";
import { forClient, isBusy, ORIGINAL_FS } from "./original-fs.ts";

registerChain("media", [media0001, media0002, media0003, media0004], { formatVersion: 4, minReaderVersion: 1 });

export interface LinkedFolder {
  readonly id: string;
  /** Canonical and absolute (user content: never journaled or audited). */
  readonly root: string;
  readonly rootKey: string;
  readonly createdAt: number;
  /** `<principal kind>:<id>`. */
  readonly createdBy: string;
}

/** A folder a probe chose, written when a commit consumes the probe. */
export interface PendingFolder {
  readonly id: string;
  readonly root: string;
}

/** What `register` did: wrote the row, found the id already here, or found its root held by another id. */
export type RegisterResult = "added" | "known" | { readonly taken: string };

/** Who registers or maps a folder (`Principal`'s kind and id). */
export interface FolderActor {
  readonly kind: string;
  readonly id: string;
}

const WIN = process.platform === "win32";

/** A root's lookup key: NFC, `/` separators, no trailing one; case-folded on Windows. */
export function folderKeyOf(root: string): string {
  const unified = (WIN ? root.replace(/\\/g, "/") : root).normalize("NFC");
  const key = unified.length > 1 ? unified.replace(/\/+$/, "") : unified;
  return WIN ? key.toLowerCase() : key;
}

const invalid = (field: string, reason: string, why: string): FinError =>
  finError("INVALID_REQUEST", `${field}: ${why}`, { field, reason }, field === "id" ? "Give the folder's id as the record names it." : "Give an existing folder by its absolute path.");

/** `id` lower-cased when it is a ULID, else `INVALID_REQUEST {field: "id", reason: "notUlid"}`. */
export function folderIdOf(id: unknown): string {
  if (typeof id !== "string" || !isUlid(id)) throw invalid("id", "notUlid", "must be a ULID");
  return id.toLowerCase();
}

/**
 * `root` when it is an existing folder's canonical path, else `INVALID_REQUEST {field: "root",
 * reason}`: `relative` (by the host's rule, as the chain's), `notUtf8` (it, or its real path,
 * has no UTF-8 spelling: its string names another folder), `notFound` (also when it is gone
 * after its `stat`: the real path is the folder's own, never rebuilt from its parent),
 * `notDirectory`, or `notCanonical` (its real path is another: what was checked is not what is
 * there now).
 */
async function canonicalFolder(root: unknown): Promise<string> {
  if (typeof root !== "string" || root.includes("\0") || !isAbsolute(root)) throw invalid("root", "relative", "must be an absolute path");
  if (!root.isWellFormed()) throw invalid("root", "notUtf8", "has no UTF-8 spelling");
  // The folder holds originals (a NAS, a share): its stat and its real path (`realPathUtf8`) each
  // run under the shared limiter (#218); a stalled volume answers `MEDIA_BUSY` (retryable), naming no path.
  const busy = (e: unknown) => {
    if (isBusy(e)) throw forClient(e);
  };
  const st = await ORIGINAL_FS.stat(root).catch((e: unknown) => (busy(e), undefined));
  if (st === undefined) throw invalid("root", "notFound", "there is no such folder");
  if (!st.isDirectory()) throw invalid("root", "notDirectory", "must be a folder");
  const real = await realPathUtf8(root).catch((e: unknown) => {
    busy(e);
    throw e instanceof PathNotUtf8 ? invalid("root", "notUtf8", "its real path has no UTF-8 spelling") : invalid("root", "notFound", "there is no such folder");
  });
  if (real !== root) throw invalid("root", "notCanonical", "changed while it was checked");
  return root;
}

const COLUMNS = "id, root, rootKey, createdAt, createdBy";

export class LinkedFolders {
  readonly #clock: () => number;
  readonly #get: StatementSync;
  readonly #list: StatementSync;
  readonly #insert: StatementSync;
  readonly #remap: StatementSync;
  readonly #byKey: StatementSync;
  readonly #changed: () => void;
  readonly #audit: Pick<Audit, "append"> | undefined;

  /**
   * `changed`: runs after a folder is registered or mapped (arch D40: the roots locations
   * resolve under). `audit`: where the owner's mappings are recorded (`media.folder.map`).
   */
  constructor(db: DatabaseSync, clock: () => number = Date.now, changed: () => void = () => undefined, audit?: Pick<Audit, "append">) {
    this.#clock = clock;
    this.#changed = changed;
    this.#audit = audit;
    this.#get = db.prepare(`SELECT ${COLUMNS} FROM linked_folders WHERE id = ?`);
    this.#list = db.prepare(`SELECT ${COLUMNS} FROM linked_folders ORDER BY createdAt, id`);
    this.#insert = db.prepare(`INSERT INTO linked_folders (${COLUMNS}) VALUES (?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING`);
    this.#remap = db.prepare("UPDATE linked_folders SET root = ?, rootKey = ? WHERE id = ?");
    this.#byKey = db.prepare("SELECT id FROM linked_folders WHERE rootKey = ? ORDER BY createdAt, id LIMIT 1");
  }

  get(id: string): LinkedFolder | undefined {
    const r = this.#get.get(id) as LinkedFolder | undefined;
    return r === undefined ? undefined : { ...r };
  }

  /** Oldest first (a tie between two folders at one root goes to the older). */
  list(): LinkedFolder[] {
    return (this.#list.all() as unknown as LinkedFolder[]).map((r) => ({ ...r }));
  }

  /**
   * A pending folder a commit names: written once (`added`); an id already here keeps its row
   * (`known`). One directory is one linked folder (relinked as a unit): a new id at a root
   * another id holds is refused (`{taken: <that id>}`) and nothing is written.
   */
  register(f: PendingFolder, by: FolderActor): RegisterResult {
    const would = this.wouldRegister(f);
    if (would !== "added") return would;
    return this.#add(f, by) ? "added" : "known";
  }

  /** What `register` would do now, writing nothing (a dry run's check: review of batch 2, polish a). */
  wouldRegister(f: PendingFolder): RegisterResult {
    if (this.get(f.id) !== undefined) return "known";
    const holder = this.#byKey.get(folderKeyOf(f.root)) as { id: string } | undefined;
    return holder === undefined ? "added" : { taken: holder.id };
  }

  #add(f: PendingFolder, by: FolderActor): boolean {
    if (this.#insert.run(f.id, f.root, folderKeyOf(f.root), this.#clock(), `${by.kind}:${by.id}`).changes === 0) return false;
    this.#changed();
    return true;
  }

  /**
   * `media.folder.map {id, root}`: maps `id` to the folder at `root` on this server, adding the
   * row or moving a known one (every asset under it follows), audited when either happened
   * (`media.folder.map {folderId, moved?}`). `INVALID_REQUEST {field, reason}` for an id that
   * is not a ULID or a root that is not an existing folder.
   */
  map(req: { readonly id: unknown; readonly root: unknown }, by: FolderActor): Effect.Effect<LinkedFolder, FinError> {
    return Effect.tryPromise({
      try: async () => {
        const id = folderIdOf(req.id);
        const root = await canonicalFolder(req.root);
        // The owner's mapping of an id records already name is written even at a root another
        // id holds: refusing it would leave those records offline here.
        const known = this.get(id);
        if (known === undefined) {
          if (this.#add({ id, root }, by)) this.#audited(id, by, false);
        } else if (known.root !== root && this.#remap.run(root, folderKeyOf(root), id).changes > 0) {
          this.#changed();
          this.#audited(id, by, true);
        }
        return this.get(id)!;
      },
      catch: toFinError,
    });
  }

  #audited(folderId: string, by: FolderActor, moved: boolean): void {
    this.#audit?.append({ kind: "media.folder.map", principal: { kind: by.kind, id: by.id }, outcome: "ok", details: moved ? { folderId, moved: true } : { folderId } });
  }
}

/**
 * `media.folder.map`'s handler (`handlers.ts`; the chain gates it as `library.add`: human-only,
 * the challenge code, the root checked against a device's roots): the folder as mapped.
 */
export function mediaFolderMap(folders: LinkedFolders, req: MediaFolderMapRequest, by: FolderActor): Effect.Effect<MediaFolderMapResult, FinError> {
  return Effect.map(folders.map(req, by), (f) => ({ folder: { id: f.id, root: f.root } }));
}
