// Approvals of kind `plugin` (sub-project 8G Task 5, Decision 5, OD3; agent spec §7.3): the
// server opens them (8L's publish, 8G's paid calls) with a subject it writes, showing the cost;
// they count against the open-card quotas; they are never rememberable; an `allow` is a one-time
// grant of exactly `(sessionId, kind, command, argsHash)`, the estimate in the hash; an agent with
// no session in a run, or a person's key from an agent's process, gets `APPROVAL_REQUIRED`; cards
// are audited and journaled.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ApprovalCost, auditDetailsValid, type FinError, type Principal, type Session } from "@finisher/contracts";
import { Effect, Exit, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, argsHash, askPlugin, MAX_OPEN_PER_SESSION, type PluginApproval, type PluginCard, pluginCardOf, RULE_APPROVAL_TTL_MS, subjectOf } from "../src/agent/approvals/index.ts";
import type { AgentProcess } from "../src/chain/authorize.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { pluginSentence } from "../src/agent/console.ts";
import { FakeAdapter } from "../src/agent/fake.ts";
import { AgentJournal, type JournalSink } from "../src/agent/journal.ts";
import type { Runtime } from "../src/agent/runtime.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { ASKED_KINDS } from "../src/agent/store-approvals.ts";
import type { AuditInput } from "../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { HOOK_MINTER } from "../src/hooks/credential.ts";
import { CONSOLE, LOCAL } from "../src/principal.ts";
import { rememberable, scopesOf } from "../src/agent/remember-scopes.ts";
import { makeRuntime } from "./support/runtime-doubles.ts";

const KEY = Buffer.alloc(32, 7);
/** The server's own principals: `fin` (`local`, `human: false`, the owner's subject) and the console. */
const PERSON = CONSOLE;
/** A paired app's principal, as `device` credentials prove it (a person, the owner's subject). */
const DEVICE = { kind: "device", id: "d1", scopes: [], projects: "*", branches: "*", human: true, subject: "owner" } as Principal;
/** The chain's origin of a person at their own terminal (`personPresent`: no agent ancestor). */
const PRESENT: AgentProcess = () => undefined;
const COST = { estimateMicros: 120_000, currency: "USD", basis: "catalog", maxCostMicros: 500_000 } as const;

let dir: string;
let control: ControlStore;
let clock: ReturnType<typeof manualClock>;
let store: AgentStore;
let runtime: Runtime;
let approvals: AgentApprovals;
let audit: AuditInput[];
let journaled: Array<{ kind: string; payload: Record<string, unknown> }>;
let remembered: string[];
let n = 0;

beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), "approvals-plugin-"));
  clock = manualClock(Date.now());
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, dir, clock, systemIds(clock));
  audit = [];
  remembered = [];
  journaled = [];
  // The journal's sink records what `agent.approval` sends; the runtime writes it (`Runtime.approve`).
  const sink = {
    enabled: true,
    training: false,
    recordsProject: () => true,
    record: (kind: string, _kv: number, _ctx: string, payload: string) => void journaled.push({ kind, payload: JSON.parse(payload) }),
    attachBlob: () => undefined,
  } as unknown as JournalSink;
  const journal = new AgentJournal({ diagnostics: sink, traces: { ...sink, enabled: false, training: false } as JournalSink, store, ids: systemIds(clock), clock });
  // No session is started through the runtime here: the adapter is never opened.
  runtime = makeRuntime({ store, control }, FakeAdapter([{ turns: [] }]), { clock, journal }).runtime;
  await runtime.boot();
  approvals = new AgentApprovals({
    control,
    store,
    clock,
    // As `wiring.ts` answers a card: through the runtime (the journal, the watchers).
    approve: (id, decision, by) => runtime.approve(id, decision, {}, by),
    remember: (a) => {
      remembered.push(a.id);
      return { rule: { id: "R1", layer: "local", effect: "allow", command: "x", source: "local", createdAt: 0 } as never, undo: () => {}, commit: () => {} };
    },
  });
});

