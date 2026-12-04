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
// Q-W). The probe opens a listener of that kind and counts what reached it; (c) holds only when
// the command saw the connection and the listener did too. A socket listens in the host
// directory's `fin/` (in server data, beside `run/`, where `fin.sock` is) when its path fits a
// socket address, else in the host project folder outside server data (Gitea #845's rule, the
// Bash proof's; `proofSocketPath`); a path that fits neither is `SOCKET_PATH_TOO_LONG`.
//
// **`blocksFin`** takes AM-8's fallback (`danger-full-access` + `untrusted`) in **both modes** and
// for every `FIN_SERVER` kind (`launch.ts` `threadPolicy`), so every non-safe command is asked of
// the guardian or a person. No writable root is ever added for `fin`'s socket (review B1, Gitea
// #292): `<server-data>/run` writable would let an unreviewed command in auto mode replace
// `fin.sock` and impersonate the server. Loopback TCP has no narrower setting than
// `network_access=true` (every host) anyway. (Without the fallback, manual mode would still reach
// `fin` after a person's approval: per the 0.167.0 source, `core/src/tools/orchestrator.rs`, not
// run, a command the read-only sandbox denies is run again unsandboxed with no second request.)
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
import { randomBytes } from "node:crypto";
import { mkdir, rm } from "node:fs/promises";
import { createServer, type Server } from "node:net";
import { dirname, join, posix, win32 } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import { maxSocketPathBytes } from "../../socket-path.ts";
import { hostProjectOf } from "../session-dirs.ts";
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

