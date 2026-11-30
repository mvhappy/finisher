// Codex sessions in both modes (plan 7E Task 10 as re-planned by the auto-modes plan §3.4, §3.6;
// AM-1, AM-3, AM-4, AM-8, Q4(a); owner D2b): Codex's own commands, the guardian's reviews as
// approval nodes, the stray-call backstop, manual mode's requests answered through the runtime's
// cards, and each instance's start notices. Through `fake-codex` over the real runtime and store
// (`codexServer`) or the adapter over a watched sandbox (`openWatched`).
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ProviderEvent } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { procIsOurs } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";
import { setSandboxStatusSource } from "../src/sandbox/status.ts";
import { approvals, type Ctx, codexServer, content, enforced, errors, itemNote, kinds, nodesOf, notices, openWatched, runEffect as run, settle, start, typed, until, waitFor, withAgent } from "./support/codex-session.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";
import { sandboxStatus } from "@finisher/fin-node";
import { confirmed, ok } from "./support/ndjson-client.ts";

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
  ctx.tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-auto-")));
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

const nodes = (id: string) => nodesOf(ctx, id);
const turn = (...steps: Record<string, unknown>[]) => ({ turns: [{ steps }] });
const store = () => ctx.server!.core.store;
const stray = (w: { events: ProviderEvent[] }) => w.events.find((e) => e.type === "notice" && e.name === "unapprovedTool");

describe("Codex's own commands (owner D2b)", () => {
  withFake("command_item_is_a_tool_pair: a command the sandbox permits runs unasked in auto mode, recorded by harness", async () => {
    const r = await codexServer(ctx, turn({ command: { command: "echo hi", run: true, itemId: "c1" } }, { say: "done" }));
    const s = await start(r);
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const ns = content(nodes(s.id));
    expect(kinds(ns)).toEqual(["userMessage", "toolCall", "approval", "toolResult", "assistantMessage"]);
    expect(ns[1]!.payload).toMatchObject({ v: 2, kind: "shell", commands: [], raw: { tool: "shell", input: { command: "echo hi" } } });
    expect(ns[2]!.payload).toMatchObject({ kind: "harness", providerId: "c1", decision: "allow", by: "harness", reviewer: "harness" });
    expect(ns[3]!.payload).toMatchObject({ ok: true, output: { status: "completed", exitCode: 0, output: "hi\n" } });
    // command_output_streamed_not_stored: the delta is in no node but the result.
    expect(nodes(s.id).filter((n) => JSON.stringify(n.payload).includes("hi\\n")).map((n) => n.kind)).toEqual(["toolResult"]);
  });

  withFake("guardian_review_becomes_approval_node: by harness, reviewer guardian, its risk; a denied command does not run", async () => {
    const r = await codexServer(ctx, turn({ command: { command: "touch /etc/x", needs: "outsideWrite", itemId: "c2" } }, { command: { command: "curl example.com", needs: "network", itemId: "c3", guardian: "denied" } }, { say: "done" }));
    const s = await start(r);
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const ns = nodes(s.id);
    const calls = ns.filter((n) => n.kind === "toolCall");
    expect(approvals(ns)).toEqual([
      expect.objectContaining({ kind: "harness", providerId: "c2", callId: calls[0]!.callId, decision: "allow", by: "harness", reviewer: "guardian", risk: "low", reason: "within the task" }),
      expect.objectContaining({ kind: "harness", providerId: "c3", callId: calls[1]!.callId, decision: "deny", by: "harness", reviewer: "guardian", risk: "high", reason: "outside the task" }),
    ]);
    expect(ns.filter((n) => n.kind === "toolResult").map((n) => (n.payload as { ok: boolean }).ok)).toEqual([true, false]);
    // Recorded, never asked: no card was opened.
    expect(store().approvals(s.id)).toEqual([]);
  });
});

