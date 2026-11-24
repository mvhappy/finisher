// The relative location path grammar's shared vectors (arch D40): `locationPathProblem` is the
// twin of fin-core's `check_location_path`, and both read one table
// (`crates/fin-core/src/model/asset_location_vectors.json`), so the two cannot drift.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { locationPathProblem } from "../src/media/roots.ts";

const VECTORS = join(import.meta.dirname, "../../../crates/fin-core/src/model/asset_location_vectors.json");
const table = JSON.parse(readFileSync(VECTORS, "utf8")) as { accept: string[]; refuse: Array<{ path: string; reason: string }> };

describe("the location path grammar's shared vectors", () => {
  test("every_accepted_path_is_accepted", () => {
    expect(table.accept.length).toBeGreaterThan(0);
    for (const p of table.accept) expect(locationPathProblem(p), JSON.stringify(p)).toBeUndefined();
  });

  test("every_refused_path_names_fin_cores_reason", () => {
    for (const reason of ["colon", "windowsChar", "trailingDotOrSpace", "reservedName"]) expect(table.refuse.some((r) => r.reason === reason), reason).toBe(true);
    for (const { path, reason } of table.refuse) expect(locationPathProblem(path), JSON.stringify(path)).toBe(reason);
  });
});
