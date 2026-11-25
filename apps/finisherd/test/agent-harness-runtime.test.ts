// The runtime's side of the CLIs' auto modes (plan 7D/7E auto modes, AM-0: AM-2, AM-3):
// - a `harnessDecision` (a CLI's own allow or deny) becomes an `approval` session node `by:
//   "harness"` with its `reviewer`: no card, no wait, nothing journaled; one that comes before its
//   call is joined to it by `providerId`;
// - `finalAsk` and `nativeShell` are derived by the runtime per harness (`HARNESS_POLICY`, which
//   ships with Codex alone: Claude Code keeps today's policy until 7D Task 20), never read from
//   the event; a request's `escalation` reaches its card;
// - a native shell's card while the CLI is unconfined offers no "remember", and an answer with
//   `remember` on it is refused `notRememberable`.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { Approval, FinError, Node, Principal, Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { RuntimeAnswer } from "../src/agent/adapter.ts";
import { AgentApprovals, type Subject, subjectOf } from "../src/agent/approvals.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { FakeAdapter, type FakeScript } from "../src/agent/fake.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { HARNESS_POLICY, ProviderRequests, type RequestContext, type RequestEvent } from "../src/agent/provider-requests.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { cardPath } from "./support/card-path.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";
import { useProbeClock } from "../src/agent/path-probe.ts";
import { manualProbeClock } from "./support/probe-clock.ts";

const KEY = Buffer.alloc(32, 7);
const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
const NO_RULES: RuleSource = { layers: () => ({ rules: [], projects: new Map() }) };

let dir: string;
let control: ControlStore;
let clock: ReturnType<typeof manualClock>;
let store: AgentStore;
const cleanups: (() => Promise<void>)[] = [];
// The request probes' clock stands still (`useProbeClock`), as in agent-harness-ask (#508): under
// load their 100 ms wait passed before a path resolved, and a card that offers a remember came
// back as the late probe's fail-closed card (`remember: false`).
let restoreClock: () => void;

beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
  dir = mkdtempSync(join(tmpdir(), "harness-runtime-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  clock = manualClock(1_794_571_200_000);
  store = new AgentStore(control, dir, clock, systemIds(clock));
});

