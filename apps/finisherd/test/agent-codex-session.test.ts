// Codex sessions (plan 7E Task 10; Decisions 4, 12–14, 16, 17; Review Focus 3, 5): the real
// runtime, store and `control.db` over `fake-codex` started through the session sandbox, in
// `direct` mode and, where Landlock enforces it, in `launcher` mode. Adapter-level cases (the
// interrupt's order, a replaced instance, the spawn's options, resume and idle close) wrap the
// sandbox's `spawn` to see every signal, stdin's end and the options.
//
// Owner decision 2026-11-14 (Codex on the user's own home): nothing here asserts isolation
// behaviour; the instance check is 7E-1's `checkInstance`, which the fake passes.
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Node, ProviderEvent, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { ProviderSession, SessionSpec } from "../src/agent/adapter.ts";
import { CodexAdapter, type CodexRequests, detectionRefusal } from "../src/agent/codex/adapter.ts";
import { type CodexDetection, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { CodexModelCache } from "../src/agent/codex/models.ts";
import { pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { refusal } from "../src/agent/codex/server-requests.ts";
import { openSessionSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps, type SpawnOptions } from "../src/agent/sandbox.ts";
import { resolveFinPath } from "../src/agent/settings.ts";
import { finError } from "../src/errors.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";
const FAKE = fileURLToPath(new URL(`../../../target/debug/fake-codex${WIN ? ".exe" : ""}`, import.meta.url));
const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE) && !REQUIRE));
const PIN = pinnedCodexVersion();
const MODEL = "gpt-6.1-sol";

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, bin: process.env.FIN_CODEX_BIN };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready], ["FIN_CODEX_BIN", saved.bin]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
let server: AgentServer | undefined;
let restore: (() => SandboxStatus) | undefined;
const cleanups: (() => Promise<void>)[] = [];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-session-")));
});
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  await server?.stop();
  server = undefined;
  if (restore !== undefined) setSandboxStatusSource(restore);
  restore = undefined;
  invalidateCodexDetection();
  if (saved.bin === undefined) delete process.env.FIN_CODEX_BIN;
  else process.env.FIN_CODEX_BIN = saved.bin;
  rmSync(tmp, { recursive: true, force: true });
});

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const NOT_READY = withAgent({ kind: "disabled", reason: "profileNotReady" });
function enforced(): boolean {
  const m = sandboxStatus().agent;
  if (m.kind === "enforced" && existsSync(FIN)) return true;
  expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
  return false;
}

/** `fake-codex` as `<dir>/codex` with its sidecar and script; `observed` records every process. */
function installFake(script: Record<string, unknown>): { bin: string; observed: string; dir: string } {
  const dir = mkdtempSync(join(tmp, "codex-"));
  const bin = join(dir, "codex");
  copyFileSync(FAKE, bin);
  chmodSync(bin, 0o755);
  const observed = join(dir, "observed.json");
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  writeFileSync(join(dir, "fake-codex.json"), JSON.stringify({ script: "script.json", observed, version: PIN }));
  return { bin, observed, dir };
}

interface Process {
  argv: string[];
  clientInfo?: { name: string; version: string };
  received?: { method: string; id?: unknown; params?: Record<string, unknown> }[];
  answers?: { id: unknown; method: string; result?: Record<string, unknown>; error?: unknown; late?: boolean }[];
  steers?: { turnId: string; input: unknown; joined: boolean }[];
  exit?: unknown;
}
/** The session processes (not detection's or the probe's), in start order. */
const sessions = (observed: string): Process[] =>
  existsSync(observed) ? (JSON.parse(readFileSync(observed, "utf8")) as Process[]).filter((p) => p.clientInfo?.name === "finisher" && p.clientInfo.version === "session") : [];
const sent = (p: Process | undefined, method: string) => (p?.received ?? []).filter((r) => r.method === method);
const texts = (r: { params?: Record<string, unknown> }) => ((r.params?.input ?? []) as { text?: string }[]).map((i) => i.text);

const at = (ms: number) => ms;
/** A notification the fake writes as given (`$threadId`/`$turnId` replaced). */
const itemNote = (kind: "started" | "completed", item: Record<string, unknown>) => ({ method: `item/${kind}`, params: { item, threadId: "$threadId", turnId: "$turnId", ...(kind === "started" ? { startedAtMs: at(1) } : { completedAtMs: at(2) }) } });

// ---- the runtime over the fake ----