describe("manual mode: every command and patch asks a person (§3.6)", () => {
  withFake("an allowed command runs; a denied one does not; both are cards with by: user", async () => {
    const r = await codexServer(ctx, turn({ command: { command: "echo yes", run: true, itemId: "c4" } }, { command: { command: "echo no", run: true, itemId: "c5" } }, { say: "done" }), { guardian: false });
    const s = await start(r);
    const first = await until(() => store().approvals(s.id).find((a) => a.status === "open"));
    expect(first.subject).toMatchObject({ command: "tool:shell", args: { command: "echo yes" } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: first.id, decision: "allow" }));
    const second = await until(() => store().approvals(s.id).find((a) => a.status === "open" && a.id !== first.id));
    ok(await confirmed(r.owner, "agent.approval.answer", { id: second.id, decision: "deny" }));
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const ns = nodes(s.id);
    expect(ns.filter((n) => n.kind === "toolResult").map((n) => (n.payload as { ok: boolean; output: { status: string } }).output.status)).toEqual(["completed", "declined"]);
    expect(approvals(ns).filter((p) => p.decision !== undefined)).toEqual([expect.objectContaining({ tool: "shell", decision: "allow", by: "user" }), expect.objectContaining({ tool: "shell", decision: "deny", by: "user" })]);
    expect(notices(ns, "permissionMode")).toEqual([{ harness: "codex", mode: "manual" }]);
    expect(stray({ events: [] })).toBeUndefined();
  });

  withFake("a patch is an apply_patch card with every path (#175); allowed, it is written", async () => {
    const changes = [{ path: "notes.txt", kind: { type: "add" }, diff: "written\n" }];
    const r = await codexServer(ctx, turn({ patch: { changes, itemId: "fc1" } }, { say: "done" }), { guardian: false });
    const s = await start(r);
    const card = await until(() => store().approvals(s.id).find((a) => a.status === "open"));
    expect(card.subject).toMatchObject({ command: `tool:apply_patch(${join(ctx.tmp, "P", "workspace", s.id, "notes.txt")})`, args: { changes } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    expect(nodes(s.id).find((n) => n.kind === "toolResult")?.payload).toMatchObject({ ok: true });
    expect(readFileSync(join(ctx.tmp, "P", "workspace", s.id, "notes.txt"), "utf8")).toBe("written\n");
  });

  withFake("file_change_without_answered_approval_kills_instance (manual): notice, turn failed, nothing after", async () => {
    const fc = { type: "fileChange", id: "fc2", status: "inProgress", changes: [{ path: "x.txt", kind: { type: "add" }, diff: "" }] };
    const w = await openWatched(ctx, turn({ emit: [itemNote("started", fc), itemNote("completed", { ...fc, status: "completed" })] }, { sleep: 30_000 }, { say: "never" }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toEqual({ type: "notice", name: "unapprovedTool", details: { harness: "codex", tool: "apply_patch", itemId: "fc2", why: "unapproved" } });
    expect(w.events.find((e) => e.type === "turnFailed")).toMatchObject({ error: { code: "PROVIDER_PROTOCOL", details: { reason: "unapprovedTool", tool: "apply_patch" } } });
    expect(w.events.some((e) => e.type === "toolCompleted")).toBe(false);
    expect(w.kills.map((k) => k.signal)).toEqual(["SIGKILL"]);
  });

  withFake("non_safe_command_without_request_in_manual_kills", async () => {
    const c = { type: "commandExecution", id: "c6", command: "rm -rf build", commandActions: [], cwd: "/w", status: "inProgress", source: "agent" };
    const w = await openWatched(ctx, turn({ emit: [itemNote("started", c), itemNote("completed", { ...c, status: "completed", exitCode: 0 })] }, { sleep: 30_000 }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toMatchObject({ details: { tool: "shell", itemId: "c6", why: "unapproved" } });
  });

  withFake("known_safe_command_in_manual_is_recorded: a harness approval, no kill (a list as a later pin would bring)", async () => {
    const c = { type: "commandExecution", id: "c7", command: "ls -la", commandActions: [], cwd: "/w", status: "inProgress", source: "agent" };
    const w = await openWatched(ctx, turn({ emit: [itemNote("started", c), itemNote("completed", { ...c, status: "completed", exitCode: 0 })] }, { say: "done" }), { guardian: false, deps: { knownSafe: (argv) => argv[0] === "ls" } });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("turnCompleted"));
    expect(w.kills).toEqual([]);
    const at = (t: string) => w.events.findIndex((e) => e.type === t);
    expect(w.events[at("harnessDecision")]).toEqual({ type: "harnessDecision", providerId: "c7", decision: "allow", by: "harness" });
    expect(at("harnessDecision")).toBeLessThan(at("toolCompleted"));
  });

  withFake("item_completed_after_finisher_declined_kills: Finisher declined, Codex ran it anyway", async () => {
    const c = { type: "commandExecution", id: "c8", command: "touch x", commandActions: [], cwd: "/w", status: "completed", source: "agent", exitCode: 0 };
    const w = await openWatched(ctx, turn({ command: { command: "touch x", itemId: "c8" } }, { emit: [itemNote("completed", c)] }, { sleep: 30_000 }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("request"));
    const req = w.events.find((e): e is Extract<ProviderEvent, { type: "request" }> => e.type === "request")!;
    await run(w.provider.respond(req.id, { kind: "approval", allow: false }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toMatchObject({ details: { tool: "shell", itemId: "c8", why: "notAllowed" } });
  });
});

describe("what a request names reaches the card and the backstop (review of 7E Task 10)", () => {
  const add = (path: string) => ({ path, kind: { type: "add" }, diff: `${path}\n` });
  const requestOf = (w: { events: ProviderEvent[] }, n = 0) => w.events.filter((e): e is Extract<ProviderEvent, { type: "request" }> => e.type === "request")[n]!;

  withFake("a patch grown by patchUpdated before its request is judged by every path; Codex's reason is on the card", async () => {
    const r = await codexServer(ctx, turn({ patch: { changes: [add("a.txt")], itemId: "fc10", reason: "writes two files", updates: [[add("a.txt"), add("b.txt")]] } }, { say: "done" }), { guardian: false });
    const s = await start(r);
    const card = await until(() => store().approvals(s.id).find((a) => a.status === "open"));
    expect(card.subject).toMatchObject({ args: { changes: [add("a.txt"), add("b.txt")] }, escalation: { type: "codexReason", reason: "writes two files" } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "deny" }));
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
  });

  withFake("a command's reason is on its card", async () => {
    const r = await codexServer(ctx, turn({ command: { command: "echo hi", itemId: "c10", reason: "run it unsandboxed?" } }, { say: "done" }), { guardian: false });
    const s = await start(r);
    const card = await until(() => store().approvals(s.id).find((a) => a.status === "open"));
    expect(card.subject).toMatchObject({ args: { command: "echo hi" }, escalation: { type: "codexReason", reason: "run it unsandboxed?" } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "deny" }));
    expect((await settle(r, s.id)).status).toBe("idle");
  });

  withFake("a path patchUpdated adds after Finisher allowed the patch kills the instance (fail closed)", async () => {
    const w = await openWatched(ctx, turn({ patch: { changes: [add("a.txt")], itemId: "fc11", updatesAfterAnswer: [[add("../escape.txt")]] } }, { sleep: 30_000 }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("request"));
    await run(w.provider.respond(requestOf(w).id, { kind: "approval", allow: true }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toMatchObject({ details: { tool: "apply_patch", itemId: "fc11", why: "patchChanged" } });
    expect(w.events.some((e) => e.type === "toolCompleted")).toBe(false);
  });

  withFake("an allowed start, a declined stdin write that Codex writes anyway: stray at the write", async () => {
    const w = await openWatched(ctx, turn({ command: { command: "cat", itemId: "c11", writes: [{ stdin: "y\n", approvalId: "w1", writeAnyway: true }] } }, { sleep: 30_000 }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("request"));
    await run(w.provider.respond(requestOf(w).id, { kind: "approval", allow: true }));
    await waitFor(w, (e) => e.type === "request" && e.tool === "write_stdin");
    await run(w.provider.respond(requestOf(w, 1).id, { kind: "approval", allow: false }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toEqual({ type: "notice", name: "unapprovedTool", details: { harness: "codex", tool: "write_stdin", itemId: "c11", why: "notAllowed" } });
  });

  withFake("an allowed stdin write is no stray: the command completes", async () => {
    const w = await openWatched(ctx, turn({ command: { command: "cat", itemId: "c12", writes: [{ stdin: "y\n", approvalId: "w1" }] } }, { say: "done" }), { guardian: false });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("request"));
    await run(w.provider.respond(requestOf(w).id, { kind: "approval", allow: true }));
    await waitFor(w, (e) => e.type === "request" && e.tool === "write_stdin");
    await run(w.provider.respond(requestOf(w, 1).id, { kind: "approval", allow: true }));
    await waitFor(w, typed("turnCompleted"));
    expect(w.kills).toEqual([]);
    expect(stray(w)).toBeUndefined();
  });
});

describe("auto mode's backstop (AM-4)", () => {
  withFake("a command the guardian denied that Codex runs anyway kills the instance (guardian review kept)", async () => {
    const c = { type: "commandExecution", id: "c13", command: "curl example.com", commandActions: [], cwd: "/w", status: "completed", source: "agent", exitCode: 0 };
    const w = await openWatched(ctx, turn({ command: { command: "curl example.com", needs: "network", itemId: "c13", guardian: "denied" } }, { emit: [itemNote("completed", c)] }, { sleep: 30_000 }));
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toMatchObject({ details: { tool: "shell", itemId: "c13", why: "guardianDenied" } });
  });


  withFake("auto_file_change_in_workspace_is_harness_decided: no request, no kill", async () => {
    const w = await openWatched(ctx, turn({ patch: { changes: [{ path: "a.txt", kind: { type: "add" }, diff: "a\n" }], itemId: "fc3" } }, { say: "done" }));
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("turnCompleted"));
    expect(w.kills).toEqual([]);
    expect(w.events.filter((e) => e.type === "harnessDecision")).toEqual([{ type: "harnessDecision", providerId: "fc3", decision: "allow", by: "harness" }]);
    expect(w.events.some((e) => e.type === "request")).toBe(false);
  });

  withFake("a patch from a role that writes no file is stray even unasked (outside the launch)", async () => {
    const w = await openWatched(ctx, turn({ patch: { changes: [{ path: "a.txt", kind: { type: "add" }, diff: "a\n" }], itemId: "fc4" } }, { sleep: 30_000 }), { tools: ["Bash"] });
    await run(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, typed("exited"));
    expect(stray(w)).toMatchObject({ details: { tool: "apply_patch", itemId: "fc4", why: "outsideLaunch" } });
  });
});

describe("start notices (AM-1, AM-8)", () => {
  withFake("permission_mode_notice_per_instance and rules_advisory_notice_once: auto with tool rules", async () => {
    for (const guardian of [true, false]) {
      const w = await openWatched(ctx, {}, { guardian, deps: { toolRules: () => 2 } });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, typed("turnCompleted"));
      const named = (n: string) => w.events.filter((e) => e.type === "notice" && e.name === n);
      expect(named("permissionMode")).toEqual([{ type: "notice", name: "permissionMode", details: { harness: "codex", mode: guardian ? "auto" : "manual" } }]);
      expect(named("rulesAdvisory")).toEqual(guardian ? [{ type: "notice", name: "rulesAdvisory", details: { harness: "codex", count: 2, message: "in auto mode, tool rules apply only to calls Codex escalates" } }] : []);
      await w.close();
      rmSync(join(ctx.tmp, "data"), { recursive: true, force: true });
      rmSync(join(ctx.tmp, "P"), { recursive: true, force: true });
    }
  });

  withFake("rules_advisory_notice_once_wired (#295): a served auto-mode session with a tool:* deny rule is told once", async () => {
    const r = await codexServer(ctx, turn({ say: "ok" }));
    ok(await confirmed(r.owner, "agent.rules.add", { effect: "deny", command: "tool:WebFetch", projectId: r.projectId }));
    const s = await start(r);
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    expect(notices(nodes(s.id), "rulesAdvisory")).toEqual([{ harness: "codex", count: 1, message: "in auto mode, tool rules apply only to calls Codex escalates" }]);
  });

  withFake("the probe's fallback is noticed: Codex's sandbox unavailable runs danger-full-access + untrusted", async () => {
    const r = await codexServer(ctx, { sandbox: "unavailable", turns: [{ steps: [{ say: "ok" }] }] });
    const s = await start(r);
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    expect(notices(nodes(s.id), "codexSandbox")).toEqual([{ harness: "codex", status: "unavailable" }]);
  });
});

describe("the interrupt ends Codex's command", () => {
  async function interruptEnds(status?: () => ReturnType<typeof sandboxStatus>) {
    // The pid file is in the workspace (the command's cwd): under the launcher nothing else is written.
    const r = await codexServer(ctx, turn({ command: { command: "echo $$ > cmd.pid; sleep 30 & wait", run: true, itemId: "c9" } }), status === undefined ? {} : { status });
    const s = await start(r);
    const pidFile = join(ctx.tmp, "P", "workspace", s.id, "cmd.pid");
    await until(() => (existsSync(pidFile) && readFileSync(pidFile, "utf8").trim() !== "" ? true : undefined));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect(["interrupted", "idle"]).toContain((await settle(r, s.id)).status);
    const pid = Number(readFileSync(pidFile, "utf8").trim());
    await until(() => {
      try {
        process.kill(-pid, 0);
        return undefined;
      } catch {
        return true;
      }
    });
    expect(nodes(s.id).find((n) => n.kind === "toolResult")?.payload).toMatchObject({ ok: false, synthetic: true, code: "SESSION_INTERRUPTED" });
  }

  withFake("interrupt_kills_native_command_group (direct)", async () => {
    await interruptEnds();
  });

  withFake("interrupt_kills_native_command_group (launcher)", async () => {
    if (!enforced()) return;
    await interruptEnds(withAgent(sandboxStatus().agent));
  });
  // Issue #478: under `direct` a command's child that left its group (`setsid`) outlived the group
  // kill; on Linux the sandbox's marker, in every command's environment, finds it at the close
  // (macOS keeps the escape: no structured environment read there yet).
  withFake("native_command_orphan_swept (direct)", async () => {
    const away = "echo $$ > orphan.pid; exec sleep 300";
    const setsid = process.platform === "darwin" ? `perl -MPOSIX -e 'POSIX::setsid() > 0 or die; exec "/bin/sh", "-c", $ARGV[0]' '${away}'` : `setsid sh -c '${away}'`;
    const r = await codexServer(ctx, turn({ command: { command: `${setsid} >/dev/null 2>&1 </dev/null & while [ ! -s orphan.pid ]; do sleep 0.05; done`, run: true, itemId: "c10" } }, { say: "done" }));
    const s = await start(r);
    const pidFile = join(ctx.tmp, "P", "workspace", s.id, "orphan.pid");
    // The orphan as first seen (its pid and start time), read once its file is there.
    let seen: { pid: number; start: string | null } | undefined;
    const orphan = () => {
      if (seen === undefined && existsSync(pidFile)) {
        const pid = Number(readFileSync(pidFile, "utf8").trim());
        if (pid > 0) seen = { pid, start: processStart(pid) };
      }
      return seen;
    };
    // Signalable, not a zombie, and still the orphan (not a recycled pid).
    const alive = () => {
      const o = orphan();
      if (o === undefined || o.start === null) return false;
      try {
        process.kill(o.pid, 0);
      } catch {
        return false;
      }
      return processStart(o.pid) === o.start;
    };
    // Registered before `settle`: a rejected settle or any failing assertion still kills it (the
    // cleanups run in `afterEach`, before the temp root and its pid file are removed).
    ctx.cleanups.push(async () => {
      if (alive()) process.kill(orphan()!.pid, "SIGKILL");
    });
    const settled = await settle(r, s.id);
    const pid = orphan()?.pid ?? 0;
    expect(settled.status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    expect(pid).toBeGreaterThan(0);
    // Its command ended and its group with it; the orphan is still there until the close.
    expect(alive()).toBe(true);
    ok(await r.local.call("agent.session.end", { sessionId: s.id }));
    if (process.platform === "linux" && procIsOurs()) await until(() => (alive() ? undefined : true));
    else if (process.platform === "darwin") {
      // Either outcome on macOS (#228): macOS 27 hides a platform binary's environment from the
      // marker sweep (#527), so the escapee outlives the session; macOS 15 shows it, and the
      // sweep ends it.
      await new Promise((res) => setTimeout(res, 200));
    } else {
      await new Promise((res) => setTimeout(res, 200));
      expect(alive()).toBe(true);
    }
  });

  withFake("marker_reaches_codex_command_env: Codex's command carries the sandbox's marker", async () => {
    const r = await codexServer(ctx, turn({ command: { command: 'printf "%s" "$FIN_SANDBOX_SCOPE"', run: true, itemId: "c11" } }, { say: "done" }));
    const s = await start(r);
    expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
    const result = nodes(s.id).find((n) => n.kind === "toolResult")?.payload as { output: { output: string } };
    expect(result.output.output).toMatch(/^[0-9a-f]{32}$/);
  });
});
