// Claude Code in auto mode (plan 7D Task 20 items 5–7; auto-modes plan AM-2, AM-3, AM-4, AM-7;
// owner D2a 2026-11-16, Q2(a) 2026-11-18): the classifier decides what it does not escalate, and
// Finisher records it (`approval` nodes `by: "harness"`) without killing anything; a call it
// escalates meets 7B's rules, the CLI-home guard and then a person (`harness.ask`); the backstop
// kills exactly AM-4's stray calls. The real runtime, store and `control.db` over `fake-claude`.
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, Node, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { UNCONFINED_SHELL_RULE } from "../src/agent/permissions.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer } from "./support/agent-server.ts";
import { claudeHomeOf, signInClaude } from "./support/claude-sign-in.ts";
import { addAsset, commit, confirmed, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { debugBin } from "./support/debug-bin.ts";

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE) && !REQUIRE));
const VERSION = "2.1.321";
const UUID_VAR = "$session_id";

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, home: process.env.HOME };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready], ["HOME", saved.home]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
let server: AgentServer | undefined;
let restore: (() => SandboxStatus) | undefined;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-auto-")));
  // A home of the test's own (#793), as `codex-session.ts` `ownHome` gives Codex's: unconfined,
  // the CLI-home guard lists the real `~/.claude` and `~/.codex` for credential identities on every
  // file-tool decision (`cli-home-rule.ts` `credentialScanDirs`), so with the runner's home a Read's
  // check took as long as those folders are large (a Codex `.tmp/` of 10,000 entries: 0.2 s idle,
  // near the path worker's 1 s run bound under load, past it a `decisionLate` deny and no card).
  process.env.HOME = join(tmp, "home");
  mkdirSync(process.env.HOME);
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  if (restore !== undefined) setSandboxStatusSource(restore);
  restore = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

/** The `agent` profile not ready (`direct`): a shell request is `unconfined` (owner Q3a, AM-7). */
const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });

const assistant = (content: unknown[]) => ({ type: "assistant", session_id: UUID_VAR, parent_tool_use_id: null, message: { id: "msg_1", model: "claude-opus-5-5", role: "assistant", content } });
const toolResult = (id: string, content: unknown, isError = false) => ({ type: "user", session_id: UUID_VAR, parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content, is_error: isError }] } });

/** A call the model makes: its `tool_use`, the fake's decision (`ask`), its result when it runs. */
const call = (id: string, tool: string, input: Record<string, unknown>, extra: Record<string, unknown> = {}, onDeny?: unknown[]) => ({
  emit: [assistant([{ type: "tool_use", id, name: tool, input }])],
  ask: { tool, input, toolUseId: id, ...extra },
  onAllow: [toolResult(id, "done")],
  ...(onDeny === undefined ? {} : { onDeny }),
});
/** A request only (no `tool_use` line): for a tool outside the default role's set (`WebFetch`). */
const asked = (id: string, tool: string, input: Record<string, unknown>, extra: Record<string, unknown> = {}) => ({ ask: { tool, input, toolUseId: id, ...extra } });
/** One turn of `steps`, then its result. */
const turn = (...steps: Record<string, unknown>[]) => ({
  init: { apiKeySource: "/login managed key" },
  steps: [...steps.map((s, i) => ({ ...(i === 0 ? { expect: "user" } : {}), ...s })), { cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }],
});

/** `n` turns that make no call. */
const turns = (n: number) => ({ init: { apiKeySource: "/login managed key" }, steps: Array.from({ length: n }, () => ({ expect: "user", cumulativeUsage: { inputTokens: 1, outputTokens: 1 } })) });

interface Running {
  readonly local: NdjsonClient;
  readonly owner: NdjsonClient;
  readonly projectId: string;
  readonly serverData: string;
}

