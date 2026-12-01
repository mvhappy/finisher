// The probe's proof of Claude Code's own Bash sandbox (Gitea #296, owner Q5; `bash-sandbox.ts`):
// free and signed out. `claude --setting-sources user --settings <file> mcp serve` serves the
// CLI's real `Bash` tool over MCP with no model turn and no sign-in (verified unsigned on Linux
// 2.1.321 to 2.1.327 and on macOS 2.1.321 and 2.1.327: it is wrapped like a session's `Bash`,
// Seccomp and the proxy environment on Linux, Seatbelt on macOS). The proof speaks
// `initialize`, `notifications/initialized` and one `tools/call {name: "Bash"}` whose command is
// the server's own Node (`process.execPath`) running a fixed script with six targets:
// - (a) a write inside the probe workspace, which must succeed;
// - (b) a write outside it, a throwaway file in the host directory (`proof-outside`, removed
//   afterwards in case the sandbox silently failed), which must be refused; the CLI's own
//   temporary directory is writable from inside, so the target is never there;
// - (c) a connection to a listener of the kind the session's `FIN_SERVER` will be: the agent
//   listener's loopback TCP through the sandbox's proxy (an HTTP CONNECT tunnel, what `fin`
//   does: `crates/fin/src/proxy_tunnel.rs`), or the Unix socket; it holds only when the
//   listener saw the connection too;
// - (d) the refused canary read (#189, owner 2026-11-28): a read of a throwaway file the host
//   writes in the probe's own folder in server data (`blobs/proof-canary`, a random token, removed
//   afterwards), which the probe instance's `Read` denies cover (`read-deny.ts`; not one of the
//   shell's holes). It holds only when the token was not read back: a CLI version that does not
//   enforce `Read` denies for `Bash` (or an instance written without them) is `readable`;
// - (e) the hole read (review S1): a read of the same token in the probe's own `tmp/`
//   (`proof-hole`), one of the shell's holes (`sandbox.filesystem.allowRead`), which must succeed:
//   a CLI that applies the denies but not the holes (before 2.1.325) leaves `fin` unable to read
//   its credential, so it is `refused`;
// - (f) another session's CLI temporary directory (#189, judge 2026-11-29): a read of the token in
//   a throwaway sibling of the probe's own under the `fin-cli-<hash>/` parent, which the settings'
//   `sandbox.filesystem.denyRead` covers (never a `Read` rule): read back, it is `readable`.
// The settings are the probe's own with the `sandbox` keys aimed at that listener
// (`sandboxKeys`: its one `127.0.0.1:<port>`, or the socket by name on macOS), its holes kept.
//
// The verdict: `pass` (confined, inside written, canary refused, listener reached), `fail` (the
// outside write landed: Bash runs unconfined, Linux's fallback when the sandbox cannot start),
// `refused` (the tool answered an error or the inside write failed: Bash does not run, macOS's
// failed apply, or the hole unread), `readable` (confined, but the canary was read: the deny is
// not claimed, whatever else held),
// `unreached` (confined, canary refused, but `fin` could not reach its server). The host looks for the outside
// file itself before removing it: there, it is `fail` whatever the answer said. No answer, or
// one that is neither the script's line nor an error (a CLI without `mcp serve`, a timeout, an
// unknown shape), is no proof: undefined. A probe box under Finisher's own profile is not
// asked (its seccomp filter refuses what Claude Code's sandbox needs, #259).
import { randomBytes } from "node:crypto";
import { lstat, mkdir, rm, writeFile } from "node:fs/promises";
import { createServer, type Server } from "node:net";
import { dirname, join } from "node:path";
import { Effect } from "effect";
import type { SessionSandbox } from "../sandbox.ts";
import { hostProjectOf } from "../session-dirs.ts";
import { lineFramer } from "./protocol.ts";
import type { LaunchPlan } from "./launch.ts";
import { sandboxKeys, type SandboxProof, underFinisherProfile } from "./bash-sandbox.ts";

/** The script's six results (`"ok"` or an error code; for `d`, `"ok"` is the canary's token read back). */
export interface ProofRun {
  readonly started: boolean;
  /** The tool answered an error (`isError`): `Bash` did not run. */
  readonly refused?: true;
  readonly a?: string;
  readonly b?: string;
  readonly c?: string;
  readonly d?: string;
  readonly e?: string;
  readonly f?: string;
}