interface Running {
  readonly local: NdjsonClient;
  readonly projectId: string;
  readonly serverData: string;
  readonly fake: ReturnType<typeof installFake>;
}

async function codexServer(script: Record<string, unknown>, opts: { status?: () => SandboxStatus; enabled?: boolean } = {}): Promise<Running> {
  const previous = setSandboxStatusSource(opts.status ?? NOT_READY);
  restore ??= previous;
  const serverData = join(tmp, "server-data");
  mkdirSync(join(serverData, "providers", "codex", "home"), { recursive: true, mode: 0o700 });
  const fake = installFake(script);
  process.env.FIN_CODEX_BIN = fake.bin;
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { codex: { enabled: opts.enabled ?? true } } }));
  // What a person's `codex login` left (the fake reads its account from it).
  writeFileSync(join(serverData, "providers", "codex", "home", "auth.json"), JSON.stringify({ account: { email: "tester@example.invalid", planType: "plus" } }), { mode: 0o600 });
  server = new AgentServer(serverData, { timers: false });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
  return { local, projectId, serverData, fake };
}

async function start(r: Running, prompt = "go"): Promise<Session> {
  return ok<{ session: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt })).session;
}

async function until<T>(f: () => T | undefined | Promise<T | undefined>, ms = 20_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 20));
  }
}

async function settle(r: Running, sessionId: string): Promise<Session> {
  return until(async () => {
    const { session } = ok<{ session: Session }>(await r.local.call("agent.session.get", { sessionId }));
    return session.status === "idle" || session.status === "interrupted" || session.status === "ended" ? session : undefined;
  });
}

const nodes = (sessionId: string): Node[] => server!.core.store.nodes(sessionId, 1, 1000) as Node[];
const kinds = (ns: Node[]) => ns.map((n) => n.kind);
const notices = (ns: Node[], k: string) => ns.filter((n) => n.kind === "notice" && (n.payload as Record<string, unknown>)[k] !== undefined).map((n) => (n.payload as Record<string, unknown>)[k]);
const errors = (ns: Node[]) => ns.filter((n) => n.kind === "error").map((n) => n.payload as { code: string; fix?: string; details: Record<string, unknown> });
const content = (ns: Node[]) => ns.filter((n) => n.kind !== "notice");

const CHANGE = [{ path: "notes.txt", kind: { type: "add" }, diff: "written\n" }];
const TURN = {
  turns: [
    {
      steps: [
        {
          emit: [
            itemNote("started", { type: "reasoning", id: "rs_1", summary: [], content: [] }),
            { method: "item/reasoning/summaryTextDelta", params: { delta: "pondering-delta", itemId: "rs_1", summaryIndex: 0, threadId: "$threadId", turnId: "$turnId" } },
            itemNote("completed", { type: "reasoning", id: "rs_1", summary: ["Look first."], content: [] }),
            itemNote("started", { type: "agentMessage", id: "msg_1", text: "" }),
            { method: "item/agentMessage/delta", params: { delta: "Hel", itemId: "msg_1", threadId: "$threadId", turnId: "$turnId" } },
            { method: "item/agentMessage/delta", params: { delta: "lo", itemId: "msg_1", threadId: "$threadId", turnId: "$turnId" } },
            itemNote("completed", { type: "agentMessage", id: "msg_1", text: "Hello" }),
          ],
        },
        { patch: { changes: CHANGE, itemId: "fc_1" } },
        { say: "Done." },
        { usage: { last: { inputTokens: 1200, cachedInputTokens: 400, outputTokens: 80, reasoningOutputTokens: 16 } } },
      ],
    },
  ],
};

