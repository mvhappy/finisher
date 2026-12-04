// Codex sessions over `fake-codex` for the session tests (plan 7E Task 10): the runtime over a
// server (`codexServer`) and the adapter over a watched session sandbox (`openWatched`). Codex
// runs on the user's own home (Task 9R): each case gives the server process a `HOME` of the
// test's own (`<tmp>/home`, its `.codex` holding the sign-in), so the runner's never shows.
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Node, ProviderEvent, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Cause, Effect, Exit, Scope, Stream } from "effect";
import { expect } from "vitest";
import type { CallGate, ProviderSession, SessionSpec } from "../../src/agent/adapter.ts";
import { CodexAdapter, type CodexDeps, type CodexRequests } from "../../src/agent/codex/adapter.ts";
import type { CodexDetection } from "../../src/agent/codex/detect.ts";
import { checkCodeModeHost } from "../../src/agent/codex/host.ts";
import { CodexModelCache } from "../../src/agent/codex/models.ts";
import { pinnedCodexVersion } from "../../src/agent/codex/pin.ts";
import { openSessionSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps, type SpawnOptions } from "../../src/agent/sandbox.ts";
import { resolveFinPath } from "../../src/agent/settings.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../../src/sandbox/status.ts";
import { AgentServer } from "./agent-server.ts";
import { installFakeCodex } from "./fake-codex.ts";
import { located } from "./located.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./ndjson-client.ts";
import { deadline, poll } from "./hang-guard.ts";

export const PIN = pinnedCodexVersion();
export const MODEL = "gpt-6.1-sol";
export const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);

/** One test's state: its temp root, its server, the cleanups it registered. */
export interface Ctx {
  tmp: string;
  server: AgentServer | undefined;
  restore: (() => SandboxStatus) | undefined;
  readonly cleanups: (() => Promise<void>)[];
}

export const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
export const NOT_READY = withAgent({ kind: "disabled", reason: "profileNotReady" });

/** Whether the `agent` profile is enforced here (else, under FIN_REQUIRE_LANDLOCK=1, a failure). */
export function enforced(): boolean {
  const m = sandboxStatus().agent;
  if (m.kind === "enforced" && existsSync(FIN)) return true;
  expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
  return false;
}

/** The user's own Codex home for `ctx` (`<tmp>/home/.codex`), signed in. */
export function codexHomeOf(ctx: Ctx): string {
  const home = join(ctx.tmp, "home", ".codex");
  mkdirSync(home, { recursive: true, mode: 0o700 });
  writeFileSync(join(home, "auth.json"), JSON.stringify({ account: { email: "tester@example.invalid", planType: "plus" } }), { mode: 0o600 });
  return home;
}

/** `fake-codex` as `<dir>/codex` with its sidecar and script; `observed` records every process. */
export function installFake(ctx: Ctx, script: Record<string, unknown>): { bin: string; observed: string; dir: string; script(s: Record<string, unknown>): void } {
  const dir = join(ctx.tmp, `codex-${Math.random().toString(36).slice(2, 8)}`);
  const observed = join(dir, "observed.json");
  const bin = installFakeCodex(dir, ctx.tmp, { script: "script.json", observed, version: PIN });
  const write = (s: Record<string, unknown>) => writeFileSync(join(dir, "script.json"), JSON.stringify(s));
  write(script);
  return { bin, observed, dir, script: write };
}

export interface Process {
  argv: string[];
  clientInfo?: { name: string; version: string };
  received?: { method: string; id?: unknown; params?: Record<string, unknown> }[];
  answers?: { id: unknown; method: string; result?: Record<string, unknown>; error?: unknown; late?: boolean }[];
  steers?: { turnId: string; input: unknown; joined: boolean }[];
  guardianReviews?: { target: string; status: string }[];
  guardianFallback?: boolean;
  scriptErrors?: unknown[];
  exit?: unknown;
}
/** The session processes (not detection's or the probe's), in start order. */
export const sessions = (observed: string): Process[] =>
  existsSync(observed) ? (JSON.parse(readFileSync(observed, "utf8")) as Process[]).filter((p) => p.clientInfo?.name === "finisher" && p.clientInfo.version === "session") : [];