afterEach(async () => {
  await runtime?.close();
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
const run = (p: Principal, card: PluginCard, idem = `idem-${++n}`, origin: AgentProcess | undefined = PRESENT) => Effect.runPromiseExit(askPlugin(deps(), p, origin, card, idem));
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
const cardCount = () => (control.db.prepare("SELECT COUNT(*) AS n FROM approvals").get() as { n: number }).n;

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
    // Only a subject and hash pluginCardOf wrote together open a plugin card: not a rule card's,
    // not a copy of a plugin card's, not a plugin card's under another hash.
    const rule = subjectOf({ command: "checkpoint", tag: "history.checkpoint", payload: { projectId: "P1", branch: "br1", name: "c" }, rule: "r1", layer: "local" });
    await expect(Effect.runPromise(approvals.ask(s, "plugin", rule, argsHash(KEY, rule)))).rejects.toThrow(/pluginCardOf/);
    await expect(Effect.runPromise(approvals.ask(s, "plugin", { ...subject }, hash))).rejects.toThrow(/pluginCardOf/);
    const other = pluginCardOf(paid({ cost: { ...COST, estimateMicros: 1 } }), KEY);
    await expect(Effect.runPromise(approvals.ask(s, "plugin", subject, other.hash))).rejects.toThrow(/pluginCardOf/);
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

  test("subject_server_written_with_cost: plugin, entry, arguments and cost on the card; its text shows the estimate and the caller's ceiling; money is integer micros", () => {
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
    // The ceiling is the caller's, not a cap on the charge (Decision 8): never worded "at most".
    expect(subject.text).toContain("estimate 0.12 USD, caller's ceiling 0.50 USD");
    expect(subject.text).not.toMatch(/at most|up to/);
    // The cost schema is the contract's: integer micros, an ISO 4217 code.
    expect(Schema.decodeUnknownSync(ApprovalCost)(COST)).toEqual(COST);
    for (const bad of [{ ...COST, estimateMicros: 0.5 }, { ...COST, maxCostMicros: -1 }, { ...COST, currency: "usd" }, { ...COST, extra: 1 }]) {
      expect(() => pluginCardOf(paid({ cost: bad as never }), KEY)).toThrow(/cost/);
    }
    // An entry is `gen:` or `file:` and token characters; a command names its plugin, in tokens too.
    for (const entry of ["net:x", "gen:fal/flux\u001b[2J", "gen:fal/‮flux", "gen:fal flux", "gen:"]) expect(() => pluginCardOf(paid({ entry }), KEY)).toThrow(/entry/);
    expect(pluginCardOf(paid({ entry: "gen:openrouter/anthropic/claude-sonnet-5.5:free" }), KEY).subject.entry).toBe("gen:openrouter/anthropic/claude-sonnet-5.5:free");
    for (const command of ["plugin:@acme/other/gen:x", "plugin:@finisher/fal/gen:‮flux", "plugin:@finisher/fal/gen:a\u0007"]) expect(() => pluginCardOf(paid({ command }), KEY)).toThrow(/command/);
    // Arguments are plain JSON: what would hash as something else is refused, never a card.
    for (const args of [{ when: new Date(0) }, { m: new Map([["a", 1]]) }, { s: new Set([1]) }, { n: Number.NaN }, { f: () => 1 }, { b: 1n }, [undefined]]) {
      expect(() => pluginCardOf(paid({ args }), KEY)).toThrow(/plain JSON/);
    }
    // A publish card (8L) carries no cost.
    const publish = pluginCardOf(paid({ command: "plugin:@acme/pub/upload", rpc: "plugin.file.run", plugin: { id: "@acme/pub", version: "2.0.0" }, entry: "file:upload", args: { target: "t1" }, cost: undefined }), KEY);
    expect(publish.subject).not.toHaveProperty("cost");
    // The console's approve question names what the card is for and, for a paid call, its estimate and the caller's ceiling.
    expect(pluginSentence({ kind: "plugin", subject })).toBe(` It is for: ${subject.text}. Its estimate is 0.12 USD (from the catalog); the caller's ceiling is 0.50 USD, and a provider's charge above it is still paid.`);
    expect(pluginSentence({ kind: "plugin", subject: publish.subject })).toBe(` It is for: ${publish.subject.text}.`);
    expect(pluginSentence({ kind: "plugin", subject: { plugin: { id: "@acme/pub", version: "2.0.0" }, entry: "file:upload" } })).toBe(" It is for: @acme/pub 2.0.0 file:upload.");
    expect(pluginSentence({ kind: "rule", subject })).toBe("");
    expect(pluginSentence({ kind: "plugin", subject: { text: "x", cost: { ...COST, estimateMicros: 0.5 } } })).toBe(" It is for: x.");
  });

  test("never_remembered (OD3): no scope offered, an answer with remember is notRememberable, and an opener cannot make a card rememberable", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    expect(store.approval(id)!.subject).toMatchObject({ remember: false, rememberScopes: [] });
    const refused = await Effect.runPromiseExit(approvals.answer(id, "allow", PERSON, "session"));
    expect(failure(refused)).toMatchObject({ code: "INVALID_REQUEST", details: { field: "remember", reason: "notRememberable", approval: id } });
    expect(failure(refused)!.message).toMatch(/person's yes/);
    expect(store.approval(id)!.status).toBe("open");
    expect(remembered).toEqual([]);
    // `remember` is `false` by type; an opener that says otherwise is a bug, refused before any card.
    expect(() => pluginCardOf(paid({ remember: true as never }), KEY)).toThrow(/never rememberable.*person's yes/);
    expect(() => pluginCardOf(paid({ remember: true as never, cost: undefined, command: "plugin:@finisher/fal/tidy", entry: "file:tidy" }), KEY)).toThrow(/never rememberable/);
    await expect(Effect.runPromise(askPlugin(deps(), agent(s), PRESENT, paid({ remember: true as never }), "i"))).rejects.toThrow(/never rememberable/);
    expect(store.approvals(s.id)).toHaveLength(1);
    // Whatever a stored plugin card's subject says, it offers no remember.
    const subject = { command: "plugin:@finisher/fal/tidy", rpc: "plugin.file.run" };
    expect(rememberable({ kind: "plugin", subject })).toBe(false);
    expect(scopesOf({ kind: "plugin", subject })).toEqual([]);
    expect(rememberable({ kind: "rule", subject })).toBe(true);
  });

  test("plugin_grant_one_time_and_exact: an allow lets exactly that call through once; undo gives it back; a retry under a new idemKey is the same call", async () => {
    const s = await running();
    // The opener passes the request's arguments, its idempotency key and txId among them: dropped.
    const call = (idemKey: string) => paid({ args: { model: "flux-schnell", params: { prompt: "a red bicycle", count: 1 }, idemKey, txId: `tx-${idemKey}` } });
    const id = pendingId(await run(agent(s), call("k1")));
    expect(store.approval(id)!.subject).not.toHaveProperty("args.idemKey");
    await answer(id);
    const granted = value(await run(agent(s), call("k2"), "call-1")) as Extract<PluginApproval, { kind: "granted" }>;
    expect(granted).toMatchObject({ kind: "granted", approval: id });
    // Used up: the same request asks again, on a new card.
    expect(pendingId(await run(agent(s), paid(), "call-2"))).not.toBe(id);
    // Given back (the handler failed before spending), the same call takes it again.
    await Effect.runPromise(granted.undo);
    expect(value(await run(agent(s), paid(), "call-1"))).toMatchObject({ kind: "granted", approval: id });
    // Another session's allow, other arguments, another version: no grant for them.
    const s2 = await running();
    const id2 = pendingId(await run(agent(s2), paid()));
    await answer(id2);
    expect(failure(await run(agent(s2), paid({ args: { model: "flux-schnell", params: { prompt: "a blue bicycle", count: 1 } } }))))!.toMatchObject({ code: "APPROVAL_PENDING" });
    expect(failure(await run(agent(s2), paid({ plugin: { id: "@finisher/fal", version: "1.0.1" } }))))!.toMatchObject({ code: "APPROVAL_PENDING" });
    // A denied card grants nothing.
    const s3 = await running();
    const id3 = pendingId(await run(agent(s3), paid()));
    await answer(id3, "deny");
    expect(pendingId(await run(agent(s3), paid()))).not.toBe(id3);
  });

  test("plugin_grant_expires_with_its_card: an allow not used before the card's deadline grants nothing after it", async () => {
    const s = await running();
    const id = pendingId(await run(agent(s), paid()));
    await answer(id);
    clock.advance(RULE_APPROVAL_TTL_MS + 1);
    const { hash } = pluginCardOf(paid(), KEY);
    expect(await Effect.runPromise(approvals.takeGrant(s.id, paid().command, hash, "late", "plugin"))).toBeUndefined();
    expect(pendingId(await run(agent(s), paid()))).not.toBe(id);
  });

  test("card_args_steady: nested idemKey and txId stay in the hash; the subject is a frozen deep copy the opener cannot change", async () => {
    // Only the top-level volatile keys go: a nested one is the call's own data.
    const nested = (k: string) => paid({ args: { model: "flux-schnell", params: { prompt: "p", idemKey: k, txId: k } } });
    const [a, b] = [pluginCardOf(nested("a"), KEY), pluginCardOf(nested("b"), KEY)];
    expect(a.hash).not.toBe(b.hash);
    expect(a.subject.args).toEqual({ model: "flux-schnell", params: { prompt: "p", idemKey: "a", txId: "a" } });
    // The opener changes its own object after the card is written: neither the card nor what is stored changes.
    const s = await running();
    const args = { model: "flux-schnell", params: { prompt: "a red bicycle", count: 1 } };
    const { subject, hash } = pluginCardOf(paid({ args }), KEY);
    args.params.prompt = "something else";
    expect(Object.isFrozen(subject) && Object.isFrozen(subject.args) && Object.isFrozen((subject.args as typeof args).params)).toBe(true);
    expect(() => {
      (subject.args as typeof args).params.prompt = "x";
    }).toThrow(TypeError);
    const asked = await Effect.runPromise(approvals.ask(s, "plugin", subject, hash));
    expect(store.approval(asked!.id)!.subject).toMatchObject({ args: { params: { prompt: "a red bicycle" } } });
    expect(hash).toBe(pluginCardOf(paid(), KEY).hash);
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

  test("sessionless_agent_gets_approval_required: no session, no run, an MCP client or a plugin principal: refused, no card; a present person needs none", async () => {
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
    expect(cardCount()).toBe(0);
    // `fin` from the owner's own terminal (OD1: `fin gen run` is a person's call) is a person
    // although `LOCAL.human` is false; the console and the app are, by `personPresent`.
    for (const p of [CONSOLE, LOCAL, DEVICE]) {
      expect(value(await run(p, paid()))).toEqual({ kind: "person" });
    }
    // The server's own `local` principals carry no subject: never a person, wherever they call from.
    expect(failure(await run(HOOK_MINTER, paid()))).toMatchObject({ code: "APPROVAL_REQUIRED" });
    expect(cardCount()).toBe(0);
    // A person's call is checked as any other: a bad card is its opener's bug, refused first.
    await expect(Effect.runPromise(askPlugin(deps(), PERSON, PRESENT, paid({ entry: "net:x" }), "i"))).rejects.toThrow(/entry/);
  });

  test("person_key_from_agent_process: console.key or local.key read by an agent's process, or no origin to ask, is no person: APPROVAL_REQUIRED, audited, no card", async () => {
    const s = await running();
    const fromAgent: AgentProcess = () => ({ session: s.id });
    for (const p of [CONSOLE, LOCAL, DEVICE]) {
      for (const origin of [fromAgent, undefined]) {
        // `askPlugin` itself: `run`'s default origin would stand in for `undefined`.
        const f = failure(await Effect.runPromiseExit(askPlugin(deps(), p, origin, paid(), `i-${++n}`)));
        expect(f).toMatchObject({ code: "APPROVAL_REQUIRED", details: { tag: "gen.run" } });
      }
    }
    expect(cardCount()).toBe(0);
    expect(audit).toHaveLength(6);
    for (const e of audit) expect([e.kind, e.outcome, e.code, e.details]).toEqual(["auth.denied", "denied", "APPROVAL_REQUIRED", { rpc: "gen.run", rule: "ask" }]);
    // With the session's card allowed, the person's key from its process still passes nothing and
    // uses nothing: the grant stays for the agent's own call, which consumes it.
    const id = pendingId(await run(agent(s), paid()));
    await answer(id);
    for (const p of [CONSOLE, LOCAL]) expect(failure(await run(p, paid(), "k", fromAgent))).toMatchObject({ code: "APPROVAL_REQUIRED" });
    expect(value(await run(agent(s), paid()))).toMatchObject({ kind: "granted", approval: id });
    expect(failure(await run(agent(s), paid()))).toMatchObject({ code: "APPROVAL_PENDING" });
  });

  test("plugin_card_audited_and_journaled: a pending row per card, a denied row without one, and agent.approval with kind plugin from Runtime.approve", async () => {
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
    // The answer goes through the runtime, which journals it with its kind.
    expect(journaled.filter((e) => e.kind === "agent.approval")).toEqual([]);
    const answered = await answer(id);
    expect(answered.approval).toMatchObject({ id, kind: "plugin", status: "answered", decision: "allow" });
    expect(journaled.filter((e) => e.kind === "agent.approval").map((e) => e.payload)).toEqual([expect.objectContaining({ approvalId: id, kind: "plugin", decision: "allow", by: "user" })]);
  });
});
