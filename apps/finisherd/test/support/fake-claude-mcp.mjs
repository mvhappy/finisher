// A stand-in for `claude --setting-sources user --settings <file> mcp serve` (Gitea #296): it
// answers MCP `initialize` and `tools/call {name: "Bash"}` over stdio as 2.1.327 does, and logs
// its argv and the settings file it was given next to itself (`calls.jsonl`). `argv[2]` is the
// mode: `run` runs the command with `/bin/sh -c` (no sandbox: what Linux does when its sandbox
// cannot start), `refuse` answers the call `isError` (what macOS does when Seatbelt's apply
// fails), `exit` leaves before answering anything, `garble` runs it as `run` does but answers
// text that is not the tool's JSON, `open` runs it as `run` does but applies no read deny (a CLI
// version that does not merge `Read` denies into its Bash sandbox, #189), `noholes` as `run` but
// applies no `allowRead` hole (a version before 2.1.325). `run` and `garble` refuse
// a Node `fs.readFileSync` of a path the settings' `Read(//p)` / `Read(//p/**)` denies cover outside
// `sandbox.filesystem.allowRead` (`EPERM`, as Seatbelt answers): a preload in `NODE_OPTIONS`.
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const [mode, ...argv] = process.argv.slice(2);
const settingsAt = argv.indexOf("--settings");
const settings = settingsAt < 0 ? null : readFileSync(argv[settingsAt + 1], "utf8");
appendFileSync(join(dirname(fileURLToPath(import.meta.url)), "calls.jsonl"), `${JSON.stringify({ argv, settings, cwd: process.cwd() })}\n`);
if (mode === "exit") process.exit(2);

/** The settings' read denies as `{deny: [[path, subtree]], allow: [path]}` (rules `Read(//p)`, `Read(//p/**)`). */
function readDenies(body) {
  const o = body === null ? {} : JSON.parse(body);
  const deny = (o.permissions?.deny ?? []).flatMap((r) => {
    const m = /^Read\(\/(\/.*?)(\/\*\*)?\)$/.exec(r);
    return m === null || m[1].includes("*") ? [] : [[m[1], m[2] !== undefined]];
  });
  // `sandbox.filesystem.denyRead` (#189): each a whole subtree, to the shell only.
  const shell = (o.sandbox?.filesystem?.denyRead ?? []).map((d) => [d, true]);
  return { deny: [...deny, ...shell], allow: mode === "noholes" ? [] : (o.sandbox?.filesystem?.allowRead ?? []) };
}
const here = dirname(fileURLToPath(import.meta.url));
const preload = join(here, "deny-preload.mjs");
writeFileSync(
  preload,
  [
    'import fs from "node:fs";',
    "const { deny, allow } = JSON.parse(process.env.FAKE_READ_DENIES);",
    'const under = (p, r) => p === r || p.startsWith(r + "/");',
    "const denied = (p) => !allow.some((a) => under(p, a)) && deny.some(([r, sub]) => (sub ? under(p, r) : p === r));",
    "const read = fs.readFileSync;",
    'fs.readFileSync = (p, ...rest) => { if (typeof p === "string" && denied(p)) { const e = new Error("EPERM: operation not permitted, open " + p); e.code = "EPERM"; throw e; } return read(p, ...rest); };',
  ].join("\n"),
);
const shellEnv = mode === "open" ? process.env : { ...process.env, FAKE_READ_DENIES: JSON.stringify(readDenies(settings)), NODE_OPTIONS: `--import=${preload}` };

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
        stdout = execFileSync("/bin/sh", ["-c", m.params.arguments.command], { encoding: "utf8", timeout: 15_000, env: shellEnv });
      } catch (e) {
        stdout = String(e.stdout ?? "");
      }
      const text = mode === "garble" ? "garbled" : JSON.stringify({ stdout: stdout.trimEnd(), stderr: "", interrupted: false, isImage: false, noOutputExpected: false });
      send({ id: m.id, result: { content: [{ type: "text", text }] } });
    }
  }
});
