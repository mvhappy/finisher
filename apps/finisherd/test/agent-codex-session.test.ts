// Codex sessions (plan 7E Task 10; Decisions 4, 12–14, 16, 17; Review Focus 3, 5; the auto-modes
// plan §3.4): the real runtime, store and `control.db` over `fake-codex` started through the
// session sandbox, in `direct` mode and, where Landlock enforces it, in `launcher` mode.
// Adapter-level cases (the interrupt's order, a replaced instance, the spawn's options, resume
// and idle close) wrap the sandbox's `spawn` to see every signal, stdin's end and the options.
// Codex runs on the user's own home (Task 9R) and, by default, in auto mode (owner D2b); the
// backstop, the guardian and manual mode's requests are in `agent-codex-auto.test.ts`.
import { existsSync, readFileSync, realpathSync, mkdtempSync, rmSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { sandboxStatus } from "@finisher/fin-node";
import type { ProviderEvent } from "@finisher/contracts";
import { type Cause, Effect, Queue, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import { CodexAdapter, detectionRefusal } from "../src/agent/codex/adapter.ts";
import { type CodexDetection, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { CodexModelCache } from "../src/agent/codex/models.ts";
import type { CodexRequestPort } from "../src/agent/codex/permissions.ts";
import type { InstanceFacts } from "../src/agent/codex/probe-check.ts";
import { probeCodex } from "../src/agent/codex/probe.ts";
import type { CodexRpc, ServerNotification, ServerRequest, ServerRequestPort } from "../src/agent/codex/rpc.ts";
import { CATCH_UP_MS, CodexInstance } from "../src/agent/codex/session.ts";
import type { SandboxedChild, SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { finError } from "../src/errors.ts";
import type { CodexLaunchGuard } from "../src/agent/codex/host.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import {
  type Ctx,
  codexServer as serverFor,
  content,
  enforced,
  errors,
  itemNote,
  kinds,
  MODEL,
  nodesOf,
  notices,
  openWatched as watchedFor,
  PIN,
  type Running,
  runEffect as run,
  SESSION_ID,
  sent,
  sessions,
  settle,
  start,
  texts,
  typed,
  until,
  waitFor,
  type Watched,
  type WatchOptions,
  withAgent,
} from "./support/codex-session.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";
import { FRAMES_CLI_NOTE } from "../src/agent/cli/frames.ts";
import { ok } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE_CODEX) && !REQUIRE));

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

const ctx: Ctx = { tmp: "", server: undefined, restore: undefined, cleanups: [] };
beforeEach(() => {
  ctx.tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-session-")));
});
afterEach(async () => {
  for (const c of ctx.cleanups.splice(0).reverse()) await c();
  await ctx.server?.stop();
  ctx.server = undefined;
  if (ctx.restore !== undefined) setSandboxStatusSource(ctx.restore);
  ctx.restore = undefined;
  invalidateCodexDetection();
  if (saved.bin === undefined) delete process.env.FIN_CODEX_BIN;
  else process.env.FIN_CODEX_BIN = saved.bin;
  rmSync(ctx.tmp, { recursive: true, force: true });
});