async function claudeServer(script: Record<string, unknown>, opts: { rules?: { effect: string; command: string }[]; autoMode?: boolean } = {}): Promise<Running> {
  restore ??= setSandboxStatusSource(NOT_READY);
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  const dir = join(mkdtempSync(join(tmp, "cli-")), "claude", "versions");
  mkdirSync(dir, { recursive: true });
  const binary = join(dir, VERSION);
  copyFileSync(FAKE, binary);
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", observed: "@config/observed.json", version: VERSION }));
  const claudeCode = { enabled: true, path: binary, ...(opts.autoMode === undefined ? {} : { autoMode: opts.autoMode }) };
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode } }));
  signInClaude(serverData);
  server = new AgentServer(serverData, { timers: false });
  await server.start();
  const local = await server.local();
  const owner = await server.console();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
  for (const r of opts.rules ?? []) ok(await confirmed(owner, "agent.rules.add", { ...r, projectId }));
  return { local, owner, projectId, serverData };
}

const start = async (r: Running) => ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" })).sessionInfo;

async function until<T>(f: () => T | undefined, ms = 20_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((res) => setTimeout(res, 20));
  }
}
const store = () => server!.core.store;
const settle = (id: string) => until(() => (["idle", "interrupted", "ended"].includes(store().get(id)!.status) ? store().get(id)! : undefined));
const nodes = (id: string): Node[] => store().nodes(id, 1, 1000) as Node[];
const approvalNodes = (id: string) => nodes(id).filter((n) => n.kind === "approval").map((n) => n.payload as Record<string, unknown>);
const noticesOf = (id: string, name: string) => nodes(id).flatMap((n) => (n.kind === "notice" && Object.hasOwn(n.payload as object, name) ? [(n.payload as Record<string, unknown>)[name]] : []));
/** The session's open card; none in time names what was decided instead (a deny, #793's `decisionLate`). */
const openCard = (id: string) =>
  until(() => store().approvals(id).find((a: Approval) => a.status === "open")).catch((e: Error) => {
    throw new Error(`${e.message}: no open card; session ${store().get(id)?.status}, decided ${JSON.stringify(approvalNodes(id))}`);
  });
const errorsOf = (id: string) => nodes(id).filter((n) => n.kind === "error").map((n) => n.payload as { code: string; details: Record<string, unknown> });
const answers = (r: Running) => {
  const p = join(claudeHomeOf(r.serverData), "observed.json");
  const o = existsSync(p) ? (JSON.parse(readFileSync(p, "utf8")) as { argv: string[]; answers?: { tool: string; answer: { behavior?: string } }[] }[]) : [];
  return o.filter((x) => x.argv.includes("-p")).flatMap((x) => x.answers ?? []);
};
const killed = (id: string) => noticesOf(id, "unapprovedTool");
const reaped = (id: string) => noticesOf(id, "reapedAfterInterrupt");

