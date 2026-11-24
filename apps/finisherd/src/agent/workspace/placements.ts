// The `asset_placements` rows (agent 0013; plan 7G Decisions 9 and 13): each copy
// `asset.probe {place: true}` put in a project's `assets/`, by `(projectId, path)` with `path`
// relative to the project folder. A copy placed again (a retry, another session, the same bytes
// under the same stem) is one row: its `at` moves to the latest placing, so `workspace gc`'s 24 h
// for a never-committed copy counts from the last time anyone was about to commit it.
// `committedAt` is set once, by the commit handler, when a commit naming the copy lands, and
// never cleared: undo, history and revert may need any file a commit ever named. `workspace gc`
// (Task 11) removes the row of a never-committed placement it deleted.
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../../control/db.ts";
import { WorkspaceLock } from "./lock.ts";

export interface Placement {
  readonly projectId: string;
  /** Relative to the project folder: `assets/<stem>-<blake3:16>.<ext>`. */
  readonly path: string;
  readonly blake3: string;
  /** The workspace session the file came from; `undefined` for `workspace/shared/`. */
  readonly sessionId?: string;
  readonly at: number;
  readonly committedAt?: number;
}

interface Row {
  projectId: string;
  path: string;
  blake3: string;
  sessionId: string | null;
  at: number;
  committedAt: number | null;
}

const SQL = {
  record:
    "INSERT INTO asset_placements (projectId, path, blake3, sessionId, at) VALUES (?, ?, ?, ?, ?) " +
    "ON CONFLICT (projectId, path) DO UPDATE SET at = MAX(at, excluded.at), sessionId = COALESCE(excluded.sessionId, sessionId)",
  get: "SELECT projectId, path, blake3, sessionId, at, committedAt FROM asset_placements WHERE projectId = ? AND path = ?",
  committed: "UPDATE asset_placements SET committedAt = ? WHERE projectId = ? AND path = ? AND committedAt IS NULL",
  list: "SELECT projectId, path, blake3, sessionId, at, committedAt FROM asset_placements WHERE projectId = ? ORDER BY path",
  forget: "DELETE FROM asset_placements WHERE projectId = ? AND path = ? AND committedAt IS NULL",
} as const;

const toPlacement = (r: Row): Placement => ({
  projectId: r.projectId,
  path: r.path,
  blake3: r.blake3,
  ...(r.sessionId === null ? {} : { sessionId: r.sessionId }),
  at: Number(r.at),
  ...(r.committedAt === null ? {} : { committedAt: Number(r.committedAt) }),
});

export class Placements {
  /** The server's one workspace lock (placing, the commit's marks, gc). */
  readonly lock = new WorkspaceLock();
  readonly #cs: ControlStore;
  #s: Record<keyof typeof SQL, StatementSync> | undefined;

  constructor(cs: ControlStore) {
    this.#cs = cs;
  }

  // Prepared on first use: the agent chain's migrations have run by then.
  get #q(): Record<keyof typeof SQL, StatementSync> {
    this.#s ??= Object.fromEntries(Object.entries(SQL).map(([k, sql]) => [k, this.#cs.db.prepare(sql)])) as Record<keyof typeof SQL, StatementSync>;
    return this.#s;
  }

  /** A copy placed (again) at `at`. */
  record(p: Omit<Placement, "committedAt">): void {
    this.#q.record.run(p.projectId, p.path, p.blake3, p.sessionId ?? null, p.at);
  }

  get(projectId: string, path: string): Placement | undefined {
    const r = this.#q.get.get(projectId, path) as unknown as Row | undefined;
    return r === undefined ? undefined : toPlacement(r);
  }

  /** The project's placements, by path. */
  list(projectId: string): Placement[] {
    return (this.#q.list.all(projectId) as unknown as Row[]).map(toPlacement);
  }

  /** A never-committed placement `workspace gc` deleted (7G Task 11): its row goes; a committed one's never does. */
  forget(projectId: string, path: string): void {
    this.#q.forget.run(projectId, path);
  }

  /** A commit naming `paths` landed at `at`: each placement among them not yet committed is now; how many were. */
  committed(projectId: string, paths: readonly string[], at: number): number {
    return this.#cs.tx(() => paths.reduce((n, path) => n + Number(this.#q.committed.run(at, projectId, path).changes), 0));
  }
}