export const sent = (p: Process | undefined, method: string) => (p?.received ?? []).filter((r) => r.method === method);
export const texts = (r: { params?: Record<string, unknown> }) => ((r.params?.input ?? []) as { text?: string }[]).map((i) => i.text);

/** A notification the fake writes as given (`$threadId`/`$turnId` replaced). */
export const itemNote = (kind: "started" | "completed", item: Record<string, unknown>) => ({ method: `item/${kind}`, params: { item, threadId: "$threadId", turnId: "$turnId", ...(kind === "started" ? { startedAtMs: 1 } : { completedAtMs: 2 }) } });

export async function until<T>(f: () => T | undefined | Promise<T | undefined>, ms = 20_000): Promise<T> {
  const end = deadline(ms);
  const previous = {};
  for (;;) {
    const v = await poll(f, previous);
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 20));
  }
}

// ---- the runtime over the fake ----

export interface Running {
  readonly local: NdjsonClient;
  readonly owner: NdjsonClient;
  readonly projectId: string;
  readonly serverData: string;
  readonly fake: ReturnType<typeof installFake>;
}

/** Saves and sets `HOME` and `CODEX_HOME` for the server process (restored by the cleanups). */
function ownHome(ctx: Ctx): void {
  const saved = { home: process.env.HOME, codex: process.env.CODEX_HOME };
  process.env.HOME = join(ctx.tmp, "home");
  delete process.env.CODEX_HOME;
  ctx.cleanups.push(async () => {
    if (saved.home === undefined) delete process.env.HOME;
    else process.env.HOME = saved.home;
    if (saved.codex === undefined) delete process.env.CODEX_HOME;
    else process.env.CODEX_HOME = saved.codex;
  });
}

export async function codexServer(ctx: Ctx, script: Record<string, unknown>, opts: { status?: () => SandboxStatus; enabled?: boolean; guardian?: boolean; codex?: Record<string, unknown>; agents?: Record<string, unknown> } = {}): Promise<Running> {
  const previous = setSandboxStatusSource(opts.status ?? NOT_READY);
  ctx.restore ??= previous;
  ownHome(ctx);
  codexHomeOf(ctx);
  const serverData = join(ctx.tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  const fake = installFake(ctx, script);
  process.env.FIN_CODEX_BIN = fake.bin;
  const codex = { enabled: opts.enabled ?? true, ...(opts.guardian === undefined ? {} : { guardian: opts.guardian }), ...opts.codex };
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { codex, ...(existsSync(FIN) ? { finPath: FIN } : {}), ...opts.agents } }));
  ctx.server = new AgentServer(serverData, { timers: false });
  await ctx.server.start();
  const local = await ctx.server.local();
  const owner = await ctx.server.console();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(ctx.tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
  return { local, owner, projectId, serverData, fake };
}

export async function start(r: Running, prompt = "go"): Promise<Session> {
  return ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt })).sessionInfo;
}

export async function settle(r: Running, sessionId: string): Promise<Session> {
  return until(async () => {
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.get", { sessionId }));
    return session.status === "idle" || session.status === "interrupted" || session.status === "ended" ? session : undefined;
  });
}

export const nodesOf = (ctx: Ctx, sessionId: string): Node[] => ctx.server!.core.store.nodes(sessionId, 1, 1000) as Node[];
export const kinds = (ns: Node[]) => ns.map((n) => n.kind);
export const notices = (ns: Node[], k: string) => ns.filter((n) => n.kind === "notice" && (n.payload as Record<string, unknown>)[k] !== undefined).map((n) => (n.payload as Record<string, unknown>)[k]);
export const errors = (ns: Node[]) => ns.filter((n) => n.kind === "error").map((n) => n.payload as { code: string; fix?: string; details: Record<string, unknown> });
export const content = (ns: Node[]) => ns.filter((n) => n.kind !== "notice");
export const approvals = (ns: Node[]) => ns.filter((n) => n.kind === "approval").map((n) => n.payload as Record<string, unknown>);

