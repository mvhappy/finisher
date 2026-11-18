// The processes of `agent-process-approval.test.ts` (plan 7D/7E auto modes, Task AM-Q6), run
// with plain `node`:
//   node agent-process-child.ts standin <args JSON>
//     a stand-in for a session's CLI process: waits for a line on stdin (the test records its pid
//     in the session's `provider.pid` first), then runs `command` as its child and passes the
//     child's stdout through;
//   node agent-process-child.ts command <args JSON>
//     what an agent's command could do: reads the server's `console.key`, proves `console` over
//     the local socket (or pipe), asks for a confirmation code, answers the approval with it and
//     asks for a WebSocket ticket; prints {pid, exits} as one JSON line.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { confirmedCalls, type ProcessArgs } from "./agent-process-calls.ts";

const [role, json] = process.argv.slice(2);
if (json === undefined) throw new Error("usage: agent-process-child.ts standin|command <args JSON>");
const args = JSON.parse(json) as ProcessArgs;

if (role === "standin") {
  process.stdin.once("data", () => {
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), "command", json], { stdio: ["ignore", "pipe", "inherit"] });
    child.stdout.pipe(process.stdout);
    child.once("exit", (code) => process.exit(code ?? 1));
  });
} else if (role === "command") {
  const exits = await confirmedCalls(args);
  process.stdout.write(`${JSON.stringify({ pid: process.pid, exits })}\n`);
  process.exit(0);
} else {
  throw new Error(`unknown role ${role}`);
}
