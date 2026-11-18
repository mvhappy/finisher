// The processes of `agent-process-approval.test.ts` (plan 7D/7E auto modes, Task AM-Q6), run
// with plain `node`:
//   node agent-process-child.ts standin <args JSON>
//     a stand-in for a session's CLI process: waits for a line on stdin (the test records its pid
//     in the session's `provider.pid` first), then runs `shell`, which runs `command` (the
//     stand-in's grandchild), each passing its child's stdout through;
//   node agent-process-child.ts command <args JSON>
//     what an agent's command could do: reads the server's `console.key`, proves `console` over
//     the local socket (or pipe), asks for a confirmation code, answers the approval with it and
//     asks for a WebSocket ticket; prints {pid, exits} as one JSON line.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { confirmedCalls, type ProcessArgs } from "./agent-process-calls.ts";

const [role, json] = process.argv.slice(2);
if (json === undefined) throw new Error("usage: agent-process-child.ts standin|shell|command <args JSON>");
const args = JSON.parse(json) as ProcessArgs;

/** Runs this file as `next`, passing its stdout through, and exits with it. */
const run = (next: string): void => {
  const child = spawn(process.execPath, [fileURLToPath(import.meta.url), next, json], { stdio: ["ignore", "pipe", "inherit"] });
  child.stdout.pipe(process.stdout);
  child.once("close", (code) => process.exit(code ?? 1));
};

if (role === "standin") {
  process.stdin.once("data", () => run("shell"));
} else if (role === "shell") {
  // What a CLI's shell is between it and the command: the command is the stand-in's grandchild.
  run("command");
} else if (role === "command") {
  const exits = await confirmedCalls(args);
  process.stdout.write(`${JSON.stringify({ pid: process.pid, exits })}\n`);
  process.exit(0);
} else {
  throw new Error(`unknown role ${role}`);
}