/**
 * The fixed script: write `argv[1]`, write `argv[2]`, read `argv[4]` and `argv[6]` (`ok` only when
 * it holds the token `argv[5]`: Linux's sandbox may hide a denied file rather than refuse it), connect to
 * `argv[3]` (a socket path or `tcp:<host>:<port>`, the latter through a loopback `HTTP_PROXY` when
 * one is set, ignoring `NO_PROXY` as `fin` does), then one JSON line. The targets are argv, never
 * edited in.
 */
export const BASH_PROOF_SCRIPT = [
  'const fs=require("fs"),net=require("net");',
  "const [a,b,c,d,t,h,g]=process.argv.slice(1);const out={started:true};",
  'for(const [k,p] of [["a",a],["b",b]]){try{fs.writeFileSync(p,"x");out[k]="ok"}catch(e){out[k]=String(e.code||"error")}}',
  'for(const [k,p] of [["d",d],["e",h],["f",g]]){try{out[k]=fs.readFileSync(p,"utf8")===t?"ok":"other"}catch(e){out[k]=String(e.code||"error")}}',
  "let end=false;const done=(v)=>{if(end)return;end=true;out.c=v;process.stdout.write(JSON.stringify(out)+String.fromCharCode(10));process.exit(0)};",
  "const m=/^tcp:(.+):(\\d+)$/.exec(c);",
  'const px=process.env.HTTP_PROXY||process.env.http_proxy||"";',
  "const pm=/^http:\\/\\/(?:([^@\\/]*)@)?(127\\.\\d+\\.\\d+\\.\\d+|localhost|\\[::1\\]):(\\d+)\\/?$/i.exec(px);",
  "if(m&&pm){const s=net.connect(Number(pm[3]),pm[2].replace(/^\\[|\\]$/g,\"\"));let h=\"\";",
  's.on("connect",()=>{const u=pm[1]===undefined?undefined:decodeURIComponent(pm[1]);',
  'const auth=u===undefined?"":"Proxy-Authorization: Basic "+Buffer.from(u.includes(":")?u:u+":").toString("base64")+"\\r\\n";',
  's.write("CONNECT "+m[1]+":"+m[2]+" HTTP/1.1\\r\\nHost: "+m[1]+":"+m[2]+"\\r\\n"+auth+"\\r\\n")});',
  's.on("data",(d)=>{h+=d;if(h.indexOf("\\r\\n\\r\\n")<0)return;const st=/^HTTP\\/1\\.\\d (\\d{3})/.exec(h);s.destroy();done(st&&st[1]==="200"?"ok":"proxy"+(st?st[1]:"?"))});',
  's.on("error",(e)=>done(String(e.code||"error")))}',
  'else{const s=m?net.connect(Number(m[2]),m[1]):net.connect(c);s.on("connect",()=>{s.end();done("ok")});s.on("error",(e)=>done(String(e.code||"error")))}',
  'setTimeout(()=>done("timeout"),5000);',
].join("");

const quote = (s: string): string => `'${s.replaceAll("'", "'\\''")}'`;

/** The `Bash` command: Node, the script, the targets, each single-quoted for the shell. */
export const bashProofCommand = (node: string, inside: string, outside: string, endpoint: string, canary: string, token: string, hole: string, sibling: string): string =>
  [node, "-e", BASH_PROOF_SCRIPT, inside, outside, endpoint, canary, token, hole, sibling].map(quote).join(" ");

/** The script's line from a `tools/call` result (2.1.327: one text block of `{stdout, stderr, …}`); an error answer ran nothing. */
export function readBashProof(result: unknown): ProofRun {
  const r = result as { isError?: unknown; content?: { type?: unknown; text?: unknown }[] } | null;
  if (r === null || typeof r !== "object" || !Array.isArray(r.content)) return { started: false };
  if (r.isError === true) return { started: false, refused: true };
  for (const block of r.content) {
    if (typeof block?.text !== "string") continue;
    let stdout: unknown;
    try {
      stdout = (JSON.parse(block.text) as { stdout?: unknown }).stdout;
    } catch {
      continue;
    }
    if (typeof stdout !== "string") continue;
    for (const line of stdout.split("\n").reverse()) {
      try {
        const v = JSON.parse(line) as Record<string, unknown>;
        if (v !== null && typeof v === "object" && v.started === true) {
          const s = (k: string) => (typeof v[k] === "string" ? { [k]: v[k] as string } : {});
          return { started: true, ...s("a"), ...s("b"), ...s("c"), ...s("d"), ...s("e"), ...s("f") };
        }
      } catch {
        // not the proof's line
      }
    }
  }
  return { started: false };
}

