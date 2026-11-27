import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { copyJobAside, descendantsOf, findProcs, mediaWorkers, MEDIA_WORKER } from "./look-lib.mjs";

// The look scenario SIGKILLs the warm media worker: it must only ever find the workers of the
// finisherd it started, never another run's (other checkouts' tests share the machine).
const row = (pid, ppid, args) => ({ pid, ppid, args });

test("descendants are found through every level, and nothing outside the tree", () => {
  const table = [row(1, 0, "init"), row(10, 1, "finisherd"), row(11, 10, "fin-sandbox launch"), row(12, 11, "fin-workers media"), row(13, 10, "fin-workers watchdog 10"), row(20, 1, "other finisherd"), row(21, 20, "fin-workers media")];
  assert.deepEqual(descendantsOf(10, table).sort((a, b) => a - b), [11, 12, 13]);
  assert.deepEqual(descendantsOf(20, table), [21]);
  assert.deepEqual(descendantsOf(99, table), []);
  // A cycle in a racy table ends.
  assert.deepEqual(descendantsOf(30, [row(31, 30, "a"), row(30, 31, "b")]), [31]);
});

test("the media-worker pattern takes a warm worker, not a replay or the watchdog", () => {
  assert.match("/x/fin-workers media", MEDIA_WORKER);
  assert.match('"C:\\x\\fin-workers.exe" media --x', MEDIA_WORKER);
  assert.doesNotMatch("/x/fin-workers media --replay j", MEDIA_WORKER);
  assert.doesNotMatch("/x/fin-workers watchdog 12", MEDIA_WORKER);
});

test("mediaWorkers needs the root it may kill below", () => {
  assert.throws(() => mediaWorkers(), /root/);
  assert.throws(() => mediaWorkers(0), /root/);
});

test("findProcs below a root sees that root's children only", { skip: process.platform === "win32" }, async () => {
  const child = spawn("sleep", ["30"], { stdio: "ignore" });
  const other = spawn("sleep", ["30"], { stdio: "ignore" });
  try {
    const sleeps = /(^|\/)sleep 30$/;
    const mine = findProcs(sleeps, process.pid);
    assert.ok(mine.includes(child.pid) && mine.includes(other.pid), `own children ${mine}`);
    assert.deepEqual(findProcs(sleeps, child.pid), []);
  } finally {
    child.kill("SIGKILL");
    other.kill("SIGKILL");
  }
});

// #282: `dest/in` is shared by the jobs a scenario copies aside; a truncated JSON file an earlier,
// vanished job left there (and this job lacks) must not hold the copy until `stop()`.
test("copyJobAside judges only the files it copied this pass", async () => {
  const root = mkdtempSync(join(tmpdir(), "fin-look-lib-"));
  try {
    const jobs = join(root, "jobs");
    const inDir = join(jobs, "j1", "in");
    mkdirSync(inDir, { recursive: true });
    // copyJobAside's default list: the inputs and their binding too, written last (#327, #735).
    for (const f of ["snapshot.json", "manifest.json", "params.json", "inputs.json", "inputs.local.json"]) writeFileSync(join(inDir, f), JSON.stringify({ f }));
    const dest = join(root, "aside");
    mkdirSync(join(dest, "in"), { recursive: true });
    writeFileSync(join(dest, "in", "svg-checks.json"), '{"version": 1, "che');
    const deadline = Date.now() + 5_000;
    const found = await copyJobAside(jobs, dest, () => Date.now() > deadline);
    assert.equal(found, join(jobs, "j1"));
    assert.deepEqual(JSON.parse(readFileSync(join(dest, "in", "params.json"), "utf8")), { f: "params.json" });
    assert.deepEqual(JSON.parse(readFileSync(join(dest, "in", "inputs.local.json"), "utf8")), { f: "inputs.local.json" });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

// The layers scenario's step 10 (6E Task 19): a look's host writes a size class it checked
// mid-job into `in/template-checks.json`, after the first copy; `follow` keeps copying it until
// the look ends, so the replay draws with what the look drew with.
test("copyJobAside follows a file the host rewrites until the look ends", async () => {
  const root = mkdtempSync(join(tmpdir(), "fin-look-lib-"));
  try {
    const jobs = join(root, "jobs");
    const inDir = join(jobs, "j1", "in");
    mkdirSync(inDir, { recursive: true });
    for (const f of ["snapshot.json", "manifest.json", "params.json", "inputs.json", "inputs.local.json"]) writeFileSync(join(inDir, f), JSON.stringify({ f }));
    const checks = (side) => JSON.stringify({ version: 1, checks: [{ fingerprint: "fp", blake3: "b", ...(side === undefined ? {} : { side }) }] });
    writeFileSync(join(inDir, "template-checks.json"), checks());
    const dest = join(root, "aside");
    let done = false;
    const copied = copyJobAside(jobs, dest, () => done, undefined, { follow: ["template-checks.json"] });
    // The first copy is taken, then the host answers the look's size question.
    await new Promise((r) => setTimeout(r, 50));
    writeFileSync(join(inDir, "template-checks.json"), checks(1024));
    await new Promise((r) => setTimeout(r, 50));
    done = true;
    assert.equal(await copied, join(jobs, "j1"));
    assert.equal(JSON.parse(readFileSync(join(dest, "in", "template-checks.json"), "utf8")).checks[0].side, 1024);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