describe("a turn through the runtime", () => {
  async function promptToNodes(status?: () => SandboxStatus) {
    const r = await codexServer(TURN, status === undefined ? {} : { status });
    const s = await start(r);
    const done = await settle(r, s.id);
    expect(done.status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const ns = nodes(s.id);
    expect(kinds(content(ns))).toEqual(["userMessage", "reasoning", "assistantMessage", "toolCall", "toolResult", "assistantMessage", "usage"]);
    expect(content(ns)[1]!.payload).toEqual({ summary: "Look first." });
    expect(content(ns)[2]!.payload).toEqual({ role: "assistant", blocks: [{ type: "text", text: "Hello" }] });
    // A patch is a tool pair (refused until Task 11 routes approvals: declined, nothing written).
    expect(content(ns)[3]!.payload).toEqual({ tool: "apply_patch", input: { changes: CHANGE } });
    expect(content(ns)[4]).toMatchObject({ callId: content(ns)[3]!.callId, payload: { ok: false, output: { status: "declined" } } });
    expect(content(ns)[6]!.payload).toMatchObject({ input: 800, cacheRead: 400, output: 80, reasoning: 16 });
    expect(server!.core.store.run(content(ns)[0]!.runId!)).toMatchObject({ status: "completed" });
    // deltas_streamed_not_stored: the partial texts are in no node.
    expect(JSON.stringify(ns)).not.toMatch(/"Hel"|"lo"|pondering-delta/);
    // Under the launcher the fake cannot write beside its binary (the bundled directory is read
    // only): what it received is checked in direct mode.
    if (status !== undefined) return;
    const procs = sessions(r.fake.observed);
    expect(procs).toHaveLength(1);
    expect(sent(procs[0], "turn/start").map(texts)).toEqual([[expect.any(String), "go"]]);
    expect(procs[0]!.answers?.find((a) => a.method === "item/fileChange/requestApproval")?.result).toEqual({ decision: "decline" });
  }

  withFake("prompt_to_nodes (direct)", async () => {
    await promptToNodes();
  });

  withFake("prompt_to_nodes (launcher)", async () => {
    if (!enforced()) return;
    await promptToNodes(withAgent(sandboxStatus().agent));
  });

  withFake("provider_ref_recorded_before_first_turn: the thread/start answer's id is on the session row while the first turn runs", async () => {
    const r = await codexServer({ turns: [{ steps: [{ say: "working" }, { sleep: 60_000 }] }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    const p = sessions(r.fake.observed)[0]!;
    const thread = (p.answers ?? []).find((a) => a.method === "thread/start");
    const threadId = (sent(p, "turn/start")[0]!.params as { threadId: string }).threadId;
    expect(JSON.parse(server!.core.store.providerRef(s.id)!)).toEqual({ kind: "codex", id: threadId });
    expect(thread === undefined || (thread.result as { thread: { id: string } }).thread.id === threadId).toBe(true);
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(r, s.id)).status).toBe("interrupted");
  });

  withFake("steer_joins_running_turn: one turn/completed, one run", async () => {
    const r = await codexServer({ turns: [{ steps: [{ say: "first" }, { expect: "steer" }, { say: "steered" }, { usage: { last: { inputTokens: 5, outputTokens: 1 } } }] }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    expect(ok<{ queued: boolean }>(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }))).toEqual({ queued: false });
    expect((await settle(r, s.id)).status).toBe("idle");
    const ns = nodes(s.id);
    expect(new Set(ns.map((n) => n.runId)).size).toBe(1);
    expect(kinds(content(ns))).toEqual(["userMessage", "assistantMessage", "userMessage", "assistantMessage", "usage"]);
    const p = sessions(r.fake.observed)[0]!;
    expect(sent(p, "turn/start")).toHaveLength(1);
    expect(p.steers).toEqual([expect.objectContaining({ joined: true, input: [{ type: "text", text: "also this" }] })]);
    expect((sent(p, "turn/steer")[0]!.params as { expectedTurnId: string }).expectedTurnId).toBe(p.steers![0]!.turnId);
  });

  withFake("steer_refused_is_held_then_sent: the refused text is the run's next Codex turn", async () => {
    const r = await codexServer({ turns: [{ steer: "refuse", steps: [{ say: "first" }, { sleep: 1500 }, { say: "after" }] }, { steps: [{ say: "held turn" }, { usage: { last: { inputTokens: 3, outputTokens: 1 } } }] }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    expect((await settle(r, s.id)).status).toBe("idle");
    const ns = nodes(s.id);
    expect(new Set(ns.map((n) => n.runId)).size).toBe(1);
    expect(server!.core.store.run(ns[0]!.runId!)).toMatchObject({ status: "completed" });
    const p = sessions(r.fake.observed)[0]!;
    expect(p.steers).toEqual([expect.objectContaining({ joined: false })]);
    expect(sent(p, "turn/start").map(texts)).toEqual([[expect.any(String), "go"], ["also this"]]);
    expect(JSON.stringify(ns)).toContain("held turn");
    expect(notices(ns, "steerReturned")).toEqual([]);
  });

  withFake("held_steer_returned_on_interrupt: notice {steerReturned}, never sent", async () => {
    const r = await codexServer({ turns: [{ steer: "refuse", steps: [{ say: "first" }, { sleep: 60_000 }] }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "assistantMessage") ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    await until(() => (sessions(r.fake.observed)[0]?.steers?.length === 1 ? true : undefined));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const steer = nodes(s.id).find((n) => n.kind === "userMessage" && (n.payload as { trigger?: string }).trigger === "steer")!;
    expect(await until(() => notices(nodes(s.id), "steerReturned")[0])).toEqual({ harness: "codex", steers: [{ text: "also this", nodeId: steer.id, at: steer.createdAt }] });
    expect(sent(sessions(r.fake.observed)[0], "turn/start")).toHaveLength(1);
  });

  withFake("interrupt: a patch in flight gets the runtime's synthetic result; the turn is stopped, not failed", async () => {
    const r = await codexServer({ turns: [{ steps: [{ emit: [itemNote("started", { type: "fileChange", id: "fc_9", status: "inProgress", changes: CHANGE })] }, { sleep: 60_000 }] }] });
    const s = await start(r);
    await until(() => (nodes(s.id).some((n) => n.kind === "toolCall") ? true : undefined));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(r, s.id)).status).toBe("interrupted");
    expect(nodes(s.id).find((n) => n.kind === "toolResult")?.payload).toMatchObject({ ok: false, synthetic: true, code: "SESSION_INTERRUPTED" });
    expect(errors(nodes(s.id))).toEqual([]);
    expect(sent(sessions(r.fake.observed)[0], "turn/interrupt")).toHaveLength(1);
  });

  withFake("exit_mid_turn_is_provider_exited", async () => {
    const r = await codexServer({ turns: [{ steps: [{ say: "partial" }, { crash: { signal: "KILL" } }] }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("interrupted");
    expect(errors(nodes(s.id))).toEqual([expect.objectContaining({ code: "PROVIDER_EXITED", details: { code: null, signal: "SIGKILL" } })]);
  });

  withFake("unknown_notification_is_notice", async () => {
    const r = await codexServer({ turns: [{ steps: [{ unknownNotification: true }, { unknownNotification: true }, { say: "ok" }] }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("idle");
    expect(notices(nodes(s.id), "unknownEvent")).toEqual(["fake/unknownNotification"]);
  });

  withFake("unauthorized_is_provider_auth_with_fix and retry_is_notice: the unsigned turn of Task 0's capture", async () => {
    const r = await codexServer({ turns: [{ steps: [{ notLoggedIn: true }] }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status).toBe("interrupted");
    const ns = nodes(s.id);
    expect(errors(ns)).toEqual([expect.objectContaining({ code: "PROVIDER_AUTH", fix: "finisherd provider signin codex" })]);
    const retries = notices(ns, "retry") as { attempt: number; code: string }[];
    expect(retries.map((x) => x.attempt)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(new Set(retries.map((x) => x.code))).toEqual(new Set(["PROVIDER_AUTH"]));
    expect(notices(ns, "warning")).toHaveLength(1);
  });
});

describe("registration", () => {
  withFake("harness_absent_when_disabled: planning refuses, nothing runs; an open after the setting was turned off is refused", async () => {
    const r = await codexServer({}, { enabled: false });
    const off = await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt: "go" });
    expect(off.ok ? undefined : off.error.code).toBe("HARNESS_UNKNOWN");
    expect(existsSync(r.fake.observed)).toBe(false);
    const failed = await openWatched({}, { enabled: false, mayFail: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "disabled" } });
    expect(failed.spawns).toEqual([]);
  });
});

// ---- the adapter over a watched sandbox ----

const SESSION_ID = "01S0000000000000000000000C";

interface Rig {
  readonly serverData: string;
  readonly box: SessionSandbox;
  readonly sandboxDeps: SessionSandboxDeps;
  readonly fake: ReturnType<typeof installFake>;
  readonly session: Session;
}

interface Watched {
  readonly provider: ProviderSession;
  readonly events: ProviderEvent[];
  readonly kills: { signal: string; at: number }[];
  readonly stdinEnds: number[];
  readonly spawns: { argv: readonly string[]; opts: SpawnOptions; pid: number; exitedAt?: number }[];
  readonly rig: Rig;
  close(): Promise<void>;
}

interface WatchOptions {
  readonly rig?: Rig;
  readonly enabled?: boolean;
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
  readonly mayFail?: true;
}

const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", LANG: "C.UTF-8" };

async function rigFor(script: Record<string, unknown>): Promise<Rig> {
  const fake = installFake(script);
  const serverData = join(tmp, "data");
  const projectDir = join(tmp, "P");
  mkdirSync(join(serverData, "providers", "codex", "home"), { recursive: true, mode: 0o700 });
  mkdirSync(projectDir, { recursive: true });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  writeFileSync(join(serverData, "providers", "codex", "home", "auth.json"), JSON.stringify({ account: { email: "tester@example.invalid" } }), { mode: 0o600 });
  const sandboxDeps: SessionSandboxDeps = { serverData, projectDirOf: () => projectDir, finPath: "/bin/sh", localEndpoint: join(serverData, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
  const session = { id: SESSION_ID, projectId: "01P0000000000000000000000C", harness: "codex", mode: "draft", role: "editor", model: MODEL } as unknown as Session;
  const boxScope = await Effect.runPromise(Scope.make());
  cleanups.push(() => Effect.runPromise(Scope.close(boxScope, Exit.void)));
  const box = await Effect.runPromise(Scope.provide(boxScope)(openSessionSandbox(session, "codex", sandboxDeps)));
  return { serverData, box, sandboxDeps, fake, session };
}

async function openWatched(script: Record<string, unknown>, opts: WatchOptions & { mayFail: true }): Promise<{ failure?: { code: string; details: Record<string, unknown> }; spawns: Watched["spawns"] }>;
async function openWatched(script: Record<string, unknown>, opts?: WatchOptions): Promise<Watched>;
async function openWatched(script: Record<string, unknown>, opts: WatchOptions = {}): Promise<Watched | { failure?: { code: string; details: Record<string, unknown> }; spawns: Watched["spawns"] }> {
  const rig = opts.rig ?? (await rigFor(script));
  if (opts.rig !== undefined) writeFileSync(join(rig.fake.dir, "script.json"), JSON.stringify(script));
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
  const detection: CodexDetection = { path: rig.fake.bin, version: PIN, pinned: PIN, signedIn: true, authMethod: "chatgpt", planType: "plus", ...opts.detection };
  const adapter = CodexAdapter({
    sandbox: rig.sandboxDeps,
    sessions: { get: (id) => (id === rig.session.id ? rig.session : undefined) },
    models: new CodexModelCache(join(tmp, "models-only")),
    detect: () => Effect.succeed(detection),
    enabled: () => opts.enabled ?? true,
    interruptWaitMs: opts.interruptWaitMs ?? 400,
    stdinGraceMs: opts.stdinGraceMs ?? 300,
    closeGraceMs: opts.closeGraceMs ?? 2000,
    idleCloseMs: opts.idleCloseMs ?? 0,
    ...(opts.requests === undefined ? {} : { requests: opts.requests }),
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
  };
  const scope = await Effect.runPromise(Scope.make());
  const exit = await Effect.runPromiseExit(Scope.provide(scope)(adapter.open(spec)));
  if (Exit.isFailure(exit)) {
    await Effect.runPromise(Scope.close(scope, Exit.void));
    if (opts.mayFail !== true) throw new Error(`open failed: ${JSON.stringify(exit.cause)}`);
    const m = /"code":"([A-Z_]+)".*?"details":(\{[^{}]*\})/.exec(JSON.stringify(exit.cause));
    return { failure: { code: m?.[1] ?? "", details: m === null ? {} : (JSON.parse(m[2]!) as Record<string, unknown>) }, spawns };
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
  cleanups.push(close);
  return { provider, events, kills, stdinEnds, spawns, rig, close };
}

const run = <A>(e: Effect.Effect<A, unknown>) => Effect.runPromise(e as Effect.Effect<A>);
const waitFor = (w: Watched, f: (e: ProviderEvent) => boolean) => until(() => (w.events.some(f) ? true : undefined));
const typed = (t: ProviderEvent["type"]) => (e: ProviderEvent) => e.type === t;

describe("the interrupt (Decision 16)", () => {
  withFake("interrupt_order: turn/interrupt, the wait, stdin's end, then the group kill", async () => {
    const w = await openWatched({ onInterrupt: "ignore", turns: [{ steps: [{ say: "working" }, { sleep: 60_000 }] }] }, { holdStdin: true, interruptWaitMs: 400, stdinGraceMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("message"));
    const t0 = Date.now();
    await run(w.provider.interrupt());
    const p = sessions(w.rig.fake.observed)[0]!;
    expect(sent(p, "turn/interrupt")).toHaveLength(1);
    expect(w.stdinEnds).toHaveLength(1);
    expect(w.stdinEnds[0]! - t0).toBeGreaterThanOrEqual(390);
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
    expect(w.kills[0]!.at - w.stdinEnds[0]!).toBeGreaterThanOrEqual(290);
    await waitFor(w, typed("exited"));
    expect(w.events.at(-1)).toEqual({ type: "exited", code: null, signal: "SIGKILL" });
  });

  withFake("an answered interrupt sends no signal and ends stdin never: the turn ends interrupted, never failed", async () => {
    const w = await openWatched({ turns: [{ steps: [{ say: "working" }, { sleep: 60_000 }] }] }, { interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("message"));
    await run(w.provider.interrupt());
    expect(w.kills).toEqual([]);
    await waitFor(w, typed("turnCompleted"));
    expect(w.events.find((e) => e.type === "turnCompleted")).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(w.events.some((e) => e.type === "turnFailed")).toBe(false);
  });

  withFake("an open item/tool/call is answered success: false before turn/interrupt", async () => {
    let answer: ((ok: true) => void) | undefined;
    const holding: CodexRequests = () => ({
      request: (r) =>
        r.method === "item/tool/call"
          ? Effect.promise(() => new Promise<true>((res) => (answer = res))).pipe(Effect.as({ method: "item/tool/call" as const, result: { contentItems: [{ type: "inputText" as const, text: "not run: interrupted" }], success: false } }))
          : Effect.succeed(refusal(r)),
      interrupting: async () => answer?.(true),
    });
    const w = await openWatched({ turns: [{ steps: [{ dynamicTool: { tool: "shell", arguments: { command: "sleep 60" } } }, { sleep: 60_000 }] }] }, { requests: holding, interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await until(() => (answer !== undefined ? true : undefined));
    await run(w.provider.interrupt());
    await waitFor(w, typed("turnCompleted"));
    const p = sessions(w.rig.fake.observed)[0]!;
    const a = p.answers!.find((x) => x.method === "item/tool/call")!;
    expect(a.result).toMatchObject({ success: false });
    // Answered before the interrupt withdrew it (a late answer is recorded so).
    expect(a.late).toBeUndefined();
    expect(w.events.find((e) => e.type === "turnCompleted")).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
  });

  withFake("unrequested_interrupt_is_failure: Codex ending the turn interrupted on its own fails it", async () => {
    const w = await openWatched({ turns: [{ steps: [{ emit: [{ method: "turn/completed", params: { threadId: "$threadId", turn: { id: "$turnId", status: "interrupted", items: [], error: null } } }] }, { sleep: 2000 }] }] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("turnFailed"));
    expect(w.events.find((e) => e.type === "turnFailed")).toMatchObject({ error: { code: "PROVIDER_UNAVAILABLE", details: { reason: "interruptedByCodex" } } });
    expect(w.events.some((e) => e.type === "turnCompleted")).toBe(false);
  });
});

describe("the instance", () => {
  withFake("replaced_instance_messages_dropped: a closed instance's later notifications never reach the runtime", async () => {
    const w = await openWatched({ turns: [{ steps: [{ say: "early" }, { sleep: 800, say: "late" }] }] }, { holdStdin: true, closeGraceMs: 3000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("message"));
    await w.close();
    expect(JSON.stringify(w.events)).toContain("early");
    expect(JSON.stringify(w.events)).not.toContain("late");
    // The fake did say it, in the close's grace.
    expect(sent(sessions(w.rig.fake.observed)[0], "turn/start")).toHaveLength(1);
    expect(w.provider.instance).toMatch(/^[0-9A-HJKMNP-TV-Z]{26}$/);
  });

  // Decision 14 as amended (owner, 2026-11-14): native subagents, Codex's own shell and image
  // generation kill the instance; the user's own MCP tool calls and hooks do not.
  const UNEXPECTED: [string, Record<string, unknown>][] = [
    ["collabAgentToolCall", { type: "collabAgentToolCall", id: "k1", agentsStates: {}, receiverThreadIds: [], senderThreadId: "$threadId", status: "inProgress", tool: "spawnAgent" }],
    ["commandExecution", { type: "commandExecution", id: "k2", command: "ls", commandActions: [], cwd: "/w", status: "inProgress", source: "agent" }],
    ["subAgentActivity", { type: "subAgentActivity", id: "k3", agentPath: "a", agentThreadId: "$threadId", kind: "started" }],
    ["imageGeneration", { type: "imageGeneration", id: "k4", fileId: "f", status: "generating" }],
  ];
  for (const [kind, item] of UNEXPECTED) {
    withFake(`unexpected_item_kills_instance: ${kind}`, async () => {
      const w = await openWatched({ turns: [{ steps: [{ emit: [itemNote("started", item)] }, { sleep: 30_000 }, { say: "never" }] }] });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, typed("exited"));
      expect(w.events.find((e) => e.type === "notice" && e.name === "unexpected")).toEqual({ type: "notice", name: "unexpected", details: { harness: "codex", kind } });
      expect(w.events.find((e) => e.type === "turnFailed")).toMatchObject({ error: { code: "PROVIDER_VERSION", details: { missing: "unexpectedItem", item: kind } } });
      expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
      expect(JSON.stringify(w.events)).not.toContain("never");
    });
  }

  withFake("user_mcp_tool_call_is_a_tool_pair and hook_prompt_is_a_notice: never a kill", async () => {
    const mcp = { type: "mcpToolCall", id: "mcp_1", server: "docs", tool: "search", arguments: { q: "x" }, status: "inProgress" };
    const hook = { type: "hookPrompt", id: "hk_1", fragments: [{ hookRunId: "run_1", text: "from the user's hook" }] };
    const w = await openWatched({ turns: [{ steps: [{ emit: [itemNote("started", mcp), itemNote("completed", { ...mcp, status: "completed", result: { content: [] } }), itemNote("completed", hook)] }, { say: "done" }] }] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("turnCompleted"));
    expect(w.kills).toEqual([]);
    expect(w.events.filter((e) => e.type === "toolStarted" || e.type === "toolCompleted")).toEqual([
      { type: "toolStarted", providerId: "mcp_1", tool: "mcp:docs/search", input: { q: "x" } },
      { type: "toolCompleted", providerId: "mcp_1", ok: true, output: { content: [] } },
    ]);
    expect(w.events).toContainEqual({ type: "notice", name: "hook", details: "hookPrompt" });
    expect(w.events.at(-1)).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
  });

  withFake("spawn_only_through_sandbox: the gate passes; the bundled directory alone is read; no sandbox, no process", async () => {
    const { checked, findings } = (await import(new URL("../../../scripts/check-agent-spawn.mjs", import.meta.url).href)) as { checked: (p: string) => boolean; findings: (p: string, text: string) => string[] };
    for (const f of ["adapter.ts", "session.ts", "map.ts", "handshake.ts", "server-requests.ts", "home.ts"]) {
      const path = `apps/finisherd/src/agent/codex/${f}`;
      expect(checked(path)).toBe(true);
      expect(findings(path, readFileSync(fileURLToPath(new URL(`../src/agent/codex/${f}`, import.meta.url)), "utf8"))).toEqual([]);
    }
    const w = await openWatched({});
    expect(w.spawns).toHaveLength(1);
    expect(w.spawns[0]!.argv[0]).toBe(w.rig.fake.bin);
    expect(w.spawns[0]!.argv.slice(1, 4)).toEqual(["app-server", "--listen", "stdio://"]);
    expect(w.spawns[0]!.opts).toMatchObject({ cwd: w.rig.box.workspace, extraRead: [w.rig.fake.dir], env: { NO_COLOR: "1" } });
    const adapter = CodexAdapter({ sandbox: w.rig.sandboxDeps, sessions: { get: () => w.rig.session }, models: new CodexModelCache(tmp), detect: () => Effect.die("never") });
    const spec = { sessionId: SESSION_ID, projectId: "p", model: MODEL, role: "editor", mode: "draft", system: "", cwd: tmp, env: {}, providerRef: null } as SessionSpec;
    expect(JSON.stringify(await Effect.runPromiseExit(Effect.scoped(adapter.open(spec))))).toMatch(/SANDBOX_UNAVAILABLE/);
  });

  withFake("the thread is the provider reference as soon as the open returns, before any turn", async () => {
    const w = await openWatched({});
    const p = sessions(w.rig.fake.observed)[0]!;
    expect(sent(p, "turn/start")).toEqual([]);
    const started = (p.answers ?? []).find((a) => a.method === "thread/start")?.result as { thread: { id: string } } | undefined;
    const ref = w.provider.ref();
    expect(ref).toMatchObject({ kind: "codex" });
    if (started !== undefined) expect(ref!.id).toBe(started.thread.id);
    expect(sent(p, "thread/start")).toHaveLength(1);
  });

  withFake("idle_close_then_lazy_resume: one instance; the next turn's process resumes the same thread", async () => {
    // A role without `shell`: the pin records no `resumeRestoresDynamicTools` (Decision 4).
    const w = await openWatched({ turns: [{ steps: [{ say: "one" }] }, { steps: [{ say: "two" }] }] }, { tools: ["Edit"], idleCloseMs: 300 });
    const thread = w.provider.ref()!.id;
    await run(w.provider.startTurn({ runId: "r1", text: "first" }));
    await until(() => (w.spawns[0]?.exitedAt !== undefined ? true : undefined));
    await run(w.provider.startTurn({ runId: "r2", text: "second" }));
    await until(() => (w.events.filter((e) => e.type === "turnCompleted").length === 2 ? true : undefined));
    expect(w.spawns).toHaveLength(2);
    const procs = sessions(w.rig.fake.observed);
    expect(sent(procs[1], "thread/start")).toEqual([]);
    expect(sent(procs[1], "thread/resume").map((r) => r.params?.threadId)).toEqual([thread]);
    expect(w.provider.ref()).toEqual({ kind: "codex", id: thread });
    expect(JSON.stringify(w.events)).toContain("two");
    expect(w.events.some((e) => e.type === "exited")).toBe(false);
  });
});

describe("resume (Decision 4)", () => {
  withFake("resume_refused_for_shell_role_without_pin_fact: nothing starts", async () => {
    const failed = await openWatched({}, { tools: ["Bash", "Edit"], thread: "01a1d879-9522-7233-8cfb-c561a1b84de0", mayFail: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "resumeDynamicTools" } });
    expect(failed.spawns).toEqual([]);
  });

  withFake("shell_free_role_resumes_without_pin_fact: thread/resume of the session's thread, then a turn", async () => {
    const first = await openWatched({}, { tools: ["Edit"] });
    const thread = first.provider.ref()!.id;
    await first.close();
    const w = await openWatched({ turns: [{ steps: [{ say: "resumed" }] }] }, { rig: first.rig, tools: ["Edit"], thread });
    await run(w.provider.startTurn({ runId: "r1", text: "go on" }));
    await waitFor(w, typed("turnCompleted"));
    const procs = sessions(first.rig.fake.observed);
    expect(sent(procs.at(-1), "thread/resume").map((r) => r.params?.threadId)).toEqual([thread]);
    expect(sent(procs.at(-1), "thread/resume")[0]!.params).not.toHaveProperty("dynamicTools");
    expect(JSON.stringify(w.events)).toContain("resumed");
  });

  withFake("a resume of a thread the home has no rollout of is a lost transcript", async () => {
    const failed = await openWatched({}, { tools: ["Edit"], thread: "01a1d879-9522-7233-8cfb-c561a1b84de0", mayFail: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_EXITED", details: { reason: "transcriptLost" } });
  });
});

describe("detection problems refuse the instance (7E-1 follow-up)", () => {
  withFake("any detection problem refuses the open; nothing starts", async () => {
    for (const problem of [finError("PROVIDER_ACCOUNT_CHANGED", "no label", { harness: "codex", reason: "noAccountLabel" }), finError("PROVIDER_AUTH", "bedrock", { harness: "codex", reason: "unsupportedAccount" }), finError("INTERNAL", "state unreadable", {})]) {
      const failed = await openWatched({}, { detection: { problem }, mayFail: true });
      expect(failed.failure?.code, problem.code).toBe(problem.code);
      expect(failed.spawns).toEqual([]);
      rmSync(join(tmp, "data"), { recursive: true, force: true });
      rmSync(join(tmp, "P"), { recursive: true, force: true });
    }
  });

  test("detectionRefusal: a problem for every instance, signed out as PROVIDER_AUTH, a waiting change for new sessions only", () => {
    const base: CodexDetection = { path: "/x", version: PIN, pinned: PIN, signedIn: true };
    const problem = finError("PROVIDER_VERSION", "other", { harness: "codex" });
    expect(detectionRefusal({ ...base, problem }, tmp, true)).toBe(problem);
    expect(detectionRefusal({ ...base, problem }, tmp, false)).toBe(problem);
    expect(detectionRefusal({ ...base, signedIn: false }, tmp, false)).toMatchObject({ code: "PROVIDER_AUTH", fix: "finisherd provider signin codex" });
    expect(detectionRefusal({ ...base, signedIn: null }, tmp, true)).toMatchObject({ code: "PROVIDER_AUTH" });
    expect(detectionRefusal(base, tmp, true)).toBeNull();
  });
});
