// Every FileHandle a test opens is closed by the time it ends (#518, #647, #648). One left open
// is found two ways after each test: a forced GC closes an unreachable one, which Node 24
// reports as a process warning ("Closing file descriptor N on garbage collection") and newer
// Node as an uncaught `ERR_INVALID_STATE`; one still reachable (a copy waiting on something
// the test holds) is still open under the test's folder. Once after the last test, the GC again.
import { readdirSync, readlinkSync } from "node:fs";
import { join, sep } from "node:path";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { afterAll, beforeAll, expect } from "vitest";

setFlagsFromString("--expose-gc");
const gc = runInNewContext("gc") as () => void;
const gcClosed: string[] = [];
const onUncaught = (e: unknown) => {
  const err = e as { code?: unknown; message?: unknown } | null;
  if (err?.code === "ERR_INVALID_STATE" && String(err.message).includes("garbage collection")) gcClosed.push(String(err.message));
};
const onWarning = (w: Error) => {
  if (w.name === "Warning" && /on garbage collection/.test(w.message)) gcClosed.push(w.message);
};

/** The handles a forced GC closes now. */
async function closedByGc(): Promise<string[]> {
  for (let i = 0; i < 3; i++) {
    gc();
    await new Promise((r) => setImmediate(r));
  }
  return gcClosed.splice(0);
}

/**
 * The files under `dir` this process holds open (Linux's `/proc`; elsewhere none are known). A
 * handle left open by a copy that never ends is found here even while it is still reachable,
 * when no GC can close it.
 */
function openUnder(dir: string): string[] {
  let fds: string[];
  try {
    fds = readdirSync("/proc/self/fd");
  } catch {
    return [];
  }
  return fds.flatMap((fd) => {
    try {
      const target = readlinkSync(join("/proc/self/fd", fd));
      return target.startsWith(dir + sep) ? [target] : [];
    } catch {
      return [];
    }
  });
}

/** Installs the file's collectors (call once, at the top level of a test file) and the final GC check. */
export function watchHandleLeaks(): void {
  beforeAll(() => {
    process.on("uncaughtException", onUncaught);
    process.on("warning", onWarning);
  });
  afterAll(async () => {
    try {
      expect(await closedByGc(), "FileHandles closed by the GC").toEqual([]);
    } finally {
      process.off("uncaughtException", onUncaught);
      process.off("warning", onWarning);
    }
  });
}

/**
 * The handles a test left: closed by a forced GC, or still open under `dir`. Called in the
 * test's own afterEach, so a leak fails the test that made it (never the next one). A released
 * copy may still be closing its handle on the threadpool: it gets up to 1 s, so only a handle
 * that stays open counts (a loaded host must not flake the check).
 */
export async function handlesLeft(dir: string): Promise<{ closedByGc: string[]; leftOpen: string[] }> {
  const closed = await closedByGc();
  let left = openUnder(dir);
  for (let waited = 0; left.length > 0 && waited < 1000; waited += 20) {
    // wall-clock: a released copy's close runs on the threadpool with nothing to await; bounded grace, moved from asset-url.test.ts
    await new Promise((r) => setTimeout(r, 20));
    left = openUnder(dir);
  }
  return { closedByGc: closed, leftOpen: left };
}