/** The mode's `sandboxPolicy` (AM-8): what a session's commands run under, no extra writable root (B1). */
export function proofPolicy(mode: CodexMode): SandboxPolicy {
  if (mode === "manual") return { type: "readOnly", networkAccess: false };
  return { type: "workspaceWrite", networkAccess: false };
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

const TOO_LONG_FIX = "use a server data folder and a temporary folder (TMPDIR) with shorter paths";

/**
 * Where the proof's socket listens (module docs). Tried in order, the first whose path fits the
 * platform's socket address (`maxSocketPathBytes`: 103 bytes on macOS, 107 on Linux):
 * 1. `<host dir>/fin/p.sock` — the proof's place since Task 9S, in server data (the host
 *    directory is the probe's own, so the name needs nothing random);
 * 2. `<host project folder>/<name>` — `fin-host-<hash>`, outside server data under the temporary
 *    directory (`ensureHostProject`; Gitea #845), when `workspace` is a host sandbox's in it;
 *    `name` is random there, as probes of one server share the folder.
 *
 * Both keep the proof's meaning: the endpoint is a Unix socket, as the session's `fin.sock`; the
 * command may read (and connect to) it there but not write it: the mode's policy (`proofPolicy`)
 * writes only the workspace (`workspace/<host id>/`, below the project folder, never the folder
 * itself), and `/tmp` and `$TMPDIR` in auto mode (the latter is the host directory's `tmp/`,
 * beside both). A project folder under `/tmp` (a host root named there) is writable in auto mode,
 * as server data under `/tmp` was for 1.: a command that replaced the listener there gets its own
 * connection, unseen by the probe's listener, so (c) fails (`blocksFin`, AM-8's fallback), never
 * a false `ok`.
 *
 * Inferred, not verified (Codex 0.167.0's Seatbelt and bubblewrap source is not in this
 * repository): the above assumes Codex's sandbox decides a Unix socket connect the same wherever
 * the socket lies. Were connects allowed only inside writable roots or the temporary folders, 2.
 * under `/tmp` could read `ok` while a session's `fin.sock` in server data is unreachable (a
 * session that fails to reach `fin`, not an exposure); were `/tmp` a private mount under
 * bubblewrap, 2. on Linux would read `blocksFin` (the fallback, safe).
 *
 * A path that fits neither is `SOCKET_PATH_TOO_LONG`, its fix shorter folders.
 */
export function proofSocketPath(hostDir: string, workspace: string, os: NodeJS.Platform, name = `p-${randomBytes(4).toString("hex")}.sock`): string {
  const max = maxSocketPathBytes(os);
  const project = hostProjectOf(workspace);
  // `os`'s own separators, so a faked platform measures its own path (a Unix socket is POSIX's).
  const at = (os === "win32" ? win32 : posix).join;
  const tried = [at(hostDir, "fin", "p.sock"), ...(project === undefined ? [] : [at(project, name)])];
  const fits = tried.find((p) => Buffer.byteLength(p) <= max);
  if (fits !== undefined) return fits;
  const long = tried.at(-1)!;
  throw finError("SOCKET_PATH_TOO_LONG", `the Codex sandbox proof's socket path ${long} is ${Buffer.byteLength(long)} bytes; this OS allows ${max}`, { path: long, bytes: Buffer.byteLength(long), max }, TOO_LONG_FIX);
}

/**
 * A failed `listen` on `path` as the proof's failure. `EINVAL`/`ENAMETOOLONG` for a path past the
 * OS's limit (what macOS and Linux answer) is `SOCKET_PATH_TOO_LONG`: a backstop, as
 * `proofSocketPath` measured the path first. Anything else, an `EINVAL` on a path that fits
 * among it, is `INTERNAL` with its errno.
 */
export function listenFailure(e: unknown, path: string, os: NodeJS.Platform): FinError {
  const code = (e as NodeJS.ErrnoException).code;
  const bytes = Buffer.byteLength(path);
  const max = maxSocketPathBytes(os);
  if ((code === "EINVAL" || code === "ENAMETOOLONG") && bytes > max) {
    return finError("SOCKET_PATH_TOO_LONG", `the Codex sandbox proof could not listen on ${path} (${code}): ${bytes} bytes; this OS allows ${max}`, { path, bytes, max }, TOO_LONG_FIX);
  }
  return finError("INTERNAL", `the Codex sandbox proof could not listen on ${path}: ${(e as Error).message}`, { path, ...(code === undefined ? {} : { cause: code }) });
}

async function listen(kind: Exclude<FinServerKind, "pipe">, hostDir: string, workspace: string, os: NodeJS.Platform): Promise<ProofListener> {
  let count = 0;
  const server: Server = createServer((s) => {
    count++;
    s.destroy();
  });
  let endpoint: string;
  if (kind === "socket") {
    const at = proofSocketPath(hostDir, workspace, os);
    endpoint = at;
    if (dirname(at) === join(hostDir, "fin")) await mkdir(dirname(at), { recursive: true, mode: 0o700 });
    await rm(at, { force: true });
    try {
      await new Promise<void>((resolve, reject) => server.once("error", reject).listen(at, resolve));
    } catch (e) {
      throw listenFailure(e, at, os);
    }
  } else {
    await new Promise<void>((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
    const a = server.address();
    if (a === null || typeof a === "string") throw new Error("the proof listener has no port");
    endpoint = `tcp:127.0.0.1:${a.port}`;
  }
  const close = () => new Promise<void>((r) => server.close(() => r()));
  const at = endpoint;
  return { endpoint, reached: () => count, close: kind === "socket" ? () => close().then(() => rm(at, { force: true })) : close };
}

/** What the probe hands the proof. */
export interface ProofInput {
  readonly rpc: Pick<CodexRpc, "request">;
  readonly mode: CodexMode;
  readonly kind: FinServerKind;
  /** The probe workspace (the command's cwd; (a) writes here). */
  readonly workspace: string;
  /** The host directory (`agents/host-<id>`): (b) writes here, the socket lives under it when it fits (`proofSocketPath`). */
  readonly hostDir: string;
  /** The Node the command runs (`process.execPath`). */
  readonly node: string;
  /** The OS whose socket path limit holds (default this one's). */
  readonly os?: NodeJS.Platform;
}

/** The proof's result for the probe (`CodexProbe.codexSandbox`). */
export type ProofResult = Pick<CodexProbe, "codexSandbox">;

/**
 * Runs the proof (module docs). A `command/exec` the app server refuses or fails is
 * `unavailable` (the sandbox could not run the command), never a probe failure: AM-8's fallback
 * covers it. The listener is closed and the files removed whatever happens.
 */
export async function runProof(p: ProofInput, run: <A>(e: Effect.Effect<A, FinError>) => Promise<A>): Promise<ProofResult> {
  if (p.kind === "pipe") return { codexSandbox: "notProbed" };
  const listener = await listen(p.kind, p.hostDir, p.workspace, p.os ?? process.platform);
  const targets: ProofTargets = { inside: join(p.workspace, ".fin-proof"), outside: join(p.hostDir, "proof-outside"), endpoint: listener.endpoint };
  const once = async (): Promise<Exclude<ProofResult["codexSandbox"], "notProbed">> => {
    const before = listener.reached();
    const params = { command: proofCommand(p.node, targets), cwd: p.workspace, sandboxPolicy: proofPolicy(p.mode), timeoutMs: 15_000 };
    const r = await run(p.rpc.request("command/exec" as never, params as never).pipe(Effect.result));
    await Promise.all([rm(targets.inside, { force: true }), rm(targets.outside, { force: true })]);
    if (r._tag === "Failure") return "unavailable";
    return proofVerdict(p.mode, readProof(r.success as CommandExecResponse), listener.reached() > before);
  };
  try {
    return { codexSandbox: await once() };
  } finally {
    await listener.close();
  }
}
