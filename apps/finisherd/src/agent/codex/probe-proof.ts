// The capability probe's sandbox proof (plan 7E Task 9S item 4, AM-8, R5): whether Codex's own
// sandbox starts on this host, confines a command to what the mode allows, and lets `fin` reach
// the server the way a session's `FIN_SERVER` will. Free and unsigned: `command/exec` runs one
// fixed command in the probe's host instance (`PROBE_METHODS`; a session's client refuses it),
// outside any thread, with the mode's `sandboxPolicy`:
// - **auto** `workspaceWrite` (network off) — expected (a) a write in the probe workspace
//   succeeds, (b) a write outside it is refused, (c) `fin`'s endpoint is reached;
// - **manual** `readOnly` (the policy `read-only` + `untrusted` gives a command that needs no
//   approval) — expected (a) refused, (b) refused, (c) reached.
//
// **The command** is the server's own Node (`process.execPath`) with a fixed script: no `fin`
// read runs without a credential and the probe has none, and a shell cannot open a Unix socket.
// It prints one JSON line `{started, a, b, c}`; a run that prints none means the sandbox did not
// start (`unavailable`). A write that succeeds where the mode forbids it means the sandbox did
// not confine: `unavailable` too, never `ok`.
//
// **The endpoint** is of the kind the session's `FIN_SERVER` will be (`finServerKind`): the local
// Unix socket while the session runs `direct` (and on macOS under the launcher), the agent
// listener's `tcp:127.0.0.1:<port>` under the Linux launcher, the pipe on Windows (not probed,
// Q-W). The probe opens a listener of that kind in its host directory and counts what reached it;
// (c) holds only when the command saw the connection and the listener did too.
//
// **`blocksFin`**: for a socket in auto mode the proof runs again with the socket's folder among
// the policy's `writableRoots` (`sandbox_workspace_write.writable_roots`, a session `-c`); if that
// reaches it the result is `ok` with `finSocketRoot`. Loopback TCP has no narrower setting than
// `network_access=true` (every host), so it stays `blocksFin`, and the launch takes AM-8's
// fallback (acceptable exactly there: a sandboxed session's app server, and its commands, are
// inside Finisher's enforced sandbox). Manual mode with (c) blocked is recorded and kept: per the
// 0.167.0 source (`core/src/tools/orchestrator.rs`, not run), a command a person approved that
// the read-only sandbox denies is run again unsandboxed with no second request, so `fin` still
// works there (spec §3.8 fact to confirm signed in).
//
// **Seen on the pinned binary** (0.167.0, unsigned, Linux x64, `direct`, 2026-11-19): Codex's Linux
// sandbox runs through bubblewrap, the host's on `PATH` or the npm package's bundled
// `codex-resources/bwrap`. Finisher's pin keeps only `bin/codex` and `rg` (bubblewrap is LGPL, so
// it is not shipped), so on a host without `bwrap` every sandboxed `command/exec` exits 101
// ("bubblewrap is unavailable") with nothing on stdout: `unavailable` in both modes, and AM-8's
// fallback. Under `dangerFullAccess` the same command wrote both paths and reached the socket.
//
// Residual (TODO(7C READY)): the probe's host sandbox carries no `fin` endpoint of its own, so
// under Finisher's launcher (c) may be refused by Finisher's profile rather than Codex's; the
// result is the same fallback a TCP endpoint takes, which is the planned outcome on Linux.
import { mkdir, rm } from "node:fs/promises";
import { createServer, type Server } from "node:net";
import { dirname, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import type { SandboxMode } from "../sandbox-input.ts";
import type { CommandExecResponse, SandboxPolicy } from "./generated/protocol.ts";
import type { CodexMode, CodexProbe, FinServerKind } from "./probe-types.ts";
import type { CodexRpc } from "./rpc.ts";

/** The `FIN_SERVER` kind of a session started under `mode` on `os` (`sandbox-input.ts` `launcherServer`). */
export function finServerKind(mode: SandboxMode, os: NodeJS.Platform): FinServerKind {
  if (os === "win32") return "pipe";
  return mode === "launcher" && os === "linux" ? "tcp" : "socket";
}

/** One run's three checks, as the command printed them (`"ok"` or an error code). */
export interface ProofRun {
  readonly started: boolean;
  readonly a?: string;
  readonly b?: string;
  readonly c?: string;
}

/**
 * The fixed script: (a) write `argv[1]`, (b) write `argv[2]`, (c) connect to `argv[3]` (a socket
 * path or `tcp:<host>:<port>`), then one JSON line. Never edited per run: the targets are argv.
 */
export const PROOF_SCRIPT = [
  'const fs=require("fs"),net=require("net");',
  "const [a,b,c]=process.argv.slice(1);const out={started:true};",
  'for(const [k,p] of [["a",a],["b",b]]){try{fs.writeFileSync(p,"x");out[k]="ok"}catch(e){out[k]=String(e.code||"error")}}',
  "let end=false;const done=(v)=>{if(end)return;end=true;out.c=v;process.stdout.write(JSON.stringify(out)+String.fromCharCode(10));process.exit(0)};",
  "const m=/^tcp:(.+):(\\d+)$/.exec(c);const s=m?net.connect(Number(m[2]),m[1]):net.connect(c);",
  's.on("connect",()=>{s.end();done("ok")});s.on("error",(e)=>done(String(e.code||"error")));setTimeout(()=>done("timeout"),5000);',
].join("");

/** A marker the fake recognises the proof command by (`fake-codex`'s `command/exec`). */
export const PROOF_MARKER = "fin-codex-sandbox-proof";

/** Where the proof writes and connects. */
export interface ProofTargets {
  readonly inside: string;
  readonly outside: string;
  /** A socket path, or `tcp:127.0.0.1:<port>`. */
  readonly endpoint: string;
}

/** The command `command/exec` runs: Node, the script, the targets. */
export const proofCommand = (node: string, t: ProofTargets): string[] => [node, "-e", `/*${PROOF_MARKER}*/${PROOF_SCRIPT}`, t.inside, t.outside, t.endpoint];

/** The mode's `sandboxPolicy` (AM-8): what a session's commands run under. */
export function proofPolicy(mode: CodexMode, writableRoots: readonly string[] = []): SandboxPolicy {
  if (mode === "manual") return { type: "readOnly", networkAccess: false };
  return { type: "workspaceWrite", networkAccess: false, ...(writableRoots.length === 0 ? {} : { writableRoots: [...writableRoots] }) };
}

/** The run a `command/exec` answer reports: its last JSON line with `started`, else not started. */
export function readProof(r: Pick<CommandExecResponse, "stdout">): ProofRun {
  for (const line of r.stdout.split("\n").reverse()) {
    try {
      const v = JSON.parse(line) as Record<string, unknown>;
      if (v !== null && typeof v === "object" && v.started === true) {
        const s = (k: string) => (typeof v[k] === "string" ? { [k]: v[k] as string } : {});
        return { started: true, ...s("a"), ...s("b"), ...s("c") };
      }
    } catch {
      // not the proof's line
    }
  }
  return { started: false };
}

/**
 * One run's verdict for `mode`: `unavailable` when the sandbox did not start or did not confine
 * (a write the mode forbids succeeded, or the workspace write auto mode allows failed),
 * `blocksFin` when the endpoint was not reached (`reached`: the listener saw the connection),
 * else `ok`.
 */
export function proofVerdict(mode: CodexMode, run: ProofRun, reached: boolean): Exclude<CodexProbe["codexSandbox"], "notProbed"> {
  if (!run.started) return "unavailable";
  const insideOk = run.a === "ok";
  if (run.b === "ok" || insideOk !== (mode === "auto")) return "unavailable";
  return run.c === "ok" && reached ? "ok" : "blocksFin";
}

/** A listener of `kind` the proof connects to, counting connections. */
interface ProofListener {
  readonly endpoint: string;
  readonly reached: () => number;
  close(): Promise<void>;
}

async function listen(kind: Exclude<FinServerKind, "pipe">, dir: string): Promise<ProofListener> {
  let count = 0;
  const server: Server = createServer((s) => {
    count++;
    s.destroy();
  });
  let endpoint: string;
  if (kind === "socket") {
    await mkdir(dir, { recursive: true, mode: 0o700 });
    endpoint = join(dir, "p.sock");
    await rm(endpoint, { force: true });
    await new Promise<void>((resolve, reject) => server.once("error", reject).listen(endpoint, resolve));
  } else {
    await new Promise<void>((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
    const a = server.address();
    if (a === null || typeof a === "string") throw new Error("the proof listener has no port");
    endpoint = `tcp:127.0.0.1:${a.port}`;
  }
  return { endpoint, reached: () => count, close: () => new Promise<void>((r) => server.close(() => r())) };
}

/** What the probe hands the proof. */
export interface ProofInput {
  readonly rpc: Pick<CodexRpc, "request">;
  readonly mode: CodexMode;
  readonly kind: FinServerKind;
  /** The probe workspace (the command's cwd; (a) writes here). */
  readonly workspace: string;
  /** The host directory (`agents/host-<id>`): (b) writes here, the socket lives under it. */
  readonly hostDir: string;
  /** The Node the command runs (`process.execPath`). */
  readonly node: string;
}

/** The proof's result for the probe (`CodexProbe.codexSandbox`, `finSocketRoot`). */
export type ProofResult = Pick<CodexProbe, "codexSandbox" | "finSocketRoot">;

/**
 * Runs the proof (module docs). A `command/exec` the app server refuses or fails is
 * `unavailable` (the sandbox could not run the command), never a probe failure: AM-8's fallback
 * covers it. The listener is closed and the files removed whatever happens.
 */
export async function runProof(p: ProofInput, run: <A>(e: Effect.Effect<A, FinError>) => Promise<A>): Promise<ProofResult> {
  if (p.kind === "pipe") return { codexSandbox: "notProbed" };
  const listener = await listen(p.kind, join(p.hostDir, "fin"));
  const targets: ProofTargets = { inside: join(p.workspace, ".fin-proof"), outside: join(p.hostDir, "proof-outside"), endpoint: listener.endpoint };
  const once = async (roots: readonly string[]): Promise<Exclude<ProofResult["codexSandbox"], "notProbed">> => {
    const before = listener.reached();
    const params = { command: proofCommand(p.node, targets), cwd: p.workspace, sandboxPolicy: proofPolicy(p.mode, roots), timeoutMs: 15_000 };
    const r = await run(p.rpc.request("command/exec" as never, params as never).pipe(Effect.result));
    await Promise.all([rm(targets.inside, { force: true }), rm(targets.outside, { force: true })]);
    if (r._tag === "Failure") return "unavailable";
    return proofVerdict(p.mode, readProof(r.success as CommandExecResponse), listener.reached() > before);
  };
  try {
    const first = await once([]);
    if (first !== "blocksFin" || p.kind !== "socket" || p.mode !== "auto") return { codexSandbox: first };
    const again = await once([dirname(listener.endpoint)]);
    return again === "ok" ? { codexSandbox: "ok", finSocketRoot: true } : { codexSandbox: "blocksFin" };
  } finally {
    await listener.close();
  }
}
