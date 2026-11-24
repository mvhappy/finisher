// Test helpers over the shared NDJSON client (`src/console/ndjson.ts`): the handshake, a server
// started as a child process, and payload builders. Used by the tests and the fixture capture.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { basename, isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { b64u, canonicalEndpoint, helloProof, nonce, proveMac, sameMac } from "../../src/auth/crypto.ts";
import { authDir, readKeyFile } from "../../src/auth/keys.ts";

export { type Exit, type Frame, NdjsonClient, type Transcript } from "../../src/console/ndjson.ts";
import { type Exit, NdjsonClient } from "../../src/console/ndjson.ts";

export type CredentialName = "local" | "console";

/** The key a test proves with: the server's `auth/<name>.key`. */
export function keyOf(serverData: string, name: CredentialName = "local"): Buffer {
  return readKeyFile(join(authDir(serverData), `${name}.key`));
}

/** `server.hello` with a fresh client nonce; checks nothing (tests look at the answer). */
export async function hello(
  client: NdjsonClient,
  fields: { env?: string; endpoint?: string; credential?: unknown } = {},
): Promise<{ clientNonce: Buffer; exit: Exit }> {
  const clientNonce = nonce();
  const exit = await client.call("server.hello", { clientNonce: b64u.encode(clientNonce), ...fields });
  return { clientNonce, exit };
}

/**
 * The whole handshake as `fin` does it (5A Decisions 6–9): hello, check the server's proof with
 * `key`, prove. Resolves with the `auth.prove` exit.
 */
export async function prove(client: NdjsonClient, info: ServerInfo, key: Buffer, credential: CredentialName = "local"): Promise<Exit> {
  const endpoint = canonicalEndpoint(info.socket);
  const { clientNonce, exit } = await hello(client, { env: info.envId, endpoint, credential: { kind: credential } });
  const answer = ok<{ envId: string; endpoint: string; serverNonce: string; proof?: string }>(exit);
  const serverNonce = b64u.decode(answer.serverNonce)!;
  const proof = answer.proof === undefined ? null : b64u.decode(answer.proof);
  if (proof === null || !sameMac(proof, helloProof(key, answer.envId, answer.endpoint, clientNonce, serverNonce))) {
    throw new Error("the server did not prove itself");
  }
  return client.call("auth.prove", { mac: b64u.encode(proveMac(key, answer.envId, answer.endpoint, serverNonce, clientNonce)) });
}

/**
 * Connects to a running server's socket and proves `credential` (default `local`): since 5A
 * Task 4 an unproved connection may only say hello. The handshake's frames are left out of the
 * transcript (the RPC fixtures record what comes after).
 */
export async function connectProved(server: { info: ServerInfo; serverData: string }, credential: CredentialName = "local"): Promise<NdjsonClient> {
  const client = await NdjsonClient.connect(server.info.socket);
  ok(await prove(client, server.info, keyOf(server.serverData, credential), credential));
  client.transcript.length = 0;
  client.restartIds();
  return client;
}

/**
 * A mutating human-only call as the console makes it (5A Decision 30): asks this connection for
 * a `console.challenge` and sends `tag` with its code typed back (`challenge`).
 */
export async function confirmed(c: { call(tag: string, payload: unknown): Promise<Exit> }, tag: string, payload: Record<string, unknown>): Promise<Exit> {
  const { code } = ok<{ code: string }>(await c.call("console.challenge", {}));
  return c.call(tag, { ...payload, challenge: code });
}

/**
 * A connection proved as a fresh `agent` or `mcp` credential, minted through `console`, and the
 * author the server stamps on its writes (`<kind>:<id>`). A person's principal may not write as
 * an agent or MCP (`reservedAuthor`, arch D44): records that must be a credential's go through one.
 */
export async function credentialClient(
  server: { info: ServerInfo },
  console: { call(tag: string, payload: unknown): Promise<Exit> },
  kind: "agent" | "mcp",
  extra: Record<string, unknown> = {},
): Promise<{ client: NdjsonClient; author: string; file: MintedFile }> {
  const { credential, file } = ok<{ credential: { id: string }; file: MintedFile }>(await confirmed(console, "auth.credential.mint", { kind, label: "test", ...extra }));
  return { client: await proveMinted(server, file), author: `${kind}:${credential.id}`, file };
}

/** A minted credential's file, as `auth.credential.mint` answers it. */
export interface MintedFile {
  readonly env: string;
  readonly kind: string;
  readonly id: string;
  readonly key: string;
}

/** A new connection proved as the minted credential `file` (again after a restart, say). */
export async function proveMinted(server: { info: ServerInfo }, file: MintedFile): Promise<NdjsonClient> {
  const client = await NdjsonClient.connect(server.info.socket);
  const { clientNonce, exit } = await hello(client, { env: file.env, endpoint: canonicalEndpoint(server.info.socket), credential: { kind: file.kind, id: file.id } });
  const answer = ok<{ envId: string; endpoint: string; serverNonce: string }>(exit);
  const mac = proveMac(b64u.decode(file.key)!, answer.envId, answer.endpoint, b64u.decode(answer.serverNonce)!, clientNonce);
  ok(await client.call("auth.prove", { mac: b64u.encode(mac) }));
  return client;
}

/** Unwraps a successful exit or throws with the error frame. */
export function ok<A = unknown>(exit: Exit): A {
  if (!exit.ok) throw new Error(`expected success, got ${JSON.stringify(exit.error)}`);
  return exit.value as A;
}

export interface ServerInfo {
  pid: number;
  wsPort: number;
  socket: string;
  protocolVersion: number;
  envId: string;
  diagnostics: { enabled: boolean };
}