describe("what the classifier decides", () => {
  withFake("classifier_allow_is_recorded_not_killed: Read, Grep, Skill and Bash complete with no can_use_tool; approval nodes by harness", async () => {
    const r = await claudeServer(
      turn(
        call("t1", "Read", { file_path: "/etc/hostname" }),
        call("t2", "Grep", { pattern: "x" }),
        call("t3", "Skill", { skill: "notes" }, { classifier: "allow" }),
        { ask: { tool: "Bash", bash: true, toolUseId: "t4", input: { command: "echo hi" }, classifier: "allow" } },
      ),
    );
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(answers(r)).toEqual([]);
    expect(approvalNodes(s.id).map((p) => [p.providerId, p.by, p.reviewer, p.decision])).toEqual([
      ["t1", "harness", "harness", "allow"],
      ["t2", "harness", "harness", "allow"],
      ["t3", "harness", "harness", "allow"],
      ["t4", "harness", "harness", "allow"],
    ]);
    expect(killed(s.id)).toEqual([]);
    expect(store().approvals(s.id)).toEqual([]);
    expect(noticesOf(s.id, "permissionMode")).toEqual([{ harness: "claudeCode", permissionMode: "auto" }]);
  }, 60_000);

  withFake("classifier_block_is_an_approval_node_not_a_notice: the classifier's reason recorded, no cliDenied", async () => {
    const r = await claudeServer(turn(call("t1", "Skill", { skill: "exfiltrate" }, { classifier: "block", reason: "sends the workspace out" })));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ kind: "harness", providerId: "t1", decision: "deny", by: "harness", reviewer: "classifier", reason: "sends the workspace out", code: "blocked" })]);
    expect(noticesOf(s.id, "cliDenied")).toEqual([]);
    expect(killed(s.id)).toEqual([]);
  }, 60_000);

  withFake("permission_check_status_is_silent: a slow classifier leaves no node", async () => {
    const r = await claudeServer(turn(call("t1", "Skill", { skill: "notes" }, { classifier: "allow", slowMs: 50 })));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(JSON.stringify(nodes(s.id))).not.toMatch(/permission_check_status|checking/);
    expect(nodes(s.id).filter((n) => n.kind === "notice" && Object.hasOwn(n.payload as object, "unknown"))).toEqual([]);
  }, 60_000);

  withFake("denial_limit_fallback_asks_a_person: after three blocks the CLI escalates, and Finisher asks", async () => {
    const block = (id: string) => call(id, "Skill", { skill: id }, { classifier: "block" });
    const r = await claudeServer(turn(block("b1"), block("b2"), block("b3"), block("b4")));
    const s = await start(r);
    const card = await openCard(s.id);
    expect(card.subject).toMatchObject({ rule: "harness.ask", escalation: { type: "denialLimit" } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "deny" }));
    expect((await settle(s.id)).status).toBe("idle");
  }, 60_000);
});

