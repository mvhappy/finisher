// A stop right after a start (#615): finisherd prewarms its path worker as it starts, and a
// SIGTERM that arrives while that thread still loads must end the server with exit code 0, not
// the exit guard's SIGKILL (`agent/exit-guard.ts` `quiesce`). The server is stopped as soon as its
// `finisherd.json` appears, polled closer than `startServer` does, where the load is likeliest
// still running; before the fix some such stops ended by SIGKILL (about half by hand, fewer
// under vitest), so the deterministic proof is `agent-path-worker.test.ts`; this one guards the wiring.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";

const MAIN = new URL("../src/main.ts", import.meta.url);
const RUNS = 20;

test.skipIf(process.platform === "win32")("a SIGTERM as soon as the server is ready exits 0, every time (#615)", async () => {
  const ends: string[] = [];
  for (let i = 0; i < RUNS; i++) {
    const tmp = mkdtempSync(join(tmpdir(), "finisherd-stop-"));
    try {
      const child = spawn(process.execPath, [MAIN.pathname, "--server-data", join(tmp, "server-data")], { stdio: ["ignore", "ignore", "pipe"] });
      let err = "";
      child.stderr.setEncoding("utf8").on("data", (d: string) => (err += d));
      const exited = new Promise<string>((resolve) => child.once("exit", (code, signal) => resolve(`${code} ${signal}`)));
      const deadline = Date.now() + 60_000;
      while (!existsSync(join(tmp, "server-data", "finisherd.json"))) {
        if (child.exitCode !== null || Date.now() > deadline) throw new Error(`finisherd did not become ready: ${err}`);
        await new Promise((r) => setTimeout(r, 2));
      }
      child.kill("SIGTERM");
      const end = await exited;
      ends.push(end === "0 null" ? end : `${end}: ${err}`);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  }
  expect(ends).toEqual(Array.from({ length: RUNS }, () => "0 null"));
}, 300_000);
