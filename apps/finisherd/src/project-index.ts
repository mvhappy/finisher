// The `app.db` project index of the ProjectRegistry (`projects.ts`): where each project lives,
// when it was last opened and the name it last had (`project.list`, #318).
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

/** One indexed project; `name` is absent for rows written before #318 until it is read. */
export interface IndexedProject {
  readonly id: string;
  readonly dir: string;
  readonly lastOpened: number;
  readonly name?: string;
}

/** `<server-data>/app.db`: `projects(id, dir, last_opened, name)`. */
export class ProjectIndex {
  readonly #db: DatabaseSync;

  constructor(serverData: string) {
    mkdirSync(serverData, { recursive: true });
    this.#db = new DatabaseSync(join(serverData, "app.db"));
    this.#db.exec(
      "CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, dir TEXT NOT NULL, last_opened INTEGER NOT NULL)",
    );
    // #318: an additive column; older servers ignore it.
    const columns = this.#db.prepare("PRAGMA table_info(projects)").all() as { name: string }[];
    if (!columns.some((c) => c.name === "name")) {
      try {
        this.#db.exec("ALTER TABLE projects ADD COLUMN name TEXT");
      } catch (e) {
        // Another connection added it since the check.
        if (!/duplicate column/i.test(String(e))) throw e;
      }
    }
  }

  /** Records an open or a create; `name` (known at create) replaces the recorded one, else it stays. */
  touch(id: string, dir: string, name?: string): void {
    this.#db
      .prepare(
        "INSERT INTO projects (id, dir, last_opened, name) VALUES (?, ?, ?, ?) " +
          "ON CONFLICT(id) DO UPDATE SET dir = excluded.dir, last_opened = excluded.last_opened, name = COALESCE(excluded.name, name)",
      )
      .run(id, dir, Date.now(), name ?? null);
  }

  /** The name a project's file now gives, recorded for when its folder cannot be read. */
  setName(id: string, name: string): void {
    this.#db.prepare("UPDATE projects SET name = ? WHERE id = ?").run(name, id);
  }

  dirOf(id: string): string | undefined {
    const row = this.#db.prepare("SELECT dir FROM projects WHERE id = ?").get(id) as { dir?: string } | undefined;
    return row?.dir;
  }

  /** Every project folder the index records (review 7D codexo-13/14: the server-wide writable roots). */
  dirs(): string[] {
    return (this.#db.prepare("SELECT dir FROM projects").all() as { dir: string }[]).map((r) => r.dir);
  }

  /** Every indexed project, the most recently opened first. */
  list(): IndexedProject[] {
    const rows = this.#db.prepare("SELECT id, dir, last_opened, name FROM projects ORDER BY last_opened DESC, id").all() as {
      id: string;
      dir: string;
      last_opened: number;
      name: string | null;
    }[];
    return rows.map((r) => ({ id: r.id, dir: r.dir, lastOpened: r.last_opened, ...(r.name === null ? {} : { name: r.name }) }));
  }

  close(): void {
    this.#db.close();
  }
}