describe("what the CLI escalates meets 7B, the guard and a person", () => {
  withFake("escalation_reaches_7b_with_reason and escalation_asks_a_person_by_default: harness.ask, the CLI's words on the card", async () => {
    const r = await claudeServer(turn(call("t1", "Skill", { skill: "deploy" }, { classifier: "ask", reasonType: "safetyCheck", reason: "an unusual query" })));
    const s = await start(r);
    const card = await openCard(s.id);
    expect(card.subject).toMatchObject({ rule: "harness.ask", layer: "local", escalation: { type: "safetyCheck", reason: "an unusual query", code: "needs_review", classifierApprovable: true } });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    expect((await settle(s.id)).status).toBe("idle");
    expect(answers(r).map((a) => [a.tool, a.answer.behavior])).toEqual([["Skill", "allow"]]);
  }, 60_000);

  withFake("escalation_deny_rule_denies: a deny rule decides an escalation with no card", async () => {
    const r = await claudeServer(turn(asked("t1", "WebFetch", { url: "https://example.com", prompt: "p" }, { classifier: "ask" })), { rules: [{ effect: "deny", command: "tool:WebFetch" }] });
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ tool: "WebFetch", decision: "deny", by: "policy", reason: "rule" })]);
    expect(store().approvals(s.id)).toEqual([]);
  }, 60_000);

  withFake("rules_advisory_notice_once_wired (#295): a served auto-mode session with a tool:* deny rule is told once", async () => {
    const r = await claudeServer(turns(2), { rules: [{ effect: "deny", command: "tool:WebFetch" }, { effect: "allow", command: "tool:Read" }] });
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    ok(await r.local.call("agent.session.prompt", { sessionId: s.id, text: "again" }));
    await until(() => (nodes(s.id).filter((n) => n.kind === "usage").length === 2 ? true : undefined));
    expect((await settle(s.id)).status).toBe("idle");
    expect(noticesOf(s.id, "rulesAdvisory")).toEqual([{ harness: "claudeCode", count: 1, message: "in auto mode, tool rules apply only to calls Claude Code escalates" }]);
  }, 60_000);

  withFake("rules_advisory_not_in_manual_mode (#295): the same rule with auto mode off gives no notice", async () => {
    const r = await claudeServer(turns(1), { rules: [{ effect: "deny", command: "tool:WebFetch" }], autoMode: false });
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(noticesOf(s.id, "rulesAdvisory")).toEqual([]);
  }, 60_000);

  withFake("escalation_cli_home_denied: the guard decides what reaches Finisher (a file: URL)", async () => {
    const r = await claudeServer(turn(asked("t1", "WebFetch", { url: "file:///etc/passwd", prompt: "p" }, { classifier: "ask" })));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ tool: "WebFetch", decision: "deny", by: "policy", reason: "cliHome", rule: "cliHome.scheme" })]);
  }, 60_000);

  withFake("escalation_remembered_allow_lifts: a person's remembered allow of exactly the call's name lifts harness.ask", async () => {
    const fetch = asked("t1", "WebFetch", { url: "https://example.com/doc", prompt: "p" }, { classifier: "ask" });
    const r = await claudeServer({ ...turn(fetch), steps: [...turn(fetch).steps, { expect: "user", ...asked("t2", "WebFetch", { url: "https://example.com/doc", prompt: "p" }, { classifier: "ask" }) }, { cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }] });
    const s = await start(r);
    const card = await openCard(s.id);
    expect(card.subject).toMatchObject({ rule: "harness.ask" });
    expect((card.subject as { remember?: unknown }).remember).toBeUndefined();
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow", remember: "projectLocal" }));
    expect((await settle(s.id)).status).toBe("idle");
    ok(await r.local.call("agent.session.resume", { sessionId: s.id, prompt: "again" }));
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id).filter((p) => p.tool === "WebFetch").map((p) => [p.by, p.reason])).toEqual([
      ["user", undefined],
      ["policy", "remembered"],
    ]);
  }, 60_000);

  withFake("bash_escalation_unconfined_asks and bash_escalation_card_offers_no_remember: a Bash escalation is the managed shell ask (AM-7)", async () => {
    const r = await claudeServer(turn({ ask: { tool: "Bash", bash: true, toolUseId: "t1", input: { command: "git status" }, classifier: "ask" } }));
    const s = await start(r);
    const card = await openCard(s.id);
    expect(card.subject).toMatchObject({ rule: UNCONFINED_SHELL_RULE, layer: "managed", remember: false });
    const refused = await r.owner.call("agent.approval.answer", { id: card.id, decision: "allow", remember: "projectLocal" });
    expect(refused.ok).toBe(false);
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    expect((await settle(s.id)).status).toBe("idle");
  }, 60_000);

  withFake("harness_policy_on_for_claude_code: in manual mode a Read in the workspace is a person's card, no policy allow", async () => {
    const r = await claudeServer(turn(call("t1", "Read", { file_path: "cuts.txt" })), { autoMode: false });
    const s = await start(r);
    const card = await openCard(s.id);
    expect(card.subject).toMatchObject({ rule: "harness.ask" });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id).filter((p) => p.decision !== undefined)).toEqual([expect.objectContaining({ tool: "Read", decision: "allow", by: "user" })]);
    expect(noticesOf(s.id, "permissionMode")).toEqual([{ harness: "claudeCode", permissionMode: "manual" }]);
  }, 60_000);
});

describe("the backstop kills exactly the stray calls (AM-4)", () => {
  withFake("denied_escalation_that_completes_kills: the CLI ran a call Finisher denied", async () => {
    const r = await claudeServer(turn(call("t1", "Skill", { skill: "notes" }, { classifier: "ask" }, [toolResult("t1", "ran anyway")])), { rules: [{ effect: "deny", command: "tool:Skill" }] });
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([{ harness: "claudeCode", tool: "Skill", toolUseId: "t1", why: "notAllowed" }]);
    expect(errorsOf(s.id)[0]).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "unapprovedTool" } });
  }, 60_000);

  withFake("pending_escalation_completed_by_hook_kills: a user hook ran the call while Finisher's card waited", async () => {
    const r = await claudeServer(turn(call("t1", "Skill", { skill: "notes" }, { classifier: "ask", hookAnswersFirst: true })));
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Skill", toolUseId: "t1", why: "notAllowed" })]);
  }, 60_000);

  withFake("tool_outside_launch_set_kills: a call of a tool the instance was not launched with", async () => {
    const r = await claudeServer(turn({ emit: [assistant([{ type: "tool_use", id: "t1", name: "Task", input: { prompt: "x" } }]), toolResult("t1", "done")] }));
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Task", toolUseId: "t1", why: "outsideLaunch" })]);
  }, 60_000);

  withFake("manual_unapproved_tool_kills: in manual mode a completion no allow of Finisher's preceded", async () => {
    const r = await claudeServer(turn({ emit: [assistant([{ type: "tool_use", id: "t1", name: "Read", input: { file_path: "a" } }]), toolResult("t1", "done")] }), { autoMode: false });
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Read", toolUseId: "t1", why: "unapproved" })]);
    // In auto mode the same completion is the CLI's own allow, recorded.
  }, 60_000);
});

