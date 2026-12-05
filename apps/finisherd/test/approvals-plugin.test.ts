// Approvals of kind `plugin` (sub-project 8G Task 5, Decision 5, OD3; agent spec §7.3): the
// server opens them (8L's publish, 8G's paid calls) with a subject it writes, showing the cost;
// they count against the open-card quotas; an opener may make them never rememberable; an
// `allow` is a one-time grant of exactly `(sessionId, kind, command, argsHash)`, the estimate in
// the hash; an agent with no session in a run gets `APPROVAL_REQUIRED`; cards are audited and
// journaled.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Approval, ApprovalCost, auditDetailsValid, type FinError, type Principal, type Session } from "@finisher/contracts";
import { Effect, Exit, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, argsHash, askPlugin, MAX_OPEN_PER_SESSION, type PluginApproval, type PluginCard, pluginCardOf, subjectOf } from "../src/agent/approvals/index.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { costSentence } from "../src/agent/console.ts";
import { AgentJournal, type JournalSink } from "../src/agent/journal.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { ASKED_KINDS } from "../src/agent/store-approvals.ts";
import type { AuditInput } from "../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";

const KEY = Buffer.alloc(32, 7);
const PERSON = { kind: "console", id: "owner" } as Principal;
const COST = { estimateMicros: 120_000, currency: "USD", basis: "catalog", maxCostMicros: 500_000 } as const;

let dir: string;
let control: ControlStore;
let clock: ReturnType<typeof manualClock>;
let store: AgentStore;
let approvals: AgentApprovals;
let audit: AuditInput[];
let remembered: string[];
let n = 0;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "approvals-plugin-"));
  clock = manualClock(Date.now());
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, dir, clock, systemIds(clock));
  audit = [];
  remembered = [];
  approvals = new AgentApprovals({
    control,
    store,
    clock,
    approve: (id, decision, by) => Effect.sync(() => ({ approval: store.answerApproval(id, decision, `${by.kind}:${by.id}`).approval })),
    remember: (a) => {
      remembered.push(a.id);
      return { rule: { id: "R1", layer: "local", effect: "allow", command: "x", source: "local", createdAt: 0 } as never, undo: () => {}, commit: () => {} };
    },
  });
});

