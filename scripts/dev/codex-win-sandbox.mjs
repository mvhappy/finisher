// What does Codex's own sandbox answer on this OS? (#861, ruling pending on the probe's Windows sandbox.)
//
//   node scripts/dev/codex-win-sandbox.mjs <codex> [-c key=value ...]
//   node scripts/dev/codex-win-sandbox.mjs .cache/codex/0.167.0/win32-x64/codex.exe -c windows.sandbox=\"unelevated\"
//
// Runs `<codex> app-server` on a throwaway home (no sign-in, nothing written outside it), sends
// `initialize`, `windowsSandbox/readiness` and a `thread/start` for `workspace-write`, prints
// the readiness and the sandbox the thread answers with, and exits. Reads and prints only.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

const [bin, ...rest] = process.argv.slice(2);
if (!bin) throw new Error("usage: codex-win-sandbox.mjs <codex> [-c key=value ...]");
const root = realpathSync(mkdtempSync(join(tmpdir(), "fin-codex-sbx-")));
const home = join(root, "home");
const codexHome = join(home, ".codex");
const cwd = join(root, "workspace");
for (const d of [codexHome, cwd]) mkdirSync(d, { recursive: true });
const env = { ...(process.platform === "win32" ? { SystemRoot: process.env.SystemRoot, Path: process.env.Path } : { PATH: "/usr/bin:/bin" }), HOME: home, USERPROFILE: home, CODEX_HOME: codexHome, TEMP: root, TMP: root, TMPDIR: root };
const child = spawn(bin, ["app-server", ...rest], { env, cwd, stdio: ["pipe", "pipe", "inherit"] });
const pending = new Map();
let n = 0;
const ask = (method, params) => new Promise((resolve) => {
  const id = ++n;
  pending.set(id, resolve);
  child.stdin.write(`${JSON.stringify({ id, method, params })}\n`);
});
createInterface({ input: child.stdout }).on("line", (l) => {
  const m = JSON.parse(l);
  if (m.id !== undefined && pending.has(m.id)) pending.get(m.id)(m);
});
const timer = setTimeout(() => { console.log("timed out"); child.kill(); }, 60_000);
try {
  const init = await ask("initialize", { clientInfo: { name: "fin-sandbox-check", version: "0" }, capabilities: { experimentalApi: true } });
  console.log("userAgent:", init.result?.userAgent, "| codexHome:", init.result?.codexHome);
  child.stdin.write(`${JSON.stringify({ method: "initialized" })}\n`);
  const ready = await ask("windowsSandbox/readiness", null);
  console.log("readiness:", JSON.stringify(ready.result ?? ready.error));
  const t = await ask("thread/start", { cwd, sandbox: "workspace-write", approvalPolicy: "on-request", ephemeral: true });
  console.log("thread sandbox:", JSON.stringify(t.result?.sandbox ?? t.error));
} finally {
  clearTimeout(timer);
  child.kill();
  rmSync(root, { recursive: true, force: true });
}