export interface RunningServer {
  readonly info: ServerInfo;
  readonly serverData: string;
  readonly child: ChildProcess;
  readonly stderr: () => string;
  /** Sends SIGTERM and resolves with the exit code. */
  stop(): Promise<number | null>;
}

const MAIN = fileURLToPath(new URL("../../src/main.ts", import.meta.url));

/** Spawns `node src/main.ts --server-data <dir>` (with `env`) and waits for its `finisherd.json`. */
export async function startServer(
  serverData: string,
  timeoutMs = 15_000,
  env: NodeJS.ProcessEnv = process.env,
  args: ReadonlyArray<string> = [],
): Promise<RunningServer> {
  const child = spawn(process.execPath, [MAIN, "--server-data", serverData, ...args], { stdio: ["ignore", "pipe", "pipe"], env });
  let stderr = "";
  let stdout = "";
  child.stderr.setEncoding("utf8").on("data", (d: string) => (stderr += d));
  child.stdout.setEncoding("utf8").on("data", (d: string) => (stdout += d));
  const exited = new Promise<number | null>((resolve) => child.once("exit", (code) => resolve(code)));
  const file = join(serverData, "finisherd.json");
  // Loading the server takes a CPU-second or two and tens of seconds at load average 30: the callers' 5-20 s
  // only guard against a hang, so on a loaded machine (not `FIN_STRICT_TIMING=1`) they get at least a minute.
  const deadline = Date.now() + (process.env.FIN_STRICT_TIMING === "1" ? timeoutMs : Math.max(timeoutMs, 60_000));
  for (;;) {
    if (child.exitCode !== null) throw new Error(`finisherd exited ${child.exitCode}: ${stderr}`);
    if (existsSync(file)) {
      try {
        const info = JSON.parse(readFileSync(file, "utf8")) as ServerInfo;
        if (info.pid === child.pid) {
          return {
            info,
            serverData,
            child,
            stderr: () => stderr,
            stop: async () => {
              child.kill("SIGTERM");
              const code = await exited;
              if (stdout.length > 0) throw new Error(`finisherd wrote to stdout: ${stdout}`);
              return code;
            },
          };
        }
      } catch {
        // partially written; retry
      }
    }
    if (Date.now() > deadline) {
      child.kill("SIGKILL");
      throw new Error(`finisherd did not become ready: ${stderr}`);
    }
    await new Promise((r) => setTimeout(r, 25));
  }
}

/** The generation `branch` is read at now (`snapshot.get`): protocol 2 requires it on writes. */
export async function generationOf(c: NdjsonClient, projectId: string, branch = "main"): Promise<{ incarnation: string; n: number }> {
  return ok<{ generation: { incarnation: string; n: number } }>(await c.call("snapshot.get", { projectId, branch })).generation;
}

/** `tx.commit` of `t` at its branch's current generation. */
export async function commit(c: NdjsonClient, projectId: string, t: Record<string, unknown>): Promise<Exit> {
  const generation = await generationOf(c, projectId, typeof t.branch === "string" ? t.branch : "main");
  return c.call("tx.commit", { projectId, tx: t, generation });
}

/**
 * `tx.commit` of `t` planned at its branch's head, as `fin` plans every write: an `agent` or `mcp`
 * write sent at an older base is never remapped (arch D41: `MOVED_SINCE_SEEN`), so tests that
 * write as an agent without testing the base send it at the head.
 */
export async function commitAtHead(c: NdjsonClient, projectId: string, t: Record<string, unknown>): Promise<Exit> {
  const snap = ok<{ rev: number; generation: { incarnation: string; n: number } }>(await c.call("snapshot.get", { projectId, branch: typeof t.branch === "string" ? t.branch : "main" }));
  return c.call("tx.commit", { projectId, tx: { ...t, baseRev: snap.rev }, generation: snap.generation });
}

export function tx(txId: string, baseRev: number, ops: unknown[]): Record<string, unknown> {
  return { txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops };
}

/** The linked folder an `addAsset` of an absolute path names its file below (no server maps it). */
export const ELSEWHERE_FOLDER = "01jf00000000000000000e1se1";

/**
 * An `asset.add` of a made-up video file (arch D40: a location, an `fp2` fingerprint). `path`
 * relative: below the project folder (a principal with roots, an agent, adds only inside it:
 * readiness audit CTRL-9); absolute: below a linked folder elsewhere (`ELSEWHERE_FOLDER`).
 */
export function addAsset(placeholder = "$a", path = "media/a.mov"): Record<string, unknown> {
  const location = isAbsolute(path) ? { root: { kind: "folder", id: ELSEWHERE_FOLDER }, path: basename(path) } : { root: { kind: "project" }, path };
  return {
    op: "asset.add",
    id: placeholder,
    location,
    duration: "600",
    video: { width: 1920, height: 1080, rate: "30" },
    audio: null,
    fingerprint: `fp2:${"0".repeat(64)}`,
  };
}

/** The id a commit minted for `placeholder`: minted ids carry the device tag (`a1_7kq3`), so tests read them back. */
export function minted(exit: Exit, placeholder = "$a"): string {
  const id = ok<{ bindings: Record<string, string> }>(exit).bindings[placeholder];
  if (id === undefined) throw new Error(`no binding for ${placeholder}: ${JSON.stringify(exit)}`);
  return id;
}

/** `asset`: the whole id the asset was minted as (`minted`); a bare `a1` no longer names it. */
export function insert(at: number, duration = 1, asset = "a1"): Record<string, unknown> {
  return { op: "clip.insert", id: "$c", track: "t1", at: String(at), asset, sourceIn: "0", duration: String(duration) };
}
