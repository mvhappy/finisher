// `startServer` waits for the server's readiness (its `finisherd.json`) or its exit, not for a
// wall-clock deadline (#1051, `scripts/e2e/lib.mjs` `START_TIMEOUT_MS`, which `record.test.ts`'s
// server shares): on the loaded land runner finisherd took over 30 s to boot and
// `pnpm eval check` failed every task with "timed out waiting for finisherd.json". The test's
// clock (vitest's, `Date` and `setTimeout`) is moved on instead of waited for: the fake server
// becomes ready only after ten minutes of it have passed.
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, expect, it, vi } from "vitest";
import { startServer, stopServer } from "./server.ts";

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

it("a server that becomes ready after any wall-clock bound has passed is still started (#1051)", async () => {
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
  const prev = { cmd: process.env.E2E_SERVER_CMD, bound: process.env.E2E_START_TIMEOUT_MS };
  process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", fake, "{serverData}"]);
  delete process.env.E2E_START_TIMEOUT_MS;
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
    // Ten minutes pass (a loaded host) with the server not ready, the start polling all along.
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(settled ? await starting : "still waiting").toBe("still waiting");
    writeFileSync(join(dataDir, "go"), "");
    // Each poll of the start, until the fake has seen `go` and written its file.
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
    for (const [k, v] of [["E2E_SERVER_CMD", prev.cmd], ["E2E_START_TIMEOUT_MS", prev.bound]] as const) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  }
}, 60_000);
