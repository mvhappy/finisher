// `startServer` on a server that never becomes ready (batch B review): it throws only once the
// child has exited, so a caller's cleanup (`check`'s `removeServerData`) never races a live
// process. The fake server records its pid and waits forever; the start timeout is short.
import { mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { startServer } from "./server.ts";

// Read by `scripts/e2e/lib.mjs` when `startServer` first loads it, so set before any start.
process.env.E2E_START_TIMEOUT_MS = "1500";

const roots: string[] = [];
const pids: number[] = [];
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

const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

describe("a server that never becomes ready", () => {
  it("startServer throws after the child has exited, not before", async () => {
    const root = realpathSync(mkdtempSync(join(realpathSync("/tmp"), "fe-start-")));
    roots.push(root);
    const dataDir = join(root, "server");
    const fake = `require("node:fs").writeFileSync(require("node:path").join(process.argv[1], "fake.pid"), String(process.pid)); setInterval(() => {}, 1e6);`;
    const prev = process.env.E2E_SERVER_CMD;
    process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", fake, "{serverData}"]);
    try {
      await expect(startServer({ dataDir, settings: { finPath: "fin" } })).rejects.toThrow(/finisherd\.json/);
    } finally {
      if (prev === undefined) delete process.env.E2E_SERVER_CMD;
      else process.env.E2E_SERVER_CMD = prev;
    }
    const pid = Number(readFileSync(join(dataDir, "fake.pid"), "utf8"));
    pids.push(pid);
    // Right away: no event-loop turn between the throw and this check reaps a child left running.
    expect(alive(pid)).toBe(false);
  }, 30_000);
});