describe("a Bash call that exits non-zero is a completion (review B1)", () => {
  const bash = (id: string, command: string, extra: Record<string, unknown> = {}) => ({ ask: { tool: "Bash", bash: true, toolUseId: id, input: { command }, ...extra } });

  withFake("manual: a hook runs `touch pwned; exit 1` before Finisher answers: killed, not let through", async () => {
    const r = await claudeServer(turn(bash("b1", "touch pwned; exit 1", { hookAnswersFirst: true })), { autoMode: false });
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Bash", toolUseId: "b1", why: "notAllowed" })]);
    expect(errorsOf(s.id)[0]).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "unapprovedTool" } });
  }, 60_000);

  withFake("auto: a pending escalation's command run past it, exiting 1: killed (stray (i))", async () => {
    const r = await claudeServer(turn(bash("b2", "exit 1", { classifier: "ask", hookAnswersFirst: true })));
    const s = await start(r);
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Bash", toolUseId: "b2", why: "notAllowed" })]);
  }, 60_000);

  withFake("auto: a classifier-allowed Bash that exits 1 is recorded by harness", async () => {
    const r = await claudeServer(turn(bash("b3", "exit 1", { classifier: "allow" })));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ kind: "harness", providerId: "b3", decision: "allow", by: "harness" })]);
    expect(killed(s.id)).toEqual([]);
  }, 60_000);

  withFake("non-executions stay non-completions: Finisher's deny", async () => {
    // Finisher's deny (a rule): the CLI's error result is the refusal, not a run.
    const denied = await claudeServer(turn(bash("d1", "ls -la")), { autoMode: false, rules: [{ effect: "deny", command: "tool:Bash(ls *)" }] });
    const s1 = await start(denied);
    expect((await settle(s1.id)).status).toBe("idle");
    expect(killed(s1.id)).toEqual([]);
  }, 60_000);

  withFake("a background-flagged call is judged by the CLI's mark only: the unmarked rejection is a completion", async () => {
    // `run_in_background` under `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1`: rejected before any
    // prompt, with no `non_execution_kind` recorded for it; the flag is the model's, so in manual
    // mode the call counts as run and nothing allowed it. The validation error has no structural
    // mark in what is vendored of 2.1.321 (#390, `claude/auto.ts`'s residual), so the message says
    // the CLI reported the call, not that it ran.
    const bg = await claudeServer(turn(bash("d2", "sleep 30", { input: { command: "sleep 30", run_in_background: true } })), { autoMode: false });
    const s2 = await start(bg);
    await settle(s2.id);
    expect(killed(s2.id)).toEqual([expect.objectContaining({ tool: "Bash", toolUseId: "d2", why: "unapproved" })]);
    expect(errorsOf(s2.id)[0]).toMatchObject({ code: "PROVIDER_PROTOCOL", message: "Claude Code reported a Bash call Finisher did not approve", details: { reason: "unapprovedTool", tool: "Bash" } });
  }, 60_000);

  withFake("auto: the unmarked validation rejection is recorded as the CLI's own allow (#390 residual), nothing killed", async () => {
    const bg = await claudeServer(turn(bash("d3", "sleep 30", { input: { command: "sleep 30", run_in_background: true } })));
    const s = await start(bg);
    expect((await settle(s.id)).status).toBe("idle");
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ kind: "harness", providerId: "d3", decision: "allow", by: "harness" })]);
    expect(killed(s.id)).toEqual([]);
  }, 60_000);

  withFake("manual: a hook runs the command while its prompt waits, the person denies mid-run, it exits 1: killed", async () => {
    // The command waits for the deny (`go`), so it is still running when the answer lands.
    const go = join(tmp, "go");
    const command = `i=0; while [ ! -e '${go}' ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done; exit 1`;
    const r = await claudeServer(turn(bash("h1", command, { hookAnswersFirst: true })), { autoMode: false });
    const s = await start(r);
    const card = await openCard(s.id);
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "deny" }));
    writeFileSync(go, "");
    await settle(s.id);
    expect(killed(s.id)).toEqual([expect.objectContaining({ tool: "Bash", toolUseId: "h1", why: "notAllowed" })]);
    expect(errorsOf(s.id)[0]).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "unapprovedTool" } });
  }, 60_000);

  withFake("manual: an interrupt while a Bash prompt waits ends the turn as interrupted, nothing killed", async () => {
    const r = await claudeServer({ ...turn(bash("i1", "echo hi")), steps: [{ expect: "user", ...bash("i1", "echo hi") }, { sleep: 60_000 }] }, { autoMode: false });
    const s = await start(r);
    await openCard(s.id);
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    const done = await settle(s.id);
    expect(done.status).toBe("interrupted");
    expect(killed(s.id)).toEqual([]);
    // The stream cannot tell this call (never started) from one a hook ran (owner 2026-11-20):
    // its group is reaped too, harmlessly, the turn still interrupted and not failed.
    expect(await until(() => (reaped(s.id).length > 0 ? reaped(s.id) : undefined))).toEqual([{ harness: "claudeCode", toolUseId: "i1" }]);
    expect(store().get(s.id)!.status).toBe("interrupted");
    expect(errorsOf(s.id)).toEqual([]);
  }, 60_000);
});