// ---- the adapter over a watched sandbox ----

export const SESSION_ID = "01S0000000000000000000000C";

export interface Rig {
  readonly serverData: string;
  readonly box: SessionSandbox;
  readonly sandboxDeps: SessionSandboxDeps;
  readonly fake: ReturnType<typeof installFake>;
  readonly session: Session;
}

export interface Watched {
  readonly provider: ProviderSession;
  readonly events: ProviderEvent[];
  readonly kills: { signal: string; at: number }[];
  readonly stdinEnds: number[];
  readonly spawns: { argv: readonly string[]; opts: SpawnOptions; pid: number; exitedAt?: number }[];
  readonly rig: Rig;
  close(): Promise<void>;
}

export interface WatchOptions {
  readonly rig?: Rig;
  readonly enabled?: boolean;
  readonly guardian?: boolean;
  readonly tools?: readonly string[];
  /** A resumed session: its thread id. */
  readonly thread?: string;
  readonly detection?: Partial<CodexDetection>;
  /** stdin's end is recorded, not passed on (the fake would exit at once). */
  readonly holdStdin?: boolean;
  readonly interruptWaitMs?: number;
  readonly stdinGraceMs?: number;
  readonly closeGraceMs?: number;
  readonly idleCloseMs?: number;
  readonly requests?: CodexRequests;
  readonly deps?: Partial<CodexDeps>;
  /** The runtime's budget gate (`SessionSpec.gate`). */
  readonly gate?: CallGate;
  readonly mayFail?: true;
  /** Told the rig before the adapter opens (a test's own probe needs its sandbox). */
  readonly onRig?: (rig: Rig) => void;
}

