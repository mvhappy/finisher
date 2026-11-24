// What each asset's file was when its whole hash was last read (arch D40, plan arch-schema9
// Task 11 point 2): `control.db` chain `media` table `hash_marks` (migration 0003). Server-local:
// a project folder brings none, and a missing mark only means "not compared yet".
import type { DatabaseSync, StatementSync } from "node:sqlite";
// The `media` chain registers there (its migration 0003 is this table).
import "./linked-folders.ts";

/** A file's stat as `hash-fill.ts` compares it: size, mtime (ns) and identity, decimal strings. */
export interface FileStat {
  readonly size: number;
  readonly mtimeNs: string;
  readonly dev: string;
  readonly ino: string;
}

export interface HashMark extends FileStat {
  readonly fingerprint: string;
  readonly contentHash: string;
}

/** Whether two stats name the same file, unchanged. */
export const sameStat = (a: FileStat, b: FileStat): boolean => a.size === b.size && a.mtimeNs === b.mtimeNs && a.dev === b.dev && a.ino === b.ino;

export class HashMarks {
  readonly #get: StatementSync;
  readonly #put: StatementSync;
  readonly #drop: StatementSync;
  readonly #clock: () => number;

  constructor(db: DatabaseSync, clock: () => number = Date.now) {
    this.#clock = clock;
    this.#get = db.prepare("SELECT fingerprint, contentHash, size, mtimeNs, dev, ino FROM hash_marks WHERE projectId = ? AND asset = ?");
    this.#put = db.prepare(
      `INSERT INTO hash_marks (projectId, asset, fingerprint, contentHash, size, mtimeNs, dev, ino, markedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT (projectId, asset) DO UPDATE SET fingerprint = excluded.fingerprint, contentHash = excluded.contentHash, size = excluded.size,
         mtimeNs = excluded.mtimeNs, dev = excluded.dev, ino = excluded.ino, markedAt = excluded.markedAt`,
    );
    this.#drop = db.prepare("DELETE FROM hash_marks WHERE projectId = ? AND asset = ?");
  }

  get(projectId: string, asset: string): HashMark | undefined {
    const r = this.#get.get(projectId, asset) as HashMark | undefined;
    return r === undefined ? undefined : { ...r, size: Number(r.size) };
  }

  put(projectId: string, asset: string, m: HashMark): void {
    this.#put.run(projectId, asset, m.fingerprint, m.contentHash, m.size, m.mtimeNs, m.dev, m.ino, this.#clock());
  }

  drop(projectId: string, asset: string): void {
    this.#drop.run(projectId, asset);
  }
}

/** Marks kept in memory (no `control.db`: tests, a server without one). */
export class MemoryHashMarks {
  readonly #m = new Map<string, HashMark>();
  get(projectId: string, asset: string): HashMark | undefined {
    return this.#m.get(`${projectId}\0${asset}`);
  }
  put(projectId: string, asset: string, m: HashMark): void {
    this.#m.set(`${projectId}\0${asset}`, m);
  }
  drop(projectId: string, asset: string): void {
    this.#m.delete(`${projectId}\0${asset}`);
  }
}

export type HashMarkStore = Pick<HashMarks, "get" | "put" | "drop">;
