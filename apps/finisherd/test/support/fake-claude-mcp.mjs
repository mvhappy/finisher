// A stand-in for `claude --setting-sources user --settings <file> mcp serve` (Gitea #296): it
// answers MCP `initialize` and `tools/call {name: "Bash"}` over stdio as 2.1.327 does, and logs
// its argv and the settings file it was given next to itself (`calls.jsonl`). `argv[2]` is the
// mode: `run` runs the command with `/bin/sh -c` (no sandbox: what Linux does when its sandbox
// cannot start), `refuse` answers the call `isError` (what macOS does when Seatbelt's apply
// fails), `exit` leaves before answering anything, `garble` runs it as `run` does but answers
// text that is not the tool's JSON.
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const [mode, ...argv] = process.argv.slice(2);
const settingsAt = argv.indexOf("--settings");
const settings = settingsAt < 0 ? null : readFileSync(argv[settingsAt + 1], "utf8");
appendFileSync(join(dirname(fileURLToPath(import.meta.url)), "calls.jsonl"), `${JSON.stringify({ argv, settings, cwd: process.cwd() })}\n`);
if (mode === "exit") process.exit(2);

const send = (o) => process.stdout.write(`${JSON.stringify({ ...o, jsonrpc: "2.0" })}\n`);
let buf = "";
process.stdin.on("data", (b) => {
  buf += b;
  for (let i = buf.indexOf("\n"); i >= 0; i = buf.indexOf("\n")) {
    const line = buf.slice(0, i);
    buf = buf.slice(i + 1);
    const m = JSON.parse(line);
    if (m.method === "initialize") send({ id: m.id, result: { protocolVersion: "2025-06-18", capabilities: { tools: { listChanged: true } }, serverInfo: { name: "claude/tengu", version: "2.1.327" } } });
    else if (m.method === "tools/call" && m.params?.name === "Bash") {
      if (mode === "refuse") {
        send({ id: m.id, result: { content: [{ type: "text", text: "Exit code 71\nsandbox-exec: sandbox_apply: Operation not permitted" }], isError: true } });
        continue;
      }
      let stdout = "";
      try {
        stdout = execFileSync("/bin/sh", ["-c", m.params.arguments.command], { encoding: "utf8", timeout: 15_000 });
      } catch (e) {
        stdout = String(e.stdout ?? "");
      }
      const text = mode === "garble" ? "garbled" : JSON.stringify({ stdout: stdout.trimEnd(), stderr: "", interrupted: false, isImage: false, noOutputExpected: false });
      send({ id: m.id, result: { content: [{ type: "text", text }] } });
    }
  }
});
