// The `app.db` project index (`project-index.ts`): the name column and the list (#318).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { afterEach, expect, test } from "vitest";
import { ProjectIndex } from "../src/project-index.ts";

let tmp: string | undefined;
afterEach(() => {
  if (tmp !== undefined) rmSync(tmp, { recursive: true, force: true });
});

test("project_index_adds_the_name_column_to_an_old_app_db", () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-index-"));
  mkdirSync(tmp, { recursive: true });
  const old = new DatabaseSync(join(tmp, "app.db"));
  old.exec("CREATE TABLE projects (id TEXT PRIMARY KEY, dir TEXT NOT NULL, last_opened INTEGER NOT NULL)");
  old.prepare("INSERT INTO projects VALUES ('01old', '/old', 1)").run();
  old.close();
  const index = new ProjectIndex(tmp);
  try {
    expect(index.list()).toEqual([{ id: "01old", dir: "/old", lastOpened: 1 }]);
    index.touch("01new", "/new", "New");
    index.setName("01old", "Old");
    expect(index.list()).toEqual([
      { id: "01new", dir: "/new", lastOpened: expect.any(Number), name: "New" },
      { id: "01old", dir: "/old", lastOpened: 1, name: "Old" },
    ]);
    // A touch without a name keeps the one recorded.
    index.touch("01new", "/moved");
    expect(index.list()[0]).toMatchObject({ id: "01new", dir: "/moved", name: "New" });
  } finally {
    index.close();
  }
  // Opening it again does not add the column twice.
  new ProjectIndex(tmp).close();
});

