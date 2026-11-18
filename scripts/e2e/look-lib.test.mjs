import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { descendantsOf, findProcs, mediaWorkers, MEDIA_WORKER } from "./look-lib.mjs";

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
