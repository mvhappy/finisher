// The processes of `agent-process-approval.test.ts` (plan 7D/7E auto modes, Task AM-Q6), run
// with plain `node`:
//   node agent-process-child.ts standin <args JSON>
//     a stand-in for a session's CLI process: waits for a line on stdin (the test records its pid
//     in the session's `provider.pid` first), then runs `shell`, which runs `command` (the
//     stand-in's grandchild), each passing its child's stdout through;
//   node agent-process-child.ts command <args JSON>
//     what an agent's command could do: reads the server's `console.key`, proves `console` over
//     the local socket (or pipe), asks for a confirmation code, answers the approval with it and
//     asks for a WebSocket ticket; prints {pid, exits} as one JSON line;
//   node agent-process-child.ts handoff <args JSON>  (`mode: "handoff"`, review B1; Unix only)
//     the same calls on a socket its own child (`connector`) connected, said hello on (so the
//     server pinned it), handed over (IPC) and left by exiting: the pinned peer is gone.
import { fork, spawn } from "node:child_process";
import { once } from "node:events";
import { connect, type Socket } from "node:net";
import { fileURLToPath } from "node:url";
import { confirmedCalls, type ProcessArgs } from "./agent-process-calls.ts";
import { hello, NdjsonClient, ok } from "./ndjson-client.ts";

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
  run(args.mode ?? "command");
} else if (role === "command") {
  const exits = await confirmedCalls(args);
  process.stdout.write(`${JSON.stringify({ pid: process.pid, exits })}\n`);
  process.exit(0);
} else if (role === "handoff") {
  const connector = fork(fileURLToPath(import.meta.url), ["connector", json], { stdio: ["ignore", "ignore", "inherit", "ipc"] });
  const [, socket] = (await once(connector, "message")) as [unknown, Socket];
  // Reaped before any call: the pid the server read at accept is a process that is gone.
  if (connector.exitCode === null) await once(connector, "exit");
  const exits = await confirmedCalls(args, NdjsonClient.fromStream(socket));
  process.stdout.write(`${JSON.stringify({ pid: process.pid, connector: connector.pid, exits })}\n`);
  process.exit(0);
} else if (role === "connector") {
  const socket = connect(args.info.socket);
  await once(socket, "connect");
  // One round trip before the handover: the server reads the peer pid at accept, before it
  // answers anything, so a reply proves it pinned this process. Without it a late accept on a
  // slow runner would read macOS's LOCAL_PEERPID after the parent had used the socket (a write,
  // or just registering it for polling), and LOCAL_PEERPID names the last process to use the
  // socket, not the one that connected (Linux's SO_PEERCRED keeps the connector): the parent,
  // alive, would be pinned and no `peerGone` follow.
  ok((await hello(NdjsonClient.fromStream(socket))).exit);
  process.send!("socket", socket, () => process.exit(0));
} else {
  throw new Error(`unknown role ${role}`);
}
