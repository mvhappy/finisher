// A server in this process for the agent session tests (7A Task 7): its clock is the test's,
// its agent core is handed over, and sessions are opened through `openSession` with the root
// branch created through the registry as the `local` starter, as the runtime does (`agent-open.ts`).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { formatWithOptions } from "node:util";
import type { CredentialFile } from "@finisher/contracts";
import { Cause, Effect, Exit as Ended, Fiber } from "effect";
import { expect } from "vitest";
import { b64u, canonicalEndpoint, helloProof, proveMac, sameMac } from "../../src/auth/crypto.ts";
import type { AgentCore } from "../../src/agent/core.ts";
import type { AgentRuntimeParts, AgentServeOptions } from "../../src/agent/wiring.ts";
import type { JobEngine } from "../../src/jobs/api.ts";
import type { JobEngineOptions } from "../../src/jobs/layer.ts";
import { quiesce } from "../../src/agent/exit-guard.ts";
import { resetPathWorker } from "../../src/agent/path-worker.ts";
import { serve, StderrLogger } from "../../src/server.ts";
import { useRegistry } from "./agent-open.ts";
import { connectProved, type Exit, hello, NdjsonClient, ok, type ServerInfo } from "./ndjson-client.ts";

/** A clock the test moves. A timer set on it (`after`, as `Timers`) fires when `advance` reaches it, the earliest first. */
export function testClock(start = Date.now()) {
  let now = start;
  let timers: Array<{ readonly at: number; readonly f: () => void }> = [];
  const advance = (ms: number): number => {
    now += ms;
    const due = timers.filter((t) => t.at <= now).sort((a, b) => a.at - b.at);
    timers = timers.filter((t) => t.at > now);
    for (const t of due) t.f();
    return now;
  };
  const after = (ms: number, f: () => void): (() => void) => {
    const timer = { at: now + ms, f };
    timers.push(timer);
    return () => void (timers = timers.filter((t) => t !== timer));
  };
  return { now: () => now, advance, after, /** The timers set and not yet fired or cancelled. */ pending: () => timers.length };
}

/** A fetch that reaches loopback only: a test server never asks the network for anything. */
export const loopbackFetch: typeof fetch = (input, init) => {
  const url = new URL(typeof input === "string" ? input : input instanceof URL ? input.href : input.url);
  if (url.hostname !== "127.0.0.1" && url.hostname !== "localhost" && url.hostname !== "[::1]") {
    return Promise.reject(new Error(`tests do not reach ${url.hostname}`));
  }
  return fetch(input, init);
};

/**
 * Collects what this process prints to stdout (`process.stdout.write`, and the console methods
 * that print there) until the returned function restores them and answers it; each still prints.
 * Native code writing to descriptor 1 itself is not seen: only a spawned server shows that.
 */
function captureStdout(): () => string {
  const out: string[] = [];
  const stdout = process.stdout;
  const write = stdout.write;
  stdout.write = function (this: unknown, chunk: unknown, ...rest: unknown[]): boolean {
    out.push(typeof chunk === "string" ? chunk : Buffer.from(chunk as Uint8Array).toString());
    return (write as (...a: unknown[]) => boolean).call(this, chunk, ...rest);
  } as typeof write;
  const c = console as unknown as Record<string, (...a: unknown[]) => void>;
  const saved = (["log", "info", "debug"] as const).map((m) => [m, c[m]!] as const);
  for (const [m, f] of saved) c[m] = (...a: unknown[]) => (out.push(`${formatWithOptions({}, ...a)}\n`), f.apply(console, a));
  return () => {
    stdout.write = write;
    for (const [m, f] of saved) c[m] = f;
    return out.join("");
  };
}

export class AgentServer {
  readonly clients: NdjsonClient[] = [];
  /**
   * `stop()` fails where a spawned server's does (`startServer`): when anything printed to stdout
   * while the server ran (a server's stdout is not its log), and when its shutdown fails (a
   * spawned one exits 1). It also closes this process's path worker, as a spawned server's exit
   * does (`quiesce`), so a thread the server started never outlives it into the next test or the
   * worker's own exit (the exit guard's SIGKILL). Off by default, since a test of its own may
   * print; the files that moved from a spawned server to this one turn it on.
   */
  likeSpawned = false;
  #stdout: (() => string) | undefined;
  readonly time = testClock();
  #running: { fiber: Fiber.Fiber<unknown, unknown>; info: ServerInfo; core: AgentCore; agents: AgentRuntimeParts } | undefined;
  /** The server while it starts: a test that times out before it is ready still stops it. */
  #starting: Fiber.Fiber<unknown, unknown> | undefined;

  readonly serverData: string;
  /** The agent runtime's options (7A Task 12: the fake harness's scripts, no timers). */
  agentOptions: AgentServeOptions;
  /** The job engine's options (7G Task 13: `register` reads the server's kind table). */
  jobOptions: JobEngineOptions | undefined;
  /** The server's own job engine, as `server.ts` built and wired it (7G Task 13 review). */
  jobEngine: JobEngine | undefined;

  constructor(serverData: string, agentOptions: AgentServeOptions = {}) {
    this.serverData = serverData;
    // No login shell per test server (owner answer O11's read, `sandbox/login-path.ts`): the
    // sessions keep the test's own `PATH` unless a test gives one.
    this.agentOptions = { timers: false, fetch: loopbackFetch, loginPath: async () => undefined, ...agentOptions };
  }