const codexServer = (script: Record<string, unknown>, o?: Parameters<typeof serverFor>[2]): Promise<Running> => serverFor(ctx, script, o);
function openWatched(script: Record<string, unknown>, opts: WatchOptions & { mayFail: true }): Promise<{ failure?: { code: string; details: Record<string, unknown> }; spawns: Watched["spawns"] }>;
function openWatched(script: Record<string, unknown>, opts?: WatchOptions): Promise<Watched>;
function openWatched(script: Record<string, unknown>, opts: WatchOptions = {}): Promise<unknown> {
  return opts.mayFail === true ? watchedFor(ctx, script, { ...opts, mayFail: true }) : watchedFor(ctx, script, opts);
}
const nodes = (id: string) => nodesOf(ctx, id);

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
    expect(kinds(content(ns))).toEqual(["userMessage", "reasoning", "assistantMessage", "toolCall", "approval", "toolResult", "assistantMessage", "usage"]);
    expect(content(ns)[1]!.payload).toEqual({ summary: "Look first." });
    expect(content(ns)[2]!.payload).toEqual({ role: "assistant", blocks: [{ type: "text", text: "Hello" }] });
    // A patch is a tool pair; in auto mode one in the workspace runs with no request (Codex's
    // sandbox permits it), recorded as the CLI's own decision (AM-3) before its result.
    expect(content(ns)[3]!.payload).toEqual({ v: 2, kind: "edit", commands: [], raw: { tool: "apply_patch", input: { changes: CHANGE } } });
    // Where the probe found Codex's own sandbox unusable (AM-8's fallback: `untrusted`, as under
    // the launcher here), the patch asked and the guardian allowed it.
    const reviewer = notices(ns, "codexSandbox").length > 0 ? "guardian" : "harness";
    expect(content(ns)[4]!.payload).toMatchObject({ kind: "harness", providerId: "fc_1", callId: content(ns)[3]!.callId, decision: "allow", by: "harness", reviewer });
    expect(content(ns)[5]).toMatchObject({ callId: content(ns)[3]!.callId, payload: { ok: true, output: { status: "completed" } } });
    expect(content(ns)[7]!.payload).toMatchObject({ input: 800, cacheRead: 400, output: 80, reasoning: 16 });
    // permission_mode_notice_per_instance (AM-1): the mode the instance ran in.
    expect(notices(ns, "permissionMode")).toEqual([{ harness: "codex", mode: "auto" }]);
    expect(ctx.server!.core.store.run(content(ns)[0]!.runId!)).toMatchObject({ status: "completed" });
    // deltas_streamed_not_stored: the partial texts are in no node.
    expect(JSON.stringify(ns)).not.toMatch(/"Hel"|"lo"|pondering-delta/);
    // Under the launcher the fake cannot write beside its binary (the bundled directory is read
    // only): what it received is checked in direct mode.
    if (status !== undefined) return;
    const procs = sessions(r.fake.observed);
    expect(procs).toHaveLength(1);
    expect(sent(procs[0], "turn/start").map(texts)).toEqual([[expect.any(String), "go"]]);
    expect(procs[0]!.answers?.find((a) => a.method === "item/fileChange/requestApproval")).toBeUndefined();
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
    expect(JSON.parse(ctx.server!.core.store.providerRef(s.id)!)).toEqual({ kind: "codex", id: threadId });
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
    expect(ctx.server!.core.store.run(ns[0]!.runId!)).toMatchObject({ status: "completed" });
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