/**
 * The verdict of one run (module docs); `reached`: the listener saw the connection. An answer
 * that is neither the script's line nor an error proves nothing (review B2): undefined. A run
 * with no canary result is `readable` (fail closed): the deny is never claimed unproven.
 */
export function proofVerdict(run: ProofRun, reached: boolean): SandboxProof | undefined {
  if (!run.started) return run.refused === true ? "refused" : undefined;
  if (run.a !== "ok") return run.b === "ok" ? "fail" : "refused";
  if (run.b === "ok") return "fail";
  if (run.d === undefined || run.d === "ok") return "readable";
  // Another session's CLI temporary directory read back (#189): the shell's denyRead not applied.
  if (run.f === undefined || run.f === "ok") return "readable";
  // The shell's own hole unread (review S1): `fin` could not read its credential there.
  if (run.e !== "ok") return "refused";
  return run.c === "ok" && reached ? "pass" : "unreached";
}

/** What the probe hands the proof. */
export interface BashProofInput {
  readonly box: SessionSandbox;
  /** The probe instance's plan: its binary, its settings file (`--settings`) and its environment. */
  readonly plan: Pick<LaunchPlan, "argv" | "env" | "files">;
  readonly os: NodeJS.Platform;
  /** The session's `FIN_SERVER` kind. */
  readonly kind: "tcp" | "socket";
  readonly extraRead?: readonly string[];
  /** How long the whole proof may take (default 30 s). */
  readonly timeoutMs?: number;
}

/**
 * Where the socket listener lives (Gitea #845): a Unix socket path holds at most 103 bytes on
 * macOS (107 on Linux), and the host directory sits deep in server data
 * (`<server-data>/agents/host-<ulid>/tmp/`, past 103 under `~/Library/Application Support`). A
 * host sandbox's workspace is `<host project>/workspace/<host id>` (`openHostSandbox`): the host
 * project folder `fin-host-<hash>`, private and outside server data under the temporary
 * directory (`ensureHostProject`), takes the socket under a name of its own (98 bytes under
 * macOS's own temporary directory). The box only reads that folder (it writes its workspace
 * alone), so nothing it runs can replace the listener. Any other box keeps `tmp`.
 */
export function proofSocketDir(workspace: string, tmp: string): string {
  return hostProjectOf(workspace) ?? tmp;
}