afterEach(async () => {
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const newSession = (): NewSession => ({
  id: systemIds(clock).ulid(),
  projectId: "P1",
  harness: "builtin",
  provider: "openrouter",
  model: "anthropic/claude-sonnet-5.5",
  weights: "closed",
  role: "editor",
  mode: "draft",
  rootBranch: `agent/editor-${++n}`,
  base: { branch: "main", seq: 3 },
  budget: {},
  createdBy: { principal: { kind: "local", id: "local" } },
});

/** A session in `running`, as a harness's call finds it. */
async function running(): Promise<Session> {
  const s = await store.createSession(newSession());
  store.apply(s.id, { kind: "ready" });
  store.startRun(s.id, { trigger: "prompt", headAtStart: 3 });
  return store.get(s.id)!;
}

/** A paid call's card, as 8G's gate writes it (Task 14 opens it). */
const paid = (over: Partial<PluginCard> = {}): PluginCard => ({
  command: "plugin:@finisher/fal/gen:flux-schnell",
  rpc: "gen.run",
  rule: "default.plugin-gen",
  layer: "default",
  plugin: { id: "@finisher/fal", version: "1.0.0" },
  entry: "gen:fal/flux-schnell",
  args: { model: "flux-schnell", params: { prompt: "a red bicycle", count: 1 } },
  cost: COST,
  remember: false,
  ...over,
});

const agent = (s: Session): Principal => ({ kind: "agent", id: s.id }) as Principal;
const deps = () => ({ approvals, sessions: store, key: KEY, audit: { append: (e: AuditInput) => void audit.push(e) } });
const run = (p: Principal, card: PluginCard, idem = `idem-${++n}`) => Effect.runPromiseExit(askPlugin(deps(), p, card, idem));
const failure = (e: Exit.Exit<unknown, FinError>) => (Exit.isFailure(e) ? (Exit.findErrorOption(e) as { value: FinError }).value : undefined);
const value = <A>(e: Exit.Exit<A, FinError>): A => {
  if (Exit.isFailure(e)) throw new Error(`failed: ${JSON.stringify(failure(e) ?? e.cause)}`);
  return e.value;
};
const pendingId = (e: Exit.Exit<unknown, FinError>) => {
  const f = failure(e);
  expect(f?.code).toBe("APPROVAL_PENDING");
  return String((f!.details as { approval: string }).approval);
};
const answer = (id: string, decision: "allow" | "deny" = "allow") => Effect.runPromise(approvals.answer(id, decision, PERSON));

describe("approvals of kind plugin", () => {
  test("ask_accepts_plugin_kind: Approvals.ask opens a plugin card (8L's entry point), and askPlugin opens one for an agent in a run", async () => {
    const s = await running();
    const { subject, hash } = pluginCardOf(paid(), KEY);
    const asked = await Effect.runPromise(approvals.ask(s, "plugin", subject, hash));
    expect(asked).toMatchObject({ reused: false, approval: { kind: "plugin", status: "open", sessionId: s.id, argsHash: hash } });
    expect(store.get(s.id)!.status).toBe("waitingApproval");
    // The same request through the high-level entry point is the same card.
    const e = await run(agent(s), paid());
    expect(pendingId(e)).toBe(asked!.id);
    expect(failure(e)!.details).toMatchObject({ tag: "gen.run", command: "plugin:@finisher/fal/gen:flux-schnell", reused: true });
    // A plugin card's subject is the server's: one not written by pluginCardOf is refused.
    const rule = subjectOf({ command: "checkpoint", tag: "history.checkpoint", payload: { projectId: "P1", branch: "br1", name: "c" }, rule: "r1", layer: "local" });
    await expect(Effect.runPromise(approvals.ask(s, "plugin", rule, argsHash(KEY, rule)))).rejects.toThrow(/pluginCardOf/);
  });

  test("plugin_cards_count_against_quotas: plugin cards share the per-session quota with rule cards", async () => {
    expect(ASKED_KINDS).toContain("plugin");
    const s = await running();
    const rule = subjectOf({ command: "checkpoint", tag: "history.checkpoint", payload: { projectId: "P1", branch: "br1", name: "c" }, rule: "r1", layer: "local" });
    await Effect.runPromise(approvals.ask(s, "rule", rule, argsHash(KEY, rule)));
    for (let i = 1; i < MAX_OPEN_PER_SESSION; i++) pendingId(await run(agent(s), paid({ args: { model: "flux-schnell", params: { prompt: `p${i}` } } })));
    const refused = failure(await run(agent(s), paid({ args: { model: "flux-schnell", params: { prompt: "one too many" } } })));
    expect(refused).toMatchObject({ code: "APPROVAL_LIMIT", details: { open: 16, limit: 16, scope: "session" } });
    expect(store.approvals(s.id).filter((a) => a.kind === "plugin")).toHaveLength(MAX_OPEN_PER_SESSION - 1);
  });

  test("subject_server_written_with_cost: plugin, entry, arguments and cost on the card; its text shows the cost; money is integer micros", () => {
    const { subject } = pluginCardOf(paid(), KEY);
    expect(subject).toMatchObject({
      command: "plugin:@finisher/fal/gen:flux-schnell",
      rpc: "gen.run",
      rule: "default.plugin-gen",
      layer: "default",
      plugin: { id: "@finisher/fal", version: "1.0.0" },
      entry: "gen:fal/flux-schnell",
      args: { model: "flux-schnell", params: { prompt: "a red bicycle", count: 1 } },
      cost: COST,
      remember: false,
      rememberScopes: [],
      branches: [],
    });
    expect(subject.text).toContain("@finisher/fal 1.0.0");
    expect(subject.text).toContain("estimate 0.12 USD, at most 0.50 USD");
    // The cost schema is the contract's: integer micros, an ISO 4217 code.
    expect(Schema.decodeUnknownSync(ApprovalCost)(COST)).toEqual(COST);
    for (const bad of [{ ...COST, estimateMicros: 0.5 }, { ...COST, maxCostMicros: -1 }, { ...COST, currency: "usd" }, { ...COST, extra: 1 }]) {
      expect(() => pluginCardOf(paid({ cost: bad as never }), KEY)).toThrow(/cost/);
    }
    // An entry is `gen:` or `file:`; a command names its plugin.
    expect(() => pluginCardOf(paid({ entry: "net:x" }), KEY)).toThrow(/entry/);
    expect(() => pluginCardOf(paid({ command: "plugin:@acme/other/gen:x" }), KEY)).toThrow(/command/);
    // A publish card (8L) carries no cost.
    const publish = pluginCardOf(paid({ command: "plugin:@acme/pub/upload", rpc: "plugin.file.run", plugin: { id: "@acme/pub", version: "2.0.0" }, entry: "file:upload", args: { target: "t1" }, cost: undefined }), KEY);
    expect(publish.subject).not.toHaveProperty("cost");
    // The console's approve question names what the call may spend (a plugin card's cost only).
    expect(costSentence({ kind: "plugin", subject })).toBe(" The call may spend up to 0.50 USD (estimate 0.12 USD, from the catalog).");
    expect(costSentence({ kind: "plugin", subject: publish.subject })).toBe("");
    expect(costSentence({ kind: "rule", subject })).toBe("");
    expect(costSentence({ kind: "plugin", subject: { cost: { ...COST, estimateMicros: 0.5 } } })).toBe("");
  });

  test("never_remembered_when_opener_says_so: remember:false offers no scope and refuses an answer with remember (notRememberable); remember:true does not", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    expect(store.approval(id)!.subject).toMatchObject({ remember: false, rememberScopes: [] });
    const refused = await Effect.runPromiseExit(approvals.answer(id, "allow", PERSON, "session"));
    expect(failure(refused)).toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "notRememberable", approval: id } });
    expect(failure(refused)!.message).toMatch(/person's yes/);
    expect(store.approval(id)!.status).toBe("open");
    expect(remembered).toEqual([]);
    // An opener that allows it: the card offers scopes and the answer reaches `remember` (no `notARuleApproval`).
    const other = pendingId(await run(agent(s), paid({ command: "plugin:@finisher/fal/tidy", entry: "file:tidy", cost: undefined, remember: true })));
    expect((store.approval(other)!.subject as { rememberScopes: string[] }).rememberScopes.length).toBeGreaterThan(0);
    await Effect.runPromise(approvals.answer(other, "allow", PERSON, "session"));
    expect(remembered).toEqual([other]);
  });

  test("plugin_grant_one_time_and_exact: an allow lets exactly that call through once; undo gives it back", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    await answer(id);
    const granted = value(await run(agent(s), paid(), "call-1")) as Extract<PluginApproval, { kind: "granted" }>;
    expect(granted).toMatchObject({ kind: "granted", approval: id });
    // Used up: the same request asks again, on a new card.
    expect(pendingId(await run(agent(s), paid(), "call-2"))).not.toBe(id);
    // Given back (the handler failed before spending), the same call takes it again.
    await Effect.runPromise(granted.undo);
    expect(value(await run(agent(s), paid(), "call-1"))).toMatchObject({ kind: "granted", approval: id });
    // Other arguments, another session: no grant.
    const s2 = await running();
    const id2 = pendingId(await run(agent(s2), paid()));
    await answer(id2);
    expect(failure(await run(agent(s2), paid({ args: { model: "flux-schnell", params: { prompt: "a blue bicycle", count: 1 } } }))))!.toMatchObject({ code: "APPROVAL_PENDING" });
    expect(failure(await run(agent(s), paid({ plugin: { id: "@finisher/fal", version: "1.0.1" } }))))!.toMatchObject({ code: "APPROVAL_PENDING" });
    // A denied card grants nothing.
    const s3 = await running();
    const id3 = pendingId(await run(agent(s3), paid()));
    await answer(id3, "deny");
    expect(pendingId(await run(agent(s3), paid()))).not.toBe(id3);
  });

  test("rule_grant_never_satisfies_plugin_ask: grants are consumed by kind, and the kind is in the hash", async () => {
    const s = await running();
    const { subject, hash } = pluginCardOf(paid(), KEY);
    // A rule card with the plugin card's very command and hash, allowed.
    const ruled = await Effect.runPromise(approvals.ask(s, "rule", { ...subjectOf({ command: subject.command, tag: "gen.run", payload: {}, rule: "r1", layer: "local" }) }, hash));
    await answer(ruled!.id);
    expect(await Effect.runPromise(approvals.takeGrant(s.id, subject.command, hash, "i1", "plugin"))).toBeUndefined();
    expect(pendingId(await run(agent(s), paid()))).not.toBe(ruled!.id);
    // The reverse: a plugin allow is no rule grant.
    const s2 = await running();
    const id = pendingId(await run(agent(s2), paid()));
    await answer(id);
    expect(await Effect.runPromise(approvals.takeGrant(s2.id, subject.command, hash, "i2"))).toBeUndefined();
    expect(await Effect.runPromise(approvals.consumeGrant(s2.id, subject.command, hash, "i2"))).toBe(false);
    // The same request as a rule card hashes differently from its plugin card.
    expect(argsHash(KEY, subject)).not.toBe(hash);
  });

  test("changed_estimate_asks_again: another estimate, ceiling or basis is another card and no grant", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    expect(pendingId(await run(agent(s), paid({ cost: { ...COST, estimateMicros: 130_000 } })))).not.toBe(id);
    await answer(id);
    for (const cost of [{ ...COST, estimateMicros: 130_000 }, { ...COST, maxCostMicros: 600_000 }, { ...COST, basis: "plugin" }]) {
      expect(failure(await run(agent(s), paid({ cost }))))!.toMatchObject({ code: "APPROVAL_PENDING" });
    }
    expect(value(await run(agent(s), paid()))).toMatchObject({ kind: "granted", approval: id });
  });

  test("sessionless_agent_gets_approval_required: no session, no run, an MCP client or a plugin principal: refused, no card; a person needs none", async () => {
    const minted = { kind: "agent", id: "01JC0000000000000000000099" } as Principal;
    for (const p of [minted, { kind: "mcp", id: "m1" } as Principal, { kind: "plugin", id: "p1" } as Principal]) {
      const f = failure(await run(p, paid()));
      expect(f).toMatchObject({ code: "APPROVAL_REQUIRED", details: { tag: "gen.run" } });
      expect(f!.fix).toMatch(/No approval card holds this request/);
    }
    // A session with no run to wait in.
    const idle = await store.createSession(newSession());
    store.apply(idle.id, { kind: "ready" });
    expect(failure(await run(agent(store.get(idle.id)!), paid()))).toMatchObject({ code: "APPROVAL_REQUIRED" });
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM approvals").get()).toEqual({ n: 0 });
    for (const p of [PERSON, { kind: "local", id: "local" }, { kind: "device", id: "d1" }] as Principal[]) {
      expect(value(await run(p, paid()))).toEqual({ kind: "person" });
    }
  });

  test("plugin_card_audited_and_journaled: a pending row per card, a denied row without one, and agent.approval with kind plugin", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    await run({ kind: "agent", id: "01JC0000000000000000000099" } as Principal, paid());
    expect(audit.map((e) => [e.kind, e.outcome, e.code, e.details])).toEqual([
      ["auth.denied", "pending", "APPROVAL_PENDING", { rpc: "gen.run", rule: "ask", approval: id }],
      ["auth.denied", "denied", "APPROVAL_REQUIRED", { rpc: "gen.run", rule: "ask" }],
    ]);
    for (const e of audit) expect(auditDetailsValid(e.kind, e.details)).toBe(true);
    // No prompt, plugin text or cost in an audit row.
    expect(JSON.stringify(audit)).not.toMatch(/bicycle|flux|fal|120000/);
    // The answer is journaled with its kind.
    const sent: Array<{ kind: string; payload: Record<string, unknown> }> = [];
    const sink = {
      enabled: true,
      training: false,
      recordsProject: () => true,
      record: (kind: string, _kv: number, _ctx: string, payload: string) => void sent.push({ kind, payload: JSON.parse(payload) }),
      attachBlob: () => undefined,
    } as unknown as JournalSink;
    const journal = new AgentJournal({ diagnostics: sink, traces: { ...sink, enabled: false, training: false } as JournalSink, store, ids: systemIds(clock), clock });
    const answered: Approval = (await answer(id)).approval;
    journal.approval({ session: store.get(s.id)!, approval: answered });
    expect(sent.filter((e) => e.kind === "agent.approval").map((e) => e.payload)).toEqual([expect.objectContaining({ approvalId: id, kind: "plugin", decision: "allow", by: "user" })]);
  });
});
