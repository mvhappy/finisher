// The probe plugin fixture honours `shutdown` (Decision 36: a worker asked to go exits; the host
// kills one only after the grace). A probe that sat out the grace made every warm test pay it.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { expect, onTestFinished, test } from "vitest";

const PROBE = fileURLToPath(new URL("./fixtures/plugins/probe/main.mjs", import.meta.url));

test("probe_exits_on_shutdown_with_stdin_open", async () => {
  const child = spawn(process.execPath, [PROBE, "--warm"], { stdio: ["pipe", "pipe", "inherit"] });
  // A probe that does not go (the bug) is not left running after the test's timeout.
  onTestFinished(() => void (child.exitCode === null && child.signalCode === null && child.kill("SIGKILL")));
  const exited = once(child, "exit");
  const lines = createInterface({ input: child.stdout });
  const [first] = await once(lines, "line");
  expect(JSON.parse(first)).toMatchObject({ t: "hello", warm: true });
  // The host's end of stdin stays open: the probe has to go on its own.
  child.stdin.write(`${JSON.stringify({ v: 1, t: "shutdown", seq: 1 })}\n`);
  const [code, signal] = await exited;
  expect({ code, signal }).toEqual({ code: 0, signal: null });
});