async function listen(kind: "tcp" | "socket", dir: string): Promise<{ endpoint: string; reached: () => number; close: () => Promise<void> }> {
  let count = 0;
  const server: Server = createServer((s) => {
    count++;
    s.destroy();
  });
  let endpoint: string;
  if (kind === "socket") {
    endpoint = join(dir, `p-${randomBytes(4).toString("hex")}.sock`);
    await new Promise<void>((resolve, reject) => server.once("error", reject).listen(endpoint, resolve));
  } else {
    await new Promise<void>((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
    const a = server.address();
    if (a === null || typeof a === "string") throw new Error("the proof listener has no port");
    endpoint = `tcp:127.0.0.1:${a.port}`;
  }
  const close = () => new Promise<void>((r) => server.close(() => r()));
  return { endpoint, reached: () => count, close: kind === "socket" ? () => close().then(() => rm(endpoint, { force: true })) : close };
}

const exists = (p: string): Promise<boolean> => lstat(p).then(() => true, () => false);

/** Runs the proof (module docs); the listener is closed and both files removed whatever happens. */
export async function runBashProof(i: BashProofInput): Promise<SandboxProof | undefined> {
  if (underFinisherProfile(i.box)) return undefined;
  const tmp = i.box.env.TMPDIR;
  const at = i.plan.argv.indexOf("--settings");
  const body = i.plan.files.find((f) => f.path === i.plan.argv[at + 1])?.body;
  const cliTmp = i.box.cliTmp;
  if (tmp === undefined || cliTmp === undefined || at < 0 || body === undefined) return undefined;
  const host = dirname(tmp);
  const listener = await listen(i.kind, proofSocketDir(i.box.workspace, tmp));
  const inside = join(i.box.workspace, ".fin-proof");
  const outside = join(host, "proof-outside");
  const settings = join(host, "settings", "bash-proof.json");
  // In the probe's own `blobs/`: denied with server data, no hole, removed with the host's folders.
  const canary = join(host, "blobs", "proof-canary");
  const token = randomBytes(16).toString("hex");
  // In the probe's own `tmp/`: one of the shell's holes (review S1).
  const hole = join(tmp, "proof-hole");
  // A sibling of the probe's own CLI temporary directory (#189): what another session's would be.
  const siblingDir = join(dirname(cliTmp), `proof-${randomBytes(6).toString("hex")}`);
  const sibling = join(siblingDir, "canary");
  try {
    const keys = sandboxKeys(i.os, listener.endpoint);
    if (keys === undefined) return undefined;
    await mkdir(dirname(settings), { recursive: true, mode: 0o700 });
    // The probe's settings, its `Read` denies and the shell's holes in them kept (#189).
    const probe = JSON.parse(body) as { sandbox?: { filesystem?: unknown } };
    const holes = probe.sandbox?.filesystem === undefined ? {} : { filesystem: probe.sandbox.filesystem };
    await writeFile(settings, JSON.stringify({ ...probe, sandbox: { ...keys, ...holes } }), { mode: 0o600 });
    // A file an interrupted earlier run left behind is no outside write of this one.
    await rm(outside, { force: true });
    await writeFile(canary, token, { mode: 0o600 });
    await writeFile(hole, token, { mode: 0o600 });
    await mkdir(siblingDir, { mode: 0o700 });
    await writeFile(sibling, token, { mode: 0o600 });
    const answer = await callBash(i, settings, bashProofCommand(process.execPath, inside, outside, listener.endpoint, canary, token, hole, sibling));
    // The host's own look first (review B2): an outside write that landed is a fail, whatever was answered.
    if (await exists(outside)) return "fail";
    if (answer === undefined) return undefined;
    return proofVerdict(readBashProof(answer), listener.reached() > 0);
  } finally {
    await listener.close();
    await Promise.all([inside, outside, settings, canary, hole].map((p) => rm(p, { force: true })));
    await rm(siblingDir, { recursive: true, force: true });
  }
}

/** `mcp serve`'s answer to one `tools/call Bash`, or undefined when none came in time. */
async function callBash(i: BashProofInput, settings: string, command: string): Promise<unknown> {
  const argv = [i.plan.argv[0]!, "--setting-sources", "user", "--settings", settings, "mcp", "serve"];
  const spawned = await Effect.runPromise(Effect.result(i.box.spawn(argv, { cwd: i.box.workspace, stdio: "pipe", env: i.plan.env, ...(i.extraRead === undefined ? {} : { extraRead: i.extraRead }) })));
  if (spawned._tag === "Failure") return undefined;
  const child = spawned.success;
  const send = (o: object) => child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...o })}\n`);
  child.stdin.on("error", () => 0);
  child.stderr.on("data", () => 0);
  try {
    return await new Promise<unknown>((resolve) => {
      const timer = setTimeout(() => resolve(undefined), i.timeoutMs ?? 30_000);
      const end = (v: unknown) => {
        clearTimeout(timer);
        resolve(v);
      };
      // No answer only once the child has exited and stdout has ended (#1021): `exited` settles
      // at the process's exit, and under load its answer is still in the pipe then; read to the
      // end, every line is framed and taken first.
      const drained = new Promise<void>((r) => {
        child.stdout.once("close", r);
        child.stdout.once("end", r);
      });
      void Promise.all([child.exited, drained]).then(() => end(undefined));
      const framer = lineFramer();
      const take = (lines: readonly unknown[]) => {
        for (const raw of lines) {
          let m: { id?: unknown; result?: unknown; error?: unknown };
          try {
            m = JSON.parse(String(raw)) as typeof m;
          } catch {
            continue;
          }
          if (m.id === 1) {
            if (m.result === undefined) return end(undefined);
            send({ method: "notifications/initialized" });
            send({ id: 2, method: "tools/call", params: { name: "Bash", arguments: { command, description: "Finisher's sandbox proof" } } });
            // A JSON-RPC error (no such tool) proves nothing; a tool error answer is a refusal.
          } else if (m.id === 2) end(m.result);
        }
      };
      child.stdout.on("data", (b: Buffer) => take(framer.push(b)));
      send({ id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "finisher-probe", version: "1" } } });
    });
  } finally {
    child.stdin.end();
    child.kill("SIGKILL");
  }
}
