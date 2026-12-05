// The commit temporaries' record kept true to the jobs (`exportRecordSettler`, #942 review round 4):
// a file export's step entries (`<job>:<role>:<i>`) are looked up by their job, and a pending
// removal (`<job>:remove:<i>`) is never settled, so it is never pruned before its removal settles.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { afterEach, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { exportRecordSettler, MAX_EXPORT_RECORDS, readExportRecord, recordExport, settleExports } from "../src/media/exports-record.ts";

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

const entry = (job: string) => ({ job, path: `/exports/${job.replaceAll(":", "-")}.vtt`, host: "h", pid: 1 });

test("a pending removal is never settled by its job's lookup, and never pruned", async () => {
  const serverData = mkdtempSync(join(tmpdir(), "fin-exports-record-"));
  dirs.push(serverData);
  for (const job of ["J:remove:0", "J:stage:0", "K"]) await recordExport(serverData, entry(job));
  const asked: string[] = [];
  // Every job is gone from the store (a pruned job's folder and row).
  const engine = { onDone: () => undefined, get: (id: string) => (asked.push(id), Effect.fail(finError("JOB_NOT_FOUND", "no such job", { job: id }))) };
  await exportRecordSettler(serverData, engine as never, "media.render");
  expect(asked.sort()).toEqual(["J", "K"]);
  const settled = Object.fromEntries((await readExportRecord(serverData)).map((e) => [e.job, e.settled === true]));
  expect(settled).toEqual({ "J:remove:0": false, "J:stage:0": true, K: true });
  // Not by a settle of its job either, so the pruning past the limit keeps it.
  await settleExports(serverData, (id) => id.startsWith("J"));
  for (let i = 0; i <= MAX_EXPORT_RECORDS; i++) await recordExport(serverData, { ...entry(`F${i}`), settled: true });
  expect((await readExportRecord(serverData)).filter((e) => e.job === "J:remove:0").map((e) => e.settled === true)).toEqual([false]);
});
