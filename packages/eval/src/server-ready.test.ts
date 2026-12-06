// `startServer` waits for the server's readiness (its `finisherd.json`) or its exit (#1051): on the
// loaded land runner finisherd took over 30 s to boot and `pnpm eval check` failed every task with
// "timed out waiting for finisherd.json" (`scripts/e2e/lib.mjs`'s old 30 s bound, which
// `record.test.ts`'s server shares). A run's start still gives up after its own limit (10 min,
// `start-timeout.ts`), so a server that never becomes ready cannot hang a run. The test's clock
// (vitest's `Date` and `setTimeout`) is moved on instead of waited for.
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, expect, it, vi } from "vitest";
import { startServer, stopServer } from "./server.ts";
import { EVAL_START_TIMEOUT_MS, startTimeoutMs } from "./start-timeout.ts";

const roots: string[] = [];
const pids: number[] = [];
afterEach(() => {
  vi.useRealTimers();
});
afterAll(() => {
  for (const pid of pids) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // gone
    }
  }
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});

/** Waits for `what` on the event loop (`setImmediate`: real, while the test's timers are not). */
const until = async (what: () => boolean): Promise<void> => {
  while (!what()) await new Promise((r) => setImmediate(r));
};

it("a server that becomes ready long after the old 30 s bound, within the run's limit, is started (#1051)", async () => {
  const root = realpathSync(mkdtempSync(join(realpathSync(existsSync("/tmp") ? "/tmp" : tmpdir()), "fe-ready-"))); // no /tmp on Windows
  roots.push(root);
  const dataDir = join(root, "server");
  // The fake server records its pid, then writes its `finisherd.json` once the test says `go`.
  const fake = `const fs = require("node:fs"), p = require("node:path"), d = process.argv[1];
fs.writeFileSync(p.join(d, "fake.pid"), String(process.pid));
const t = setInterval(() => {
  if (!fs.existsSync(p.join(d, "go"))) return;
  clearInterval(t);
  fs.writeFileSync(p.join(d, "finisherd.json"), JSON.stringify({ pid: process.pid, socket: p.join(d, "run", "fin.sock"), wsPort: 1 }));
  setInterval(() => {}, 1e6);
}, 20);`;
  const restore = fakeServerEnv(fake);
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    let settled = false;
    const starting = startServer({ dataDir, settings: { finPath: "fin" } }).then(
      (server) => ({ server }),
      (error: unknown) => ({ error }),
    );
    void starting.then(() => (settled = true));
    await until(() => existsSync(join(dataDir, "fake.pid")));
    const pid = Number(readFileSync(join(dataDir, "fake.pid"), "utf8"));
    pids.push(pid);
    // Nine minutes pass (a loaded host) with the server not ready, the start polling all along.
    await vi.advanceTimersByTimeAsync(EVAL_START_TIMEOUT_MS - 60_000);
    expect(settled ? await starting : "still waiting").toBe("still waiting");
    writeFileSync(join(dataDir, "go"), "");
    // The fake (a real process, polling on real time) writes its file first: stepping the test's
    // clock before then could use up the minute left while a loaded host has not yet run it.
    await until(() => existsSync(join(dataDir, "finisherd.json")));
    // Each poll of the start, until it has read the file.
    while (!settled) {
      await vi.advanceTimersByTimeAsync(25);
      await new Promise((r) => setImmediate(r));
    }
    const got = await starting;
    if ("error" in got) throw got.error;
    const server = got.server;
    expect(server.pid).toBe(pid);
    vi.useRealTimers();
    await stopServer(server);
  } finally {
    restore();
  }
}, 60_000);

it("a server that never becomes ready is given up on at the run's limit, and has exited by then", async () => {
  const root = realpathSync(mkdtempSync(join(realpathSync(existsSync("/tmp") ? "/tmp" : tmpdir()), "fe-ready-")));
  roots.push(root);
  const dataDir = join(root, "server");
  const restore = fakeServerEnv(`require("node:fs").writeFileSync(require("node:path").join(process.argv[1], "fake.pid"), String(process.pid)); setInterval(() => {}, 1e6);`);
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    let settled = false;
    const starting = startServer({ dataDir, settings: { finPath: "fin" } }).then(
      () => "started",
      (error: unknown) => (error as Error).message,
    );
    void starting.then(() => (settled = true));
    await until(() => existsSync(join(dataDir, "fake.pid")));
    const pid = Number(readFileSync(join(dataDir, "fake.pid"), "utf8"));
    pids.push(pid);
    await vi.advanceTimersByTimeAsync(EVAL_START_TIMEOUT_MS - 1_000);
    expect(settled ? await starting : "still waiting").toBe("still waiting");
    while (!settled) {
      await vi.advanceTimersByTimeAsync(25);
      await new Promise((r) => setImmediate(r));
    }
    expect(await starting).toMatch(/timed out waiting for finisherd\.json/);
    expect(alive(pid)).toBe(false);
  } finally {
    restore();
  }
}, 60_000);

it("the limit: the caller's, else E2E_START_TIMEOUT_MS, else FIN_EVAL_START_TIMEOUT_MS, else 10 min; a bad value is refused", () => {
  expect(startTimeoutMs(undefined, {})).toBe(10 * 60_000);
  expect(startTimeoutMs(undefined, { FIN_EVAL_START_TIMEOUT_MS: "120000" })).toBe(120_000);
  expect(startTimeoutMs(undefined, { FIN_EVAL_START_TIMEOUT_MS: "120000", E2E_START_TIMEOUT_MS: "1500" })).toBe(1500);
  expect(startTimeoutMs(5, { E2E_START_TIMEOUT_MS: "1500" })).toBe(5);
  for (const bad of ["0", "-5", "ten"]) expect(() => startTimeoutMs(undefined, { FIN_EVAL_START_TIMEOUT_MS: bad })).toThrow(/FIN_EVAL_START_TIMEOUT_MS must be a positive number/);
});

/** Points the start at the fake server `script` (no e2e bound, no eval override); answers the undo. */
function fakeServerEnv(script: string): () => void {
  const keys = ["E2E_SERVER_CMD", "E2E_START_TIMEOUT_MS", "FIN_EVAL_START_TIMEOUT_MS"] as const;
  const prev = keys.map((k) => [k, process.env[k]] as const);
  process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", script, "{serverData}"]);
  delete process.env.E2E_START_TIMEOUT_MS;
  delete process.env.FIN_EVAL_START_TIMEOUT_MS;
  return () => {
    for (const [k, v] of prev) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  };
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}
