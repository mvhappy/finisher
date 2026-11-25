// A decision's project files read off the event loop (#530 re-check; `file-cache.ts`
// `prefetchFiles`): an unchanged file's bytes never cross, so the read the main thread kept is
// captured with the key it sent. A cache cleared before the layers run never loses it (a trusted
// file's denies still apply), and an unchanged answer with no read held for its key fails closed.
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { prefetchFiles, RACY_MS, readCached, withSnapshot } from "../src/agent/file-cache.ts";
import { type PathJob, runPathJob } from "../src/agent/path-job.ts";
import type { PathWorker } from "../src/agent/path-worker.ts";
import { projectFiles, projectLayer, projectRules } from "../src/agent/trust.ts";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "file-snapshot-"));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** A worker that runs each job in-process, on this host's file system. */
const inProcess = { run: async (job: PathJob) => runPathJob(job, process.platform) } as unknown as PathWorker;

/** A trusted rules file older than the cache's racy window, and its trust row. */
function trustedRules() {
  const bytes = Buffer.from(JSON.stringify({ rules: [{ id: "no-rm", effect: "deny", command: "tool:Bash(rm *)" }] }));
  const f = join(dir, "finisher.rules.json");
  writeFileSync(f, bytes);
  const old = new Date(Date.now() - 60_000);
  utimesSync(f, old, old);
  return { projectId: "p", rulesHash: `sha256:${createHash("sha256").update(bytes).digest("hex")}`, trustedAt: 0, by: "x" };
}

test("an unchanged file's kept read is captured with its key: a cache cleared before the layers run still applies its denies", async () => {
  const trust = trustedRules();
  // Past the racy window of its ctime (which `utimes` cannot set back): a read of it is kept.
  await new Promise((r) => setTimeout(r, RACY_MS + 300));
  // Decision 1 reads and keeps the file.
  const s1 = await prefetchFiles(projectFiles(dir), inProcess);
  expect(withSnapshot(s1, () => projectRules(dir, trust)).rules.map((r) => r.id)).toEqual(["no-rm"]);
  // Decision 2 sends the kept key: no bytes cross.
  const s2 = await prefetchFiles(projectFiles(dir), inProcess);
  const got = s2.files.get(join(dir, "finisher.rules.json"));
  expect(got !== undefined && "key" in got && got.bytes === undefined).toBe(true);
  // Before its layers run, other decisions' slots clear the cache (`CACHE_MAX`).
  for (let i = 0; i < 1100; i++) withSnapshot({ files: new Map([[`/x${i}`, { key: `k${i}`, racy: false, mode: 0o644, bytes: new Uint8Array([123, 125]) }]]), late: false }, () => readCached(`/x${i}`, `s${i}`, (j) => j));
  const p2 = withSnapshot(s2, () => projectRules(dir, trust));
  expect(s2.late).toBe(false);
  expect(p2.status).toBe("trusted");
  expect(projectLayer(p2).map((r) => r.id)).toEqual(["no-rm"]);
});

test("an unchanged answer with no read held for its key fails closed: the snapshot is late", async () => {
  trustedRules();
  // A worker that says the file is unchanged by a key this thread never kept.
  const odd = { run: async () => ({ files: projectFiles(dir).map(() => ({ key: "elsewhere", racy: false, mode: 0o644 })) }) } as unknown as PathWorker;
  expect((await prefetchFiles(projectFiles(dir), odd)).late).toBe(true);
});