afterEach(async () => {
  restoreClock();
  for (const c of cleanups.splice(0)) await c();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

async function until(f: () => boolean, what: string, ms = 5000): Promise<void> {
  const t0 = Date.now();
  while (!f()) {
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

const nodes = (sessionId: string) => store.nodes(sessionId).map((n: Node) => ({ kind: n.kind, payload: n.payload as Record<string, unknown> }));

describe("harnessDecision (AM-3)", () => {
  function started(script: FakeScript) {
    const adapter = FakeAdapter([script]);
    const h = makeRuntime({ store, control }, adapter, { clock });
    cleanups.push(() => h.runtime.close());
    return { h, adapter };
  }

  test("harness_decision_becomes_session_node: by harness, its reviewer, no card, no wait, nothing journaled", async () => {
    const script: FakeScript = {
      turns: [[
        {
          emit: [
            { type: "toolStarted", providerId: "toolu_1", tool: "Bash", input: { command: "ls" } },
            { type: "harnessDecision", providerId: "toolu_1", decision: "allow", by: "classifier", reason: "read-only listing" },
            { type: "toolCompleted", providerId: "toolu_1", ok: true, output: "a\nb" },
            { type: "harnessDecision", providerId: "toolu_2", decision: "deny", by: "classifier", reason: "touches credentials", code: "classifier", risk: "high" },
            { type: "turnCompleted", stopReason: "endTurn" },
          ],
        },
      ]],
    } as FakeScript;
    const { h } = started(script);
    await h.runtime.boot();
    const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", prompt: "go" }, PEOPLE, META));
    await until(() => store.get(s.id)!.status === "idle", "idle");
    const all = nodes(s.id);
    const call = store.nodes(s.id).find((n) => n.kind === "toolCall")!;
    const approvals = all.filter((n) => n.kind === "approval").map((n) => n.payload);
    expect(approvals).toEqual([
      { kind: "harness", providerId: "toolu_1", callId: call.callId, decision: "allow", by: "harness", reviewer: "classifier", reason: "read-only listing" },
      { kind: "harness", providerId: "toolu_2", decision: "deny", by: "harness", reviewer: "classifier", reason: "touches credentials", code: "classifier", risk: "high" },
    ]);
    expect(store.approvals(s.id)).toEqual([]);
    expect(h.journal.entries.filter((e) => e.kind === "approval")).toEqual([]);
  });

  test("harness_decision_before_its_call: the node precedes the call and is joined by providerId", async () => {
    const script: FakeScript = {
      turns: [[
        {
          emit: [
            { type: "harnessDecision", providerId: "item_9", decision: "allow", by: "guardian", risk: "low" },
            { type: "toolStarted", providerId: "item_9", tool: "shell", input: { command: "make" } },
            { type: "toolCompleted", providerId: "item_9", ok: true, output: "" },
            { type: "turnCompleted", stopReason: "endTurn" },
          ],
        },
      ]],
    } as FakeScript;
    const { h } = started(script);
    await h.runtime.boot();
    const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", prompt: "go" }, PEOPLE, META));
    await until(() => store.get(s.id)!.status === "idle", "idle");
    const kinds = nodes(s.id).map((n) => n.kind).filter((k) => k === "approval" || k === "toolCall");
    expect(kinds).toEqual(["approval", "toolCall"]);
    const decision = nodes(s.id).find((n) => n.kind === "approval")!.payload;
    expect(decision).toEqual({ kind: "harness", providerId: "item_9", decision: "allow", by: "harness", reviewer: "guardian", risk: "low" });
    expect(store.nodes(s.id).find((n) => n.kind === "toolCall")!.providerId).toBe("item_9");
  });
});

describe("the harness policy (AM-0 carriers)", () => {
  /** A ProviderRequests over no rules, its approvals a stub that keeps each card's subject. */
  function requests(o: { rules?: RuleSource; attribution?: ConstructorParameters<typeof ProviderRequests>[0]["attribution"] } = {}) {
    const subjects: Subject[] = [];
    const approvals = {
      ask: (_s: Session, _kind: string, subject: Subject) => Effect.sync(() => (subjects.push(subject), { id: `A${subjects.length}`, approval: { expiresAt: Number.MAX_SAFE_INTEGER }, reused: false })),
    };
    const r = new ProviderRequests({ permissions: providerPermissions({ rules: o.rules ?? NO_RULES, dirOf: () => dir }), approvals: () => approvals as never, key: KEY, consume: () => {}, ...(o.attribution === undefined ? {} : { attribution: o.attribution }) });
    return { r, subjects };
  }
  function ctx(harness: Session["harness"], more: Partial<RequestContext> = {}) {
    const written: Record<string, unknown>[] = [];
    const answers: RuntimeAnswer[] = [];
    const c: RequestContext = {
      session: { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness } as unknown as Session,
      runId: "R1",
      node: async (p) => void written.push(p),
      respond: async (a) => (answers.push(a), null),
      log: () => {},
      ...more,
    };
    return { c, written, answers };
  }
  const req = (tool: string, input: unknown, extra: Record<string, unknown> = {}) => ({ type: "request", id: "q1", kind: "approval", tool, input, ...extra }) as RequestEvent;

  test("harness_policy_on_for_claude_code (7D Task 20): HARNESS_POLICY is {codex, claudeCode}; the built-in agent and fake keep the policy allow", async () => {
    expect([...HARNESS_POLICY].sort()).toEqual(["claudeCode", "codex"]);
    for (const harness of ["builtin", "fake"] as const) {
      const { r, subjects } = requests();
      const { c, written, answers } = ctx(harness);
      await r.handle(c, req("Read", { file_path: "/data/x" }));
      expect(subjects, harness).toEqual([]);
      expect(answers, harness).toEqual([{ kind: "approval", allow: true }]);
      expect(written, harness).toEqual([expect.objectContaining({ decision: "allow", by: "policy", reason: "sandbox" })]);
    }
    for (const harness of ["codex", "claudeCode"] as const) {
      const { r, subjects } = requests();
      const { c, answers } = ctx(harness);
      await r.handle(c, req("Read", { file_path: "/data/x" }));
      expect(answers, harness).toEqual([]);
      expect(subjects, harness).toEqual([expect.objectContaining({ command: `tool:Read(${cardPath(resolve("/data/x"))})`, rule: "harness.ask", layer: "local" })]);
      expect(r.waiting, harness).toBe(1);
    }
  });

  test("final_ask_derived_per_harness: not read from the event, whatever it claims", async () => {
    const { r, subjects } = requests();
    const { c, answers } = ctx("codex");
    await r.handle(c, req("Read", { file_path: "/data/x" }, { finalAsk: false, nativeShell: false }));
    expect(answers).toEqual([]);
    expect(subjects.map((s) => s.rule)).toEqual(["harness.ask"]);
    const other = requests();
    const fake = ctx("fake");
    await other.r.handle(fake.c, req("Read", { file_path: "/data/x" }, { finalAsk: true }));
    expect(fake.answers).toEqual([{ kind: "approval", allow: true }]);
    // nativeShell likewise: a Codex shell under "cli" is Q3a's ask; the fake's never is.
    const sh = requests();
    const codex = ctx("codex", { unconfined: "cli" });
    await sh.r.handle(codex.c, req("shell", { command: "ls" }, { nativeShell: false }));
    expect(sh.subjects.map((s) => s.rule)).toEqual(["sandbox.notEnforced"]);
  });

  test("request_escalation_reaches_card: the CLI's escalation is copied into the card's subject", async () => {
    const { r, subjects } = requests();
    const { c } = ctx("codex");
    const escalation = { type: "classifier", reason: "blocked 3 times", code: "denial_limit", classifierApprovable: false };
    await r.handle(c, req("Read", { file_path: "/data/x" }, { escalation }));
    expect(subjects[0]).toMatchObject({ rule: "harness.ask", escalation });
  });

  test("native_shell_card_offers_no_remember: the server-written subject says remember: false", async () => {
    const { r, subjects } = requests();
    const { c } = ctx("codex", { unconfined: "cli" });
    await r.handle(c, req("shell", { command: "curl https://x.example" }));
    expect(subjects).toEqual([expect.objectContaining({ rule: "sandbox.notEnforced", layer: "managed", remember: false })]);
    // A card a remember can lift offers it (no remember key).
    const other = requests();
    await other.r.handle(ctx("codex").c, req("shell", { command: "pwd" }));
    expect(other.subjects[0]!.rule).toBe("harness.ask");
    expect(other.subjects[0]).not.toHaveProperty("remember");
  });

  test("unrememberable_command_card_offers_no_remember (S1): a pipe, a query string or JSON cannot be a rule", async () => {
    const cases: Array<[string, unknown, string]> = [
      ["shell", { command: "ls | grep x" }, "tool:shell(ls | grep x)"],
      ["WebFetch", { url: "https://a.example/p?a=b" }, "tool:WebFetch(https://a.example/p?a=b)"],
      ["Thing", { b: 1, a: [2] }, 'tool:Thing({"a":[2],"b":1})'],
    ];
    for (const [tool, input, command] of cases) {
      const { r, subjects } = requests();
      await r.handle(ctx("codex").c, req(tool, input));
      expect(subjects, command).toEqual([expect.objectContaining({ command, rule: "harness.ask", remember: false })]);
    }
    // A command a rule can hold exactly offers it.
    const ok = requests();
    await ok.r.handle(ctx("codex").c, req("Read", { file_path: "/data/x" }));
    expect(ok.subjects[0]).not.toHaveProperty("remember");
  });

  test("never_lifted_card_offers_no_remember (N-1, nit 6): a search, or a path that does not normalise", async () => {
    for (const [tool, input] of [["Glob", { pattern: "/home/x/.ssh/*" }], ["Grep", { pattern: "x" }], ["Read", { file_path: "a\0b" }]] as const) {
      const { r, subjects } = requests();
      await r.handle(ctx("codex").c, req(tool, input));
      expect(subjects, tool).toEqual([expect.objectContaining({ rule: "harness.ask", remember: false })]);
    }
  });

  test("denied_call_marks_its_window (S2b): a policy deny, a person's deny and an expiry each call attribution.denied", async () => {
    const calls: string[] = [];
    const attribution = { allowed: async (_s: string, _c: string | undefined, _t: string, _i: unknown, p?: string) => void calls.push(`allowed ${p}`), denied: (s: string, p: string) => void calls.push(`denied ${s} ${p}`) };
    const deny: Rule = { id: "rm", effect: "deny", command: "tool:Bash(rm *)", layer: "local", source: "test", createdAt: 0 };
    const rules: RuleSource = { layers: () => ({ rules: [deny], projects: new Map() }) };
    // By policy.
    const policy = requests({ rules, attribution });
    await policy.r.handle(ctx("fake").c, req("Bash", { command: "rm -rf /" }, { providerId: "p1" }));
    expect(calls).toEqual(["denied S1 p1"]);
    // A card a person denies, and one that expires.
    for (const [status, decision] of [["answered", "deny"], ["expired", undefined]] as const) {
      calls.length = 0;
      const card = requests({ attribution });
      await card.r.handle(ctx("codex").c, req("Read", { file_path: "/data/x" }, { providerId: "p2" }));
      expect(card.r.waiting).toBe(1);
      await card.r.settle({ id: "A1", status, ...(decision === undefined ? {} : { decision, by: "console:owner" }) } as unknown as Approval);
      expect(calls, status).toEqual(["denied S1 p2"]);
    }
    // An allow opens (the fallback), never denies.
    calls.length = 0;
    const allowed = requests({ attribution });
    await allowed.r.handle(ctx("fake").c, req("Read", { file_path: "/data/x" }, { providerId: "p3" }));
    expect(calls).toEqual(["allowed p3"]);
  });

  test("remember_on_managed_card_refused: an answer with remember on a remember:false card is INVALID_REQUEST notRememberable", async () => {
    const adapter = FakeAdapter([{ turns: [[{ emit: [{ type: "turnCompleted", stopReason: "endTurn" }] }]] }]);
    const h = makeRuntime({ store, control }, adapter, { clock });
    cleanups.push(() => h.runtime.close());
    let wrote = 0;
    const approvals = new AgentApprovals({
      control,
      store,
      clock,
      opened: (s, a, node) => h.runtime.approvalOpened(s, a, node),
      approve: (id, decision, by) => h.runtime.approve(id, decision, {}, by),
      remember: () => {
        wrote++;
        throw new Error("no rule may be written");
      },
    });
    await h.runtime.boot();
    const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", prompt: "go" }, PEOPLE, META));
    await until(() => store.get(s.id)!.status === "idle", "idle");
    store.startRun(s.id, { trigger: "prompt" });
    const subject = { ...subjectOf({ command: "tool:shell(ls)", tag: "provider.request", payload: { command: "ls" }, rule: "sandbox.notEnforced", layer: "managed" }), remember: false as const };
    const asked = (await Effect.runPromise(approvals.ask(store.get(s.id)!, "provider", subject, "h1")))!;
    for (const scope of ["session", "projectLocal", "project"] as const) {
      const e = (await Effect.runPromise(Effect.flip(approvals.answer(asked.id, "allow", PERSON, scope)))) as FinError;
      expect(e, scope).toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "notRememberable" } });
    }
    expect(wrote).toBe(0);
    expect(store.approval(asked.id)!.status).toBe("open");
    const ok = await Effect.runPromise(approvals.answer(asked.id, "deny", PERSON));
    expect(ok.approval).toMatchObject({ status: "answered", decision: "deny" });
  });
});