describe("the launch runs what detection probed (#874, review of 014e68664)", () => {
  withFake("a_changed_binary_is_refused_before_any_spawn: the identity detection probed is checked at the launch", async () => {
    const changed = await openWatched({}, { detection: { identity: { dev: 0, ino: 0, size: 0, mtimeMs: 0, ctimeMs: 0 } }, mayFail: true });
    expect(changed.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
    expect(changed.spawns).toEqual([]);
  });

  withFake("a_changed_or_unchecked_code_mode_host_is_refused_before_any_spawn (#831)", async () => {
    // Codex starts its host itself: the launch checks it is still the file detection trusted.
    const swapped = await openWatched({}, { detection: { host: { path: "/h/codex-code-mode-host", real: "/h/codex-code-mode-host", identity: { dev: 0, ino: 0, size: 0, mtimeMs: 0, ctimeMs: 0 }, trusted: false, codex: "/h/codex" } }, mayFail: true });
    expect(swapped.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
    expect(swapped.spawns).toEqual([]);
    const none = await openWatched({}, { detection: { host: undefined } as never, mayFail: true });
    expect(none.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
    expect(none.spawns).toEqual([]);
  });

  withFake("the_probe_gets_the_launch_guard: the last checks before its exec, no host grant (#831)", async () => {
    const guards: (CodexLaunchGuard | undefined)[] = [];
    const probe = (_b: string, _m: string, _v?: string, guard?: CodexLaunchGuard) => (guards.push(guard), Effect.fail(finError("INTERNAL", "stop here", {})));
    let bin = "";
    const r = await openWatched({}, { deps: { probe }, mayFail: true, onRig: (rig) => void (bin = rig.fake.bin) });
    expect(r.spawns).toEqual([]);
    expect(guards).toHaveLength(1);
    // The probe never starts the host: no grant of it, only the last checks (with its throwaway home).
    expect(bin).not.toBe("");
    expect(guards[0]?.extraRead).toEqual([]);
    expect(() => guards[0]?.beforeExec({ CODEX_HOME: dirname(realpathSync(bin)) })).not.toThrow();
  });

  withFake("an_absent_identity_is_refused (review of e1c555581): never a pass", async () => {
    const absent = await openWatched({}, { detection: { identity: undefined } as never, mayFail: true });
    expect(absent.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
    expect(absent.spawns).toEqual([]);
  });

  withFake("a_swap_after_the_probe_is_refused_before_the_spawn (review of e1c555581)", async () => {
    // The probe passes, then the file changes (its mtime): the check just before the spawn refuses it.
    const probe = (binary: string, mode: "auto" | "manual", version?: string) =>
      Effect.sync(() => utimesSync(binary, new Date(), new Date(Date.now() + 60_000))).pipe(
        Effect.flatMap(() => probeCodex({ sandbox: probeSandbox!, binary, os: process.platform, mode, ...(version === undefined ? {} : { version }) })),
      );
    let probeSandbox: SessionSandboxDeps | undefined;
    const swapped = await openWatched({}, { mayFail: true, deps: { probe: (b, m, v) => Effect.suspend(() => probe(b, m, v)) }, onRig: (rig) => (probeSandbox = rig.sandboxDeps) });
    expect(swapped.failure).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
    expect(swapped.spawns).toEqual([]);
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

describe("the model (#834)", () => {
  withFake("unnamed_model_on_fresh_server: no model named starts on model/list's isDefault, after one probe", async () => {
    const r = await codexServer({ turns: [{ steps: [{ say: "Done." }] }] });
    expect(existsSync(join(r.serverData, "agents", "codex-probe.json"))).toBe(false);
    const started = ok<{ sessionInfo: { id: string; model: string } }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", prompt: "go" })).sessionInfo;
    // The fake's bundled catalogue flags `gpt-6.1-sol` (MODEL) `isDefault`.
    expect(started.model).toBe(MODEL);
    expect((await settle(r, started.id)).status, JSON.stringify(errors(nodes(started.id)))).toBe("idle");
    expect(sessions(r.fake.observed).flatMap((p) => sent(p, "thread/start").map((x) => x.params?.model))).toEqual([MODEL]);
    // Planning's probe is the session's: the open found it cached.
    const all = JSON.parse(readFileSync(r.fake.observed, "utf8")) as { clientInfo?: { version: string } }[];
    expect(all.filter((p) => p.clientInfo?.version === "probe")).toHaveLength(1);
  });
});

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

  withFake("an open approval request is declined before turn/interrupt (manual mode)", async () => {
    const w = await openWatched({ turns: [{ steps: [{ command: { command: "touch x", needs: "write" } }, { sleep: 60_000 }] }] }, { guardian: false, interruptWaitMs: 5000 });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("request"));
    await run(w.provider.interrupt());
    await waitFor(w, typed("turnCompleted"));
    const p = sessions(w.rig.fake.observed)[0]!;
    const a = p.answers!.find((x) => x.method === "item/commandExecution/requestApproval")!;
    expect(a.result).toEqual({ decision: "decline" });
    expect(a.late).toBeUndefined();
    expect(w.events.find((e) => e.type === "turnCompleted")).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(w.kills).toEqual([]);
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
  test("request_catch_up_timeout_is_notice: a request whose earlier notification is never handled is served after catchUpMs, with notice {requestCatchUpTimeout}", async () => {
    // A stub rpc and child (no process): `observe` counts a notification as read, the stream never
    // delivers it, so the request's catch-up cannot complete (#480).
    expect(CATCH_UP_MS).toBe(30_000);
    const notes = Effect.runSync(Queue.unbounded<ServerNotification, Cause.Done>());
    let observer: ((n: ServerNotification) => void) | undefined;
    let served: ServerRequestPort | undefined;
    const rpc = { notifications: Stream.fromQueue(notes), observe: (f: (n: ServerNotification) => void) => void (observer = f), serve: (p: ServerRequestPort) => void (served = p), end: () => 0 } as unknown as CodexRpc;
    const child = { pid: 1, stdin: { write: () => true, end: () => 0, on: () => 0 }, stdout: { on: () => 0 }, stderr: { on: () => 0 }, exited: new Promise(() => 0), kill: () => 0 } as unknown as SandboxedChild;
    const events: ProviderEvent[] = [];
    const asked: string[] = [];
    const port = { request: (r: ServerRequest) => Effect.sync(() => (asked.push(r.method), { error: { code: -32601, message: "stub" } })), respond: () => null, interrupting: async () => {}, closed: () => {} } as unknown as CodexRequestPort;
    const i = CodexInstance.start({ instance: "01I0000000000000000000000C", sink: { offer: (e) => void events.push(e), end: () => {} }, child, rpc, check: () => null, requests: () => port, mode: "manual", tools: { commands: true, patches: true, webSearch: false }, catchUpMs: 50, ref: () => null });
    expect(i.verify({} as InstanceFacts, "thread-1", { roots: [], real: new Map() })).toBeNull();
    const request = { method: "item/commandExecution/requestApproval", id: 7, params: {} } as unknown as ServerRequest;
    // Caught up (nothing read before it): served at once, no notice.
    await Effect.runPromise(served!.request(request));
    expect(events.filter((e) => e.type === "notice")).toEqual([]);
    // One notification read but never handled: the request waits catchUpMs, then is served with the notice.
    observer!({ method: "item/started" } as unknown as ServerNotification);
    const at = Date.now();
    await Effect.runPromise(served!.request(request));
    expect(Date.now() - at).toBeGreaterThanOrEqual(40);
    expect(events.filter((e) => e.type === "notice")).toEqual([{ type: "notice", name: "requestCatchUpTimeout", details: { harness: "codex", method: "item/commandExecution/requestApproval" } }]);
    expect(asked).toEqual(["item/commandExecution/requestApproval", "item/commandExecution/requestApproval"]);
    Queue.endUnsafe(notes);
  });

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

  // Decision 14 as amended (owner, 2026-11-14; D2b): native subagents, a user-shell command and
  // image generation kill the instance; Codex's own commands, the user's own MCP tool calls and
  // hooks do not.
  const UNEXPECTED: [string, Record<string, unknown>][] = [
    ["collabAgentToolCall", { type: "collabAgentToolCall", id: "k1", agentsStates: {}, receiverThreadIds: [], senderThreadId: "$threadId", status: "inProgress", tool: "spawnAgent" }],
    ["commandExecution", { type: "commandExecution", id: "k2", command: "ls", commandActions: [], cwd: "/w", status: "inProgress", source: "userShell" }],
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

  withFake("spawn_only_through_sandbox: the gate passes; the user's Codex alone is read; no sandbox, no process", async () => {
    const { checked, findings } = (await import(new URL("../../../scripts/check-agent-spawn.mjs", import.meta.url).href)) as { checked: (p: string) => boolean; findings: (p: string, text: string) => string[] };
    for (const f of ["adapter.ts", "session.ts", "map.ts", "handshake.ts", "permissions.ts", "backstop.ts"]) {
      const path = `apps/finisherd/src/agent/codex/${f}`;
      expect(checked(path)).toBe(true);
      expect(findings(path, readFileSync(fileURLToPath(new URL(`../src/agent/codex/${f}`, import.meta.url)), "utf8"))).toEqual([]);
    }
    const w = await openWatched({});
    expect(w.spawns).toHaveLength(1);
    expect(w.spawns[0]!.argv[0]).toBe(w.rig.fake.bin);
    expect(w.spawns[0]!.argv.slice(1, 4)).toEqual(["app-server", "--listen", "stdio://"]);
    // The app server alone runs on the user's own home (9R).
    // Its read grants: the install (a plain folder, not npm's layout) and the code-mode host Codex starts (#831).
    const host = join(dirname(realpathSync(w.rig.fake.bin)), WIN ? "codex-code-mode-host.exe" : "codex-code-mode-host");
    expect(w.spawns[0]!.opts).toMatchObject({ cwd: w.rig.box.workspace, extraRead: [w.rig.fake.bin, host], env: { NO_COLOR: "1", CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED: "1" }, cliHome: true, codexHome: "chosen", beforeExec: expect.any(Function) });
    const adapter = CodexAdapter({ sandbox: w.rig.sandboxDeps, sessions: { get: () => w.rig.session }, models: new CodexModelCache(ctx.tmp), detect: () => Effect.die("never") });
    const spec = { sessionId: SESSION_ID, projectId: "p", model: MODEL, role: "editor", mode: "draft", system: "", cwd: ctx.tmp, env: {}, providerRef: null } as SessionSpec;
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
    const w = await openWatched({ turns: [{ steps: [{ say: "one" }] }, { steps: [{ say: "two" }] }] }, { idleCloseMs: 300 });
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
  for (const guardian of [true, false]) {
    withFake(`resume_params_per_mode (${guardian ? "auto" : "manual"}): thread/resume of the session's thread with the mode's three, then a turn`, async () => {
      const first = await openWatched({}, { guardian });
      const thread = first.provider.ref()!.id;
      await first.close();
      const w = await openWatched({ turns: [{ steps: [{ say: "resumed" }] }] }, { rig: first.rig, guardian, thread });
      await run(w.provider.startTurn({ runId: "r1", text: "go on" }));
      await waitFor(w, typed("turnCompleted"));
      const procs = sessions(first.rig.fake.observed);
      const params = sent(procs.at(-1), "thread/resume")[0]!.params!;
      expect(params).toMatchObject({ threadId: thread, approvalsReviewer: guardian ? "auto_review" : "user", sandbox: guardian ? "workspace-write" : "read-only", approvalPolicy: guardian ? "on-request" : "untrusted" });
      expect(params).not.toHaveProperty("dynamicTools");
      expect(JSON.stringify(w.events)).toContain("resumed");
    });
  }

  withFake("frames_withheld_per_process (#365): view_image disabled, the note in the developer instructions, the notice", async () => {
    for (const withheld of [true, false]) {
      const w = await openWatched({ turns: [{ steps: [{ say: "ok" }] }] }, { deps: { frames: () => (withheld ? { send: false, reason: "invalid" } : { send: true }) } });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, typed("turnCompleted"));
      const p = sessions(w.rig.fake.observed).at(-1);
      const dev = (sent(p, "thread/start")[0]!.params as { developerInstructions: string }).developerInstructions;
      expect(dev.endsWith(`\n\n${FRAMES_CLI_NOTE}`)).toBe(withheld);
      expect(w.events.flatMap((e) => (e.type === "notice" && e.name === "framesWithheld" ? [e.details] : []))).toEqual(withheld ? [{ harness: "codex", reason: "invalid" }] : []);
      // The pin's `view_image` is off for every session (O9), and the instance check read it back off.
      expect(w.spawns.at(-1)!.argv.join(" ")).toContain("--disable view_image");
      await w.close();
    }
  });

  withFake("a resume of a thread the home has no rollout of is a lost transcript", async () => {
    const failed = await openWatched({}, { thread: "01a1d879-9522-7233-8cfb-c561a1b84de0", mayFail: true });
    expect(failed.failure).toMatchObject({ code: "PROVIDER_EXITED", details: { reason: "transcriptLost" } });
  });
});

describe("detection problems refuse the instance (7E-1 follow-up)", () => {
  withFake("any detection problem refuses the open; nothing starts", async () => {
    for (const problem of [finError("PROVIDER_ACCOUNT_CHANGED", "no label", { harness: "codex", reason: "noAccountLabel" }), finError("PROVIDER_AUTH", "bedrock", { harness: "codex", reason: "unsupportedAccount" }), finError("INTERNAL", "state unreadable", {})]) {
      const failed = await openWatched({}, { detection: { problem }, mayFail: true });
      expect(failed.failure?.code, problem.code).toBe(problem.code);
      expect(failed.spawns).toEqual([]);
      rmSync(join(ctx.tmp, "data"), { recursive: true, force: true });
      rmSync(join(ctx.tmp, "P"), { recursive: true, force: true });
    }
  });

  test("detectionRefusal: a problem for every instance, signed out as PROVIDER_AUTH, a waiting change for new sessions only", () => {
    const base: CodexDetection = { path: "/x", version: PIN, pinned: PIN, signedIn: true };
    const problem = finError("PROVIDER_VERSION", "other", { harness: "codex" });
    expect(detectionRefusal({ ...base, problem }, ctx.tmp, true)).toBe(problem);
    expect(detectionRefusal({ ...base, problem }, ctx.tmp, false)).toBe(problem);
    expect(detectionRefusal({ ...base, signedIn: false }, ctx.tmp, false)).toMatchObject({ code: "PROVIDER_AUTH", fix: "finisherd provider signin codex" });
    expect(detectionRefusal({ ...base, signedIn: null }, ctx.tmp, true)).toMatchObject({ code: "PROVIDER_AUTH" });
    expect(detectionRefusal(base, ctx.tmp, true)).toBeNull();
  });
});
