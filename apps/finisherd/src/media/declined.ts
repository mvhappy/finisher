// The changed files a person kept the old one over (6E plan Task 28, owner decision 2026-11-27;
// media migration 0004): `fin asset refresh --keep` adds the new file's fingerprint, and that file
// is then never refreshed to on its own (Task 27 condition 7), nor listed or offered again
// (`--all`, the console), for any asset, vetted or not. Kept in `control.db`, never in a project;
// a record that removes the asset drops its rows. The vetted row's own `declined` (Task 25's
// column) is read too, as earlier declines.
import type { DatabaseSync, StatementSync } from "node:sqlite";
import type { CommittedTx } from "@finisher/core-types";
// The `media` chain registers there (its migration 0004 is this table).
import "./linked-folders.ts";

export class DeclinedFiles {
  readonly #clock: () => number;
  readonly #add: StatementSync;
  readonly #list: StatementSync;
  readonly #drop: StatementSync;

  constructor(db: DatabaseSync, clock: () => number = Date.now) {
    this.#clock = clock;
    this.#add = db.prepare("INSERT INTO declined_files (projectId, asset, fingerprint, declinedAt) VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING");
    this.#list = db.prepare("SELECT fingerprint FROM declined_files WHERE projectId = ? AND asset = ? ORDER BY declinedAt, fingerprint");
    this.#drop = db.prepare("DELETE FROM declined_files WHERE projectId = ? AND asset = ?");
  }

  /** A person kept the old file of `asset` over the one `fingerprint` names. */
  add(projectId: string, asset: string, fingerprint: string): void {
    this.#add.run(projectId, asset, fingerprint, this.#clock());
  }

  list(projectId: string, asset: string): string[] {
    return (this.#list.all(projectId, asset) as Array<{ fingerprint: string }>).map((r) => r.fingerprint);
  }

  /** Any record written: an asset it removed loses its rows. */
  recorded(projectId: string, c: Pick<CommittedTx, "diff">): void {
    for (const ch of c.diff.changes) if (ch.kind === "asset" && ch.change === "removed") this.#drop.run(projectId, ch.id);
  }
}