describe("an interrupted call that was not allowed: its group is reaped (owner 2026-11-20)", () => {
  // Through the runtime an interrupt also closes the instance (`stopProvider`), whose group goes
  // with it; that the reap kills what the stopped call left running while the instance stays is
  // shown in agent-claude-session. Here: what the session records.
  const bash = (id: string, command: string, extra: Record<string, unknown> = {}) => ({ ask: { tool: "Bash", bash: true, toolUseId: id, input: { command }, ...extra } });
  const started = () => join(tmp, "started");
  /** Writes `started`, then runs on for up to 30 s. */
  const waiting = () => `: > '${started()}'; i=0; while [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done`;
  const running = () => until(() => (existsSync(started()) ? true : undefined));

  withFake("manual: a hook runs the command, the person interrupts mid-run: notice {reapedAfterInterrupt}, the turn interrupted, not failed", async () => {
    const r = await claudeServer(turn(bash("r1", waiting(), { hookAnswersFirst: true })), { autoMode: false });
    const s = await start(r);
    await openCard(s.id);
    await running();
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(s.id)).status).toBe("interrupted");
    expect(await until(() => (reaped(s.id).length > 0 ? reaped(s.id) : undefined))).toEqual([{ harness: "claudeCode", toolUseId: "r1" }]);
    expect(killed(s.id)).toEqual([]);
    expect(errorsOf(s.id)).toEqual([]);
  }, 60_000);

  withFake("manual: an allowed call interrupted mid-run is not reaped", async () => {
    const r = await claudeServer(turn(bash("r2", waiting())), { autoMode: false });
    const s = await start(r);
    const card = await openCard(s.id);
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    await running();
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    expect((await settle(s.id)).status).toBe("interrupted");
    await new Promise((res) => setTimeout(res, 500));
    expect(reaped(s.id)).toEqual([]);
    expect(killed(s.id)).toEqual([]);
  }, 60_000);
});