export async function rigFor(ctx: Ctx, script: Record<string, unknown>): Promise<Rig> {
  const fake = installFake(ctx, script);
  const serverData = join(ctx.tmp, "data");
  const projectDir = join(ctx.tmp, "P");
  codexHomeOf(ctx);
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  mkdirSync(projectDir, { recursive: true });
  mkdirSync(join(ctx.tmp, "hosts"), { recursive: true });
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", LANG: "C.UTF-8", HOME: join(ctx.tmp, "home") };
  const sandboxDeps: SessionSandboxDeps = { serverData, projectDirOf: () => projectDir, finPath: "/bin/sh", localEndpoint: join(serverData, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(ctx.tmp, "hosts") };
  const session = { id: SESSION_ID, projectId: "01P0000000000000000000000C", harness: "codex", mode: "draft", role: "editor", model: MODEL } as unknown as Session;
  const boxScope = await Effect.runPromise(Scope.make());
  ctx.cleanups.push(() => Effect.runPromise(Scope.close(boxScope, Exit.void)));
  const box = await Effect.runPromise(Scope.provide(boxScope)(openSessionSandbox(session, "codex", sandboxDeps)));
  return { serverData, box, sandboxDeps, fake, session };
}

export async function openWatched(ctx: Ctx, script: Record<string, unknown>, opts: WatchOptions & { mayFail: true }): Promise<{ failure?: { code: string; details: Record<string, unknown> }; error?: unknown; spawns: Watched["spawns"] }>;
export async function openWatched(ctx: Ctx, script: Record<string, unknown>, opts?: WatchOptions): Promise<Watched>;
export async function openWatched(ctx: Ctx, script: Record<string, unknown>, opts: WatchOptions = {}): Promise<Watched | { failure?: { code: string; details: Record<string, unknown> }; error?: unknown; spawns: Watched["spawns"] }> {
  const rig = opts.rig ?? (await rigFor(ctx, script));
  if (opts.rig !== undefined) rig.fake.script(script);
  opts.onRig?.(rig);
  const kills: Watched["kills"] = [];
  const stdinEnds: number[] = [];
  const spawns: Watched["spawns"] = [];
  const watched: SessionSandbox = {
    ...rig.box,
    spawn: (argv, o) =>
      Effect.map(rig.box.spawn(argv, o), (child): SandboxedChild => {
        const spawn: Watched["spawns"][number] = { argv, opts: o, pid: child.pid };
        spawns.push(spawn);
        const stdin =
          opts.holdStdin === true
            ? new Proxy(child.stdin, {
                get: (t, k) => {
                  if (k === "end") return () => void stdinEnds.push(Date.now());
                  const v = Reflect.get(t, k, t) as unknown;
                  return typeof v === "function" ? (v as (...x: unknown[]) => unknown).bind(t) : v;
                },
              })
            : child.stdin;
        return {
          pid: child.pid,
          stdin,
          stdout: child.stdout,
          stderr: child.stderr,
          exited: child.exited.then((e) => ((spawn.exitedAt = Date.now()), e)),
          kill: (signal = "SIGTERM") => {
            kills.push({ signal, at: Date.now() });
            child.kill(signal);
          },
        };
      }),
  };
  const detection: CodexDetection = { ...located(rig.fake.bin), host: checkCodeModeHost(realpathSync(rig.fake.bin), { platform: process.platform, dev: true }), version: PIN, pinned: PIN, signedIn: true, authMethod: "chatgpt", planType: "plus", ...opts.detection };
  const adapter = CodexAdapter({
    sandbox: rig.sandboxDeps,
    sessions: { get: (id) => (id === rig.session.id ? rig.session : undefined) },
    models: new CodexModelCache(join(ctx.tmp, "models-only")),
    detect: () => Effect.succeed(detection),
    enabled: () => opts.enabled ?? true,
    guardian: () => opts.guardian ?? true,
    interruptWaitMs: opts.interruptWaitMs ?? 400,
    stdinGraceMs: opts.stdinGraceMs ?? 300,
    closeGraceMs: opts.closeGraceMs ?? 2000,
    idleCloseMs: opts.idleCloseMs ?? 0,
    ...(opts.requests === undefined ? {} : { requests: opts.requests }),
    ...opts.deps,
  });
  const spec: SessionSpec = {
    sessionId: rig.session.id,
    projectId: rig.session.projectId,
    model: MODEL,
    role: "editor",
    mode: "draft",
    system: "You edit.",
    cwd: rig.box.workspace,
    env: rig.box.env,
    providerRef: opts.thread === undefined ? null : { kind: "codex", id: opts.thread },
    tools: opts.tools ?? ["Bash", "Edit"],
    sandbox: watched,
    ...(opts.gate === undefined ? {} : { gate: opts.gate }),
  };
  const scope = await Effect.runPromise(Scope.make());
  const exit = await Effect.runPromiseExit(Scope.provide(scope)(adapter.open(spec)));
  if (Exit.isFailure(exit)) {
    await Effect.runPromise(Scope.close(scope, Exit.void));
    if (opts.mayFail !== true) throw new Error(`open failed: ${JSON.stringify(exit.cause)}`);
    const m = /"code":"([A-Z_]+)".*?"details":(\{[^{}]*\})/.exec(JSON.stringify(exit.cause));
    // `error`: the failure itself, for details the pattern cannot take (nested objects).
    return { failure: { code: m?.[1] ?? "", details: m === null ? {} : (JSON.parse(m[2]!) as Record<string, unknown>) }, error: Cause.squash(exit.cause), spawns };
  }
  const provider = exit.value;
  const events: ProviderEvent[] = [];
  const pump = Effect.runPromise(Stream.runForEach(provider.events, (b) => Effect.sync(() => events.push(b.event))));
  let closed = false;
  const close = async () => {
    if (closed) return;
    closed = true;
    await Effect.runPromise(Scope.close(scope, Exit.void));
    await Promise.race([pump, new Promise((r) => setTimeout(r, 3000))]);
  };
  ctx.cleanups.push(close);
  return { provider, events, kills, stdinEnds, spawns, rig, close };
}

export const runEffect = <A>(e: Effect.Effect<A, unknown>) => Effect.runPromise(e as Effect.Effect<A>);
export const waitFor = (w: Watched, f: (e: ProviderEvent) => boolean) => until(() => (w.events.some(f) ? true : undefined));
export const typed = (t: ProviderEvent["type"]) => (e: ProviderEvent) => e.type === t;