  /** The runtime, admin and adapters `server.ts` built (7A Task 12). */
  get agents(): AgentRuntimeParts {
    return this.#running!.agents;
  }

  get info(): ServerInfo {
    return this.#running!.info;
  }

  get core(): AgentCore {
    return this.#running!.core;
  }

  async start(): Promise<void> {
    if (this.likeSpawned && this.#stdout === undefined) this.#stdout = captureStdout();
    let ready!: (i: ServerInfo) => void;
    const info = new Promise<ServerInfo>((r) => (ready = r));
    let core: AgentCore | undefined;
    let agents: AgentRuntimeParts | undefined;
    const fiber = Effect.runFork(
      serve({
        serverData: this.serverData,
        credentials: { clock: this.time.now, sweepMs: 20 },
        timers: this.time,
        onAgentCore: (c) => (core = c),
        agents: this.agentOptions,
        jobs: { ...this.jobOptions, onEngine: (e) => (this.jobOptions?.onEngine?.(e), (this.jobEngine = e)) },
        onAgentRuntime: (a) => (agents = a),
        onReady: (i) => ready(i as ServerInfo),
      }).pipe(Effect.provide(StderrLogger)),
    );
    this.#starting = fiber;
    // A start that fails (a socket path too long for macOS's deep `TMPDIR`, say) fails here, not
    // with the test's timeout.
    const ended = Effect.runPromise(Fiber.await(fiber)).then((exit) => {
      throw new Error(`finisherd ended before it was ready: ${Ended.isFailure(exit) ? Cause.pretty(exit.cause) : "no failure"}`);
    });
    const got = await Promise.race([info, ended]);
    ended.catch(() => undefined);
    this.#starting = undefined;
    this.#running = { fiber, info: got, core: core!, agents: agents! };
    useRegistry(core!, agents!);
  }

  async stop(): Promise<void> {
    for (const c of this.clients.splice(0)) await c.close();
    const starting = this.#starting;
    this.#starting = undefined;
    // A server that was ready: one still starting is interrupted on purpose, and a failed start
    // has failed its `start()`.
    const fiber = this.#running?.fiber;
    if (starting !== undefined) await Effect.runPromise(Fiber.interrupt(starting));
    if (this.#running !== undefined) await Effect.runPromise(Fiber.interrupt(this.#running.fiber));
    this.#running = undefined;
    const exit = fiber === undefined ? undefined : await Effect.runPromise(Fiber.await(fiber));
    let closed = true;
    if (this.likeSpawned) {
      resetPathWorker();
      closed = await quiesce();
    }
    const printed = this.#stdout?.();
    this.#stdout = undefined;
    if (printed) throw new Error(`finisherd wrote to stdout: ${printed}`);
    if (this.likeSpawned && exit !== undefined && Ended.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)) {
      throw new Error(`finisherd's shutdown failed: ${Cause.pretty(exit.cause)}`);
    }
    if (!closed) throw new Error("finisherd's path threads did not stop");
  }

  async local(): Promise<NdjsonClient> {
    return this.connect("local");
  }

  /** The owner's console connection (human-only calls with the challenge code: `confirmed`). */
  async console(): Promise<NdjsonClient> {
    return this.connect("console");
  }

  async connect(credential: "local" | "console"): Promise<NdjsonClient> {
    const c = await connectProved({ info: this.info, serverData: this.serverData }, credential);
    this.clients.push(c);
    return c;
  }

  /** Connects and proves `file` as `fin` does: the `auth.prove` exit and whether the server proved itself. */
  async proveAs(file: CredentialFile): Promise<{ client: NdjsonClient; exit: Exit; proved: boolean }> {
    const client = await NdjsonClient.connect(this.info.socket);
    this.clients.push(client);
    const key = b64u.decode(file.key)!;
    const endpoint = canonicalEndpoint(this.info.socket);
    const { clientNonce, exit } = await hello(client, { env: file.env, endpoint, credential: { kind: file.kind, id: file.id } });
    const answer = ok<{ envId: string; endpoint: string; serverNonce: string; proof?: string }>(exit);
    const serverNonce = b64u.decode(answer.serverNonce)!;
    const proof = answer.proof === undefined ? null : b64u.decode(answer.proof);
    const proved = proof !== null && sameMac(proof, helloProof(key, answer.envId, answer.endpoint, clientNonce, serverNonce));
    const mac = proveMac(key, answer.envId, answer.endpoint, serverNonce, clientNonce);
    return { client, exit: await client.call("auth.prove", { mac: b64u.encode(mac) }), proved };
  }

  /** A client proved with the credential file at `path`. */
  async agent(path: string): Promise<NdjsonClient> {
    const { client, exit, proved } = await this.proveAs(readCredential(path));
    expect(proved).toBe(true);
    ok(exit);
    return client;
  }
}

export function readCredential(path: string): CredentialFile {
  return JSON.parse(readFileSync(path, "utf8")) as CredentialFile;
}

export { open, type OpenOptions, rpcBranchOps } from "./agent-open.ts";

/** The `code` of a failed exit, `undefined` for a success. */
export const code = (e: Exit) => (e.ok ? undefined : e.error.code);

export const projectDir = (tmp: string, name: string) => join(tmp, name);
