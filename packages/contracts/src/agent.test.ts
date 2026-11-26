// The agent RPCs' schemas and scopes (plan 7A Task 2; spec §3.5).
import { Effect, Schema } from "effect";
import { RpcSchema } from "effect/rpc";
import { describe, expect, it } from "vitest";
import {
  AgentApprovalAnswerPayload,
  AgentApprovalWaitPayload,
  AgentSessionWaitPayload,
  AgentSessionRollbackPayload,
  SubagentNodePayload,
  APPROVAL_WAIT_MAX_MS,
  Approval,
  AgentSessionStartPayload,
  AgentSelfTryPayload,
  AgentWatchPayload,
  Node,
  Run,
  Session,
  KnownWatchItem,
  WATCH_ITEM_TYPES,
  WatchItem,
} from "./agent.ts";
import { AgentProjectTrustPayload, AgentProjectTrustSuccess, EXPECTED_ADOPT_MAX, AgentRulesListSuccess, AgentRulesLocalizePayload, AgentRulesLocalizeSuccess, AgentRulesRemovePayload, AgentRulesRemoveSuccess, ListedRule } from "./rules.ts";
import { AgentSavedPromptRunPayload, SavedPrompt } from "./saved-prompts.ts";
import { ProviderKey } from "./agent-admin.ts";
import { defaultScopes, PrincipalKind } from "./auth.ts";
import { RULE_WHO, type RuleWho } from "./principal-is.ts";
import { MINT_DEFAULT_SCOPES } from "./credentials.ts";
import { HistoryUndoPayload } from "./history.ts";
import { STREAM_RPCS } from "./stream-rpcs.ts";
import { FinRpcs } from "./rpc.ts";
import { needsConfirmation, requiredScopes, ruleOf, WRITE_RPCS } from "./scope-checks.ts";
import { HUMAN_ONLY, SCOPES } from "./scopes.ts";

const usage = { input: 10, output: 2, cacheRead: 100, cacheWrite: 0, reasoning: 1, moneyMicros: 42, costBasis: "reported", estimated: false } as const;
const session = {
  id: "s1",
  projectId: "p1",
  harness: "builtin",
  provider: "openrouter",
  model: "openai/gpt-oss-120b",
  weights: "open",
  role: "editor",
  mode: "draft",
  rootBranch: "agent/editor-1",
  base: { branch: "main", seq: 12 },
  status: "idle",
  credentialId: "s1",
  budget: { tokens: 2_000_000, moneyMicros: 10_000_000 },
  usage,
  createdBy: { principal: { kind: "console", id: "console" }, actor: { kind: "person", id: "u1" } },
  createdAt: 1_700_000_000_000,
  title: "Trim the intro",
} as const;
const run = { id: "r1", sessionId: "s1", seq: 1, trigger: "prompt", status: "completed", startedAt: 1, endedAt: 2, headAtStart: 12, stopReason: "endTurn", usage } as const;
const node = { id: "n1", runId: "r1", sessionId: "s1", seq: 3, kind: "toolCall", providerId: "call_1", callId: "c1", payload: { v: 2, kind: "fin", commands: [{ id: "view", name: "view", argv: ["view"] }], raw: { tool: "fin", input: { argv: ["view"] } } }, createdAt: 3 } as const;
const approval = {
  id: "a1",
  sessionId: "s1",
  kind: "rule",
  status: "answered",
  subject: { command: "render", args: { preset: "web" } },
  argsHash: "00ff",
  requestedAt: 1,
  expiresAt: 1_800_001,
  decision: "allow",
  by: "console:console",
  answeredAt: 5,
} as const;
const budget = { tokens: { limit: 100, used: 10 }, moneyMicros: { limit: 1000, used: 10 }, wallMs: { limit: 60_000, used: 5 } } as const;

const watchSamples: WatchItem[] = [
  { type: "nodeAdded", node },
  { type: "nodeAdded", node: { id: "n2", runId: "r1", sessionId: "s1", seq: 4, kind: "toolResult", blobRef: "ab".repeat(32), createdAt: 4 } },
  { type: "delta", runId: "r1", kind: "message", text: "Trim" },
  { type: "delta", runId: "r1", kind: "toolOutput", text: "{", callId: "c1" },
  { type: "statusChanged", status: "interrupted", reason: "BUDGET_EXCEEDED", runId: "r1" },
  { type: "statusChanged", status: "idle" },
  { type: "usageUpdated", runId: "r1", usage, session: usage, budget },
  { type: "approvalOpened", approval: { ...approval, status: "open" } },
];

const roundTrip = <S extends Schema.Codec<unknown, unknown>>(schema: S, value: S["Type"]) => {
  const wire = JSON.parse(JSON.stringify(Schema.encodeSync(schema as Schema.Codec<unknown, unknown, never, never>)(value)));
  expect(Schema.decodeUnknownSync(schema as Schema.Codec<unknown, unknown, never, never>)(wire)).toEqual(value);
};

describe("schemas", () => {
  it("round-trip every WatchItem variant", () => {
    for (const w of watchSamples) roundTrip(WatchItem, w);
    expect([...new Set(watchSamples.map((w) => w.type))].sort()).toEqual([...WATCH_ITEM_TYPES].sort());
    expect(KnownWatchItem.members.length).toBe(WATCH_ITEM_TYPES.length);
    // Results also keep an item of a newer type whole (D39, #322).
    expect(WatchItem.members.length).toBe(WATCH_ITEM_TYPES.length + 1);
  });

  it("round-trip Session, Run, Node and Approval", () => {
    roundTrip(Session, session);
    roundTrip(Session, { ...session, harness: "claudeCode", provider: "anthropic", weights: "closed", status: "ended", statusReason: "ended", endedAt: 9, parent: "s0" });
    // `plan` mode creates no branch.
    const { rootBranch: _root, ...plan } = session;
    roundTrip(Session, { ...plan, mode: "plan" });
    roundTrip(Run, run);
    roundTrip(Run, { ...run, status: "running" });
    roundTrip(Node, node);
    roundTrip(Approval, approval);
    const { decision: _d, by: _b, answeredAt: _a, ...open } = approval;
    roundTrip(Approval, { ...open, status: "open" });
  });

  it("refuse what the contract forbids", () => {
    const decode = (schema: Schema.Codec<unknown, unknown, never, never>, v: unknown) => () => Schema.decodeUnknownSync(schema)(v);
    expect(decode(KnownWatchItem as never, { type: "fork" })).toThrow();
    // What the server writes stays closed; results take an unknown delta kind (#611, agent-nodes.test.ts).
    expect(decode(KnownWatchItem as never, { type: "delta", runId: "r", kind: "plan", text: "x" })).toThrow();
    expect(decode(Session as never, { ...session, weights: "secret" })).toThrow();
    expect(decode(Session as never, { ...session, createdAt: -1 })).toThrow();
    expect(decode(Run as never, { ...run, status: "paused" })).toThrow();
    expect(decode(Approval as never, { ...approval, decision: "maybe" })).toThrow();
  });

  it("bound what a caller sends", () => {
    const start = (v: unknown) => () => Schema.decodeUnknownSync(AgentSessionStartPayload)(v);
    expect(start({ projectId: "p" })).not.toThrow();
    expect(start({ projectId: "p", harness: "builtin", provider: "local", model: "qwen3", mode: "plan", base: "main", budget: { tokens: 5 } })).not.toThrow();
    expect(start({ projectId: "p", provider: "anthropic" })).toThrow();
    expect(start({ projectId: "p", prompt: "" })).toThrow();
    expect(start({ projectId: "p", title: "x".repeat(201) })).toThrow();
    expect(start({ projectId: "p", attachments: Array.from({ length: 9 }, () => ({ type: "text", text: "x" })) })).toThrow();
    expect(start({})).toThrow();
    // Arch D42 (#306): a child joins its parent's root as a co-writer; a boolean only.
    expect(Schema.decodeUnknownSync(AgentSessionStartPayload)({ projectId: "p", role: "fixer", prompt: "b", coWriter: true })).toEqual({ projectId: "p", role: "fixer", prompt: "b", coWriter: true });
    expect(start({ projectId: "p", coWriter: false })).not.toThrow();
    expect(start({ projectId: "p", coWriter: "yes" })).toThrow();
    expect(Schema.decodeUnknownSync(AgentWatchPayload)({ sessionId: "s", fromNode: "n1" })).toEqual({ sessionId: "s", fromNode: "n1" });
    const tried = (v: unknown) => () => Schema.decodeUnknownSync(AgentSelfTryPayload)(v);
    for (const action of ["record", "setDefault", "clear"]) expect(tried({ action, branch: "try-1" })).not.toThrow();
    expect(tried({ action: "delete", branch: "try-1" })).toThrow();
    expect(tried({ action: "record" })).toThrow();
  });
});

const AGENT_RPCS = [
  "agent.session.start",
  "agent.session.prompt",
  "agent.session.steer",
  "agent.session.interrupt",
  "agent.session.resume",
  "agent.session.end",
  "agent.session.wait",
  "agent.session.rollback",
  "agent.session.list",
  "agent.session.get",
  "agent.session.delete",
  "agent.watch",
  "agent.approval.list",
  "agent.approval.answer",
  "agent.approval.wait",
  "agent.providers",
  "agent.self",
  "agent.self.try",
  "agent.context",
  "agent.note",
  "agent.guide",
  "agent.rules.list",
  "agent.rules.add",
  "agent.rules.remove",
  "agent.rules.localize",
  "agent.project.trust",
  "agent.savedPrompt.list",
  "agent.savedPrompt.run",
] as const;
type AgentTag = (typeof AGENT_RPCS)[number];

/** The owner's agent settings (Task 12, `agent-admin.ts`): rule and whether a change takes the challenge code. */
const ADMIN_RPCS = {
  "agent.key.set": { scopes: ["agent.admin"], confirmed: true },
  "agent.key.list": { scopes: ["agent.admin"], confirmed: false },
  "agent.key.remove": { scopes: ["agent.admin"], confirmed: true },
  "agent.local.set": { scopes: ["agent.admin"], confirmed: true },
  "agent.local.show": { scopes: ["agent.admin"], confirmed: false },
  "agent.local.test": { scopes: ["agent.admin"], confirmed: false },
  "agent.local.remove": { scopes: ["agent.admin"], confirmed: true },
  "agent.account.confirm": { scopes: ["agent.admin"], confirmed: true },
  // 7F Task 2: the hooks of every layer, a person's to read (no code: it changes nothing).
  "agent.hooks.list": { scopes: ["agent.admin"], confirmed: false },
  "training.closedTargets.get": { scopes: ["server.read"], confirmed: false },
  "training.closedTargets.set": { scopes: ["settings.admin"], confirmed: true },
} as const;

describe("the group", () => {
  it("holds exactly the agent RPCs of spec §3.5", () => {
    const admin = new Set<string>(Object.keys(ADMIN_RPCS));
    expect([...FinRpcs.requests.keys()].filter((t) => t.startsWith("agent.") && !admin.has(t)).sort()).toEqual([...AGENT_RPCS].sort());
  });

  it("the owner's agent settings are human-only, each change with the challenge code, no key in an answer", () => {
    for (const [tag, want] of Object.entries(ADMIN_RPCS) as [keyof typeof ADMIN_RPCS, (typeof ADMIN_RPCS)[keyof typeof ADMIN_RPCS]][]) {
      expect(ruleOf(tag).scopes, tag).toEqual(want.scopes);
      expect(needsConfirmation(tag, {}), tag).toBe(want.confirmed);
      expect(WRITE_RPCS.has(tag), tag).toBe(false);
    }
    // A stored key is named by its metadata only: no field can carry the key.
    expect(Object.keys(ProviderKey.fields).sort()).toEqual(["createdAt", "id", "label", "projectId", "provider"]);
    for (const s of ["agent.admin", "settings.admin"] as const) expect(HUMAN_ONLY.has(s)).toBe(true);
  });

  it("rpc_stats_excludes_streams: agent.watch is the one new stream", () => {
    expect(STREAM_RPCS).toContain("agent.watch");
    const streams = [...FinRpcs.requests].filter(([, rpc]) => RpcSchema.isStreamSchema(rpc.successSchema)).map(([tag]) => tag);
    expect(streams.filter((t) => t.startsWith("agent."))).toEqual(["agent.watch"]);
  });

  it("encodes a watch item through the stream's success schema", async () => {
    const success = FinRpcs.requests.get("agent.watch")!.successSchema;
    const item = RpcSchema.isStreamSchema(success) ? success.success : success;
    const encode = (v: unknown) => Effect.runPromise(Schema.encodeUnknownEffect(item as Schema.Codec<unknown, unknown, never, never>)(v));
    // The wire's names (#571): a node is `nodeInfo` with its session as `session`, the session's
    // usage `sessionUsage`; the rest is as stored.
    for (const w of watchSamples) expect(await encode(w)).toEqual(JSON.parse(JSON.stringify(Schema.encodeSync(WatchItem as Schema.Codec<unknown, unknown, never, never>)(w))));
    const added = (await encode(watchSamples[0])) as { nodeInfo: { session: string } };
    expect(added.nodeInfo.session).toBe("s1");
  });
});

const KINDS = PrincipalKind.literals;

/** Every agent RPC: its own scopes and who may call it (spec §3.5; plan 7A Task 2). */
const TABLE: Record<AgentTag, { scopes: string[]; only?: RuleWho; kinds?: string[]; confirmed?: boolean }> = {
  "agent.session.start": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.session.prompt": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.session.steer": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.session.interrupt": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  // 7B Decision 16 as amended (2026-11-13): a parent resumes a child it interrupted (stage 4).
  "agent.session.resume": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.session.end": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  // 7B Decision 16: a parent drives its own children (the stage-4 check); waits on them too.
  "agent.session.wait": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  // 7B Decision 23: a parent rolls back its own direct children (the stage-4 check).
  "agent.session.rollback": { scopes: ["agent.run"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.session.list": { scopes: ["agent.read"] },
  "agent.session.get": { scopes: ["agent.read"] },
  "agent.session.delete": { scopes: ["agent.admin"], only: "sessionDrivers", kinds: ["local", "console", "device"], confirmed: true },
  "agent.watch": { scopes: ["agent.read"] },
  "agent.approval.list": { scopes: ["agent.read"] },
  "agent.approval.answer": { scopes: ["agent.approve"], confirmed: true },
  // A session waits on its own cards (7B Task 5); people on any in reach.
  "agent.approval.wait": { scopes: ["agent.read"], only: "childDrivers", kinds: ["local", "console", "device", "agent"] },
  "agent.providers": { scopes: ["server.read"] },
  "agent.self": { scopes: ["project.read"], only: "sessionOwn", kinds: ["agent"] },
  "agent.self.try": { scopes: ["project.write"], only: "sessionOwn", kinds: ["agent"] },
  // 7G Task 6: any principal; a session sees its own (the handler's).
  "agent.context": { scopes: ["project.read"] },
  // 7G Task 7: a session's own; a person is the handler's `noSession`.
  "agent.note": { scopes: ["project.read"] },
  // 7G Task 8: anyone with the project's read reads the topics.
  "agent.guide": { scopes: ["project.read"] },
  "agent.rules.list": { scopes: ["agent.read"] },
  "agent.rules.add": { scopes: ["agent.admin"], only: "people", kinds: ["console", "device"], confirmed: true },
  "agent.rules.remove": { scopes: ["agent.admin"], only: "people", kinds: ["console", "device"], confirmed: true },
  "agent.rules.localize": { scopes: ["agent.admin"], only: "people", kinds: ["console", "device"], confirmed: true },
  "agent.project.trust": { scopes: ["agent.admin"], only: "people", kinds: ["console", "device"], confirmed: true },
  // Saved prompts (7B Task 10): anyone reads the list; a run is a person's (`SESSION_DRIVERS`).
  "agent.savedPrompt.list": { scopes: ["agent.read"] },
  "agent.savedPrompt.run": { scopes: ["agent.run", "project.read", "project.write"], only: "sessionDrivers", kinds: ["local", "console", "device"] },
};

describe("scopes", () => {
  it("every agent RPC has exactly the rule of the table", () => {
    for (const tag of AGENT_RPCS) {
      const rule = ruleOf(tag);
      const want = TABLE[tag];
      expect(rule.scopes, tag).toEqual(want.scopes);
      // Arch D53: a named rule predicate, admitting exactly the kinds the rule listed before it.
      expect(rule.only, tag).toEqual(want.only);
      expect(KINDS.filter((k) => rule.only === undefined || RULE_WHO[rule.only].test({ kind: k })), tag).toEqual(want.kinds ?? KINDS);
      if (rule.only !== undefined) expect(RULE_WHO[rule.only].kinds, tag).toEqual(want.kinds);
      // None writes through the store's guard: a session's branch is made by `branch.create`.
      expect(WRITE_RPCS.has(tag), tag).toBe(false);
      expect(rule.targets, tag).toBeUndefined();
      expect(rule.unconfirmed, tag).toBeUndefined();
    }
  });

  it("adds the four agent scopes, two of them human-only", () => {
    for (const s of ["agent.read", "agent.run", "agent.approve", "agent.admin"] as const) expect(SCOPES).toContain(s);
    expect([...HUMAN_ONLY].filter((s) => s.startsWith("agent."))).toEqual(["agent.approve", "agent.admin"]);
    // `fin` (local) drives and reads sessions; it never answers an approval or deletes one.
    const local = defaultScopes("local");
    expect(local).toContain("agent.run");
    expect(local).toContain("agent.read");
    expect(local).not.toContain("agent.approve");
    expect(local).not.toContain("agent.admin");
    expect(defaultScopes("console")).toEqual(SCOPES);
    // No credential is minted with an agent scope unless asked (Decision 15.3: no mode grants them in 7A).
    expect(MINT_DEFAULT_SCOPES.filter((s) => s.startsWith("agent."))).toEqual([]);
    expect(defaultScopes("agent")).toEqual([]);
  });

  it("answering an approval and deleting a session are human-only and confirmed", () => {
    for (const tag of AGENT_RPCS.filter((t) => TABLE[t].confirmed === true)) {
      expect(requiredScopes(tag, {}).some((s) => HUMAN_ONLY.has(s)), tag).toBe(true);
      expect(needsConfirmation(tag, {}), tag).toBe(true);
      const rpc = FinRpcs.requests.get(tag) as unknown as { payloadSchema: { fields?: Record<string, unknown> } };
      expect(Object.keys(rpc.payloadSchema.fields ?? {}), tag).toContain("challenge");
    }
    // Nothing else of the group needs a person.
    for (const tag of AGENT_RPCS.filter((t) => TABLE[t].confirmed !== true)) {
      expect(needsConfirmation(tag, { mode: "plan" }), tag).toBe(false);
    }
  });

  it("a start needs project.write unless the session is plan", () => {
    expect(requiredScopes("agent.session.start", { projectId: "p", mode: "plan" })).toEqual(["agent.run", "project.read"]);
    for (const payload of [{ projectId: "p" }, { projectId: "p", mode: "draft" }, { projectId: "p", mode: "auto" }]) {
      expect(requiredScopes("agent.session.start", payload), JSON.stringify(payload)).toEqual(["agent.run", "project.read", "project.write"]);
    }
  });
});

describe("agent.session.wait and the subagent node (7B Task 6)", () => {
  it("caps the wait at 90 s and 16 sessions", () => {
    const decode = Schema.decodeUnknownExit(AgentSessionWaitPayload);
    expect(decode({ ids: ["s1"], timeoutMs: 90_000 })._tag).toBe("Success");
    expect(decode({ ids: ["s1", "s2"], any: true, timeoutMs: 0 })._tag).toBe("Success");
    for (const bad of [{ ids: [], timeoutMs: 1 }, { ids: ["s1"], timeoutMs: 90_001 }, { ids: Array.from({ length: 17 }, (_, i) => `s${i}`), timeoutMs: 1 }]) {
      expect(decode(bad)._tag, JSON.stringify(bad).slice(0, 40)).toBe("Failure");
    }
  });

  it("a subagent node names the child, its status, branch and summary", () => {
    const decode = Schema.decodeUnknownExit(SubagentNodePayload);
    expect(decode({ child: "c1", status: "ended", reason: "briefDone", branch: "br3", summary: "done" })._tag).toBe("Success");
    expect(decode({ child: "c1", status: "gone" })._tag).toBe("Failure");
  });
});

describe("agent.session.rollback (7B Task 8)", () => {
  it("names a session and a run seq (0: before the first)", () => {
    const decode = Schema.decodeUnknownExit(AgentSessionRollbackPayload);
    expect(decode({ sessionId: "s1", toRun: 0 })._tag).toBe("Success");
    expect(decode({ sessionId: "s1", toRun: 2 })._tag).toBe("Success");
    for (const bad of [{ sessionId: "s1" }, { sessionId: "s1", toRun: -1 }, { sessionId: "s1", toRun: 1.5 }]) expect(decode(bad)._tag, JSON.stringify(bad)).toBe("Failure");
  });

  it("afterSeq is the rollback's own: history.undo's payload decodes without it", () => {
    const decoded = Schema.decodeUnknownSync(HistoryUndoPayload)({ projectId: "p", txId: "t", author: "a", branch: "b", afterSeq: 3 });
    expect(decoded).not.toHaveProperty("afterSeq");
    expect(decoded).toMatchObject({ branch: "b" });
  });
});

describe("agent.approval.wait and remember (7B Tasks 4 and 5)", () => {
  it("remember takes session, project and projectLocal", () => {
    const decode = Schema.decodeUnknownExit(AgentApprovalAnswerPayload);
    for (const remember of ["session", "project", "projectLocal"]) expect(decode({ id: "a1", decision: "allow", remember, challenge: "c" })._tag, remember).toBe("Success");
    expect(decode({ id: "a1", decision: "allow", remember: "forever", challenge: "c" })._tag).toBe("Failure");
  });

  it("caps the wait at 90 s", () => {
    const decode = Schema.decodeUnknownExit(AgentApprovalWaitPayload);
    expect(APPROVAL_WAIT_MAX_MS).toBe(90_000);
    expect(decode({ id: "a1", timeoutMs: 0 })._tag).toBe("Success");
    expect(decode({ id: "a1", timeoutMs: 90_000 })._tag).toBe("Success");
    for (const bad of [90_001, -1, 1.5, "10"]) expect(decode({ id: "a1", timeoutMs: bad })._tag, String(bad)).toBe("Failure");
  });
});

describe("saved prompts (7B Task 10)", () => {
  const decode = Schema.decodeUnknownExit(SavedPrompt);
  const base = { name: "make-shorts", title: "Make shorts", role: "clip-finder", mode: "draft", template: "Find {{count}}", params: [{ name: "count", type: "int", min: 1, max: 20, default: 5 }] };
  it("decodes the schema and refuses a stray field or a bad name, type or mode", () => {
    expect(decode(base)._tag).toBe("Success");
    expect(decode({ ...base, budget: { tokens: 1000 } })._tag).toBe("Success");
    for (const bad of [{ ...base, name: "Make Shorts" }, { ...base, mode: "yolo" }, { ...base, params: [{ name: "n", type: "float" }] }, { ...base, template: "" }, { ...base, params: [{ name: "Bad", type: "int" }] }]) {
      expect(decode(bad)._tag, JSON.stringify(bad).slice(0, 60)).toBe("Failure");
    }
  });
  it("a run names the project and prompt; params are whole numbers or text", () => {
    const run = Schema.decodeUnknownExit(AgentSavedPromptRunPayload);
    expect(run({ projectId: "p", name: "make-shorts", params: { count: 5, tone: "calm" } })._tag).toBe("Success");
    expect(run({ projectId: "p", name: "make-shorts", params: { count: 1.5 } })._tag).toBe("Failure");
    expect(run({ name: "make-shorts" })._tag).toBe("Failure");
  });
});

describe("host-path rules and agent.rules.localize (#672)", () => {
  const rule = { id: "r1", effect: "allow", command: "tool:Read(/data/a.txt)", layer: "project", source: "finisher.rules.json", createdAt: 0, applies: true };
  it("a listed rule may flag a host path as own or foreign, nothing else", () => {
    const decode = Schema.decodeUnknownExit(ListedRule);
    for (const hostPath of ["own", "foreign"]) expect(decode({ ...rule, hostPath })._tag, hostPath).toBe("Success");
    expect(decode(rule)._tag).toBe("Success");
    expect(decode({ ...rule, hostPath: "mine" })._tag).toBe("Failure");
    expect(Schema.decodeUnknownExit(AgentRulesListSuccess)({ rules: [{ ...rule, hostPath: "foreign" }] })._tag).toBe("Success");
  });
  it("a localize names its project, may be a dry run, and answers what moved, what stays foreign and the file's hash", () => {
    const payload = Schema.decodeUnknownExit(AgentRulesLocalizePayload);
    expect(payload({ projectId: "p", challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", dryRun: true })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedHash: `sha256:${"0".repeat(64)}`, challenge: "ABC123" })._tag).toBe("Success");
    for (const bad of [{}, { projectId: "p", dryRun: "yes" }, { projectId: "p", expectedHash: "abc" }]) expect(payload(bad)._tag, JSON.stringify(bad)).toBe("Failure");
    const success = Schema.decodeUnknownExit(AgentRulesLocalizeSuccess);
    const none = { untrusted: [], relocated: [] };
    expect(success({ movedRules: [{ ...rule, hostPath: "own" }], foreign: [], ...none, rulesHash: `sha256:${"0".repeat(64)}` })._tag).toBe("Success");
    expect(success({ movedRules: [], untrusted: [{ ...rule, applies: false, hostPath: "own" }], foreign: [], relocated: [], rulesHash: "none" })._tag).toBe("Success");
    expect(success({ movedRules: [], foreign: [], relocated: [], rulesHash: "none" })._tag).toBe("Failure");
    expect(success({ movedRules: [], foreign: [], ...none, rulesHash: "abc" })._tag).toBe("Failure");
  });
  it("a localize answers the remembered allows it relocated to finisher.remembered.json (#678)", () => {
    const success = Schema.decodeUnknownExit(AgentRulesLocalizeSuccess);
    const relocated = [{ ...rule, command: "checkpoint", remembered: true }];
    expect(success({ movedRules: [], untrusted: [], foreign: [], relocated, rulesHash: "none" })._tag).toBe("Success");
    expect(success({ movedRules: [], untrusted: [], foreign: [], rulesHash: "none" })._tag).toBe("Failure");
  });
  it("a localize may name its conflicts; a remove may name the project whose remembered file holds the rule (#678 review)", () => {
    const success = Schema.decodeUnknownExit(AgentRulesLocalizeSuccess);
    expect(success({ movedRules: [], untrusted: [], foreign: [], relocated: [], conflicted: [{ ...rule, command: "checkpoint" }], rulesHash: "none" })._tag).toBe("Success");
    const remove = Schema.decodeUnknownExit(AgentRulesRemovePayload);
    expect(remove({ id: "r1" })._tag).toBe("Success");
    expect(remove({ id: "r1", projectId: "p", challenge: "ABC123" })._tag).toBe("Success");
    expect(remove({ id: "r1", projectId: 3 })._tag).toBe("Failure");
    const removed = Schema.decodeUnknownExit(AgentRulesRemoveSuccess);
    expect(removed({ removed: false, forgotten: true })._tag).toBe("Success");
    expect(removed({ removed: true })._tag).toBe("Success");
    const payload = Schema.decodeUnknownExit(AgentRulesLocalizePayload);
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: `sha256:${"0".repeat(64)}`, challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedRememberedHash: "abc" })._tag).toBe("Failure");
    expect(success({ movedRules: [], untrusted: [], foreign: [], relocated: [], rulesHash: "none", rememberedHash: "none" })._tag).toBe("Success");
  });
  it("a listing names what of finisher.remembered.json is skipped: an entry, or the whole file (#678)", () => {
    const list = Schema.decodeUnknownExit(AgentRulesListSuccess);
    expect(list({ rules: [], rememberedSkipped: [{ id: "g", reason: "notExact" }, { id: "#3", reason: "invalid" }, { reason: "unknownVersion" }] })._tag).toBe("Success");
    for (const reason of ["unreadable", "notRules", "conflicted"]) expect(list({ rules: [], rememberedSkipped: [{ reason }] })._tag, reason).toBe("Success");
    expect(list({ rules: [], rememberedSkipped: [{ id: "g", reason: "glob" }] })._tag).toBe("Failure");
  });
  it("a refusedSegment entry carries its effect (allow or deny) and its portable-shaped command (#751)", () => {
    const list = Schema.decodeUnknownExit(AgentRulesListSuccess);
    for (const effect of ["allow", "deny"]) {
      for (const command of ["tool:Read(${project}/a:b)", "tool:Read(${project}/docs/NUL.txt)"]) {
        expect(list({ rules: [], rememberedSkipped: [{ id: "x", reason: "refusedSegment", effect, command }] })._tag, `${effect} ${command}`).toBe("Success");
      }
    }
    for (const bad of [
      { id: "x", reason: "refusedSegment" },
      { id: "x", reason: "refusedSegment", effect: "ask", command: "tool:Read(${project}/a:b)" },
      { id: "x", reason: "refusedSegment", effect: "deny", command: "tool:Read(/data/a:b)" },
      { id: "x", reason: "refusedSegment", effect: "deny", command: `tool:Read(\${project}/${"a".repeat(200)})` },
      { reason: "refusedSegment", effect: "deny", command: "tool:Read(${project}/a:b)" },
    ]) {
      expect(list({ rules: [], rememberedSkipped: [bad] })._tag, JSON.stringify(bad)).toBe("Failure");
    }
  });
  it("a localize is confirmed, except a dry run (it changes nothing)", () => {
    expect(needsConfirmation("agent.rules.localize", { projectId: "p" })).toBe(true);
    expect(needsConfirmation("agent.rules.localize", { projectId: "p", dryRun: false })).toBe(true);
    expect(needsConfirmation("agent.rules.localize", { projectId: "p", dryRun: true })).toBe(false);
    expect(requiredScopes("agent.rules.localize", { projectId: "p", dryRun: true })).toEqual(["agent.admin"]);
  });
});

describe("adoption at trust (#687 P2)", () => {
  const rule = { id: "r1", effect: "allow", command: "checkpoint", layer: "project", source: "finisher.remembered.json", createdAt: 0, applies: true };
  const H = `sha256:${"0".repeat(64)}`;
  it("a listed rule may be adoptable, adopted (with remembered) or declined; the listing gives the remembered file's hash", () => {
    const decode = Schema.decodeUnknownExit(ListedRule);
    for (const extra of [{ adoptable: true }, { remembered: true, origin: "adopt" }, { declined: true }, { command: "tool:Read(${project}/a.md)", adoptable: true }]) expect(decode({ ...rule, ...extra })._tag, JSON.stringify(extra)).toBe("Success");
    for (const bad of [{ adoptable: false }, { origin: "remember" }, { origin: "other" }, { declined: false }]) expect(decode({ ...rule, ...bad })._tag, JSON.stringify(bad)).toBe("Failure");
    const list = Schema.decodeUnknownExit(AgentRulesListSuccess);
    for (const rememberedHash of [H, "none"]) expect(list({ rules: [], rememberedHash })._tag).toBe("Success");
    expect(list({ rules: [], rememberedHash: "abc" })._tag).toBe("Failure");
  });
  it("a trust may bind the remembered file; an old client's payload (no hash) still decodes; the answer counts what it adopted", () => {
    const payload = Schema.decodeUnknownExit(AgentProjectTrustPayload);
    expect(payload({ projectId: "p", expectedHash: "none", challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: "abc" })._tag).toBe("Failure");
    // The ids shown as adopted: each a rule id, at most EXPECTED_ADOPT_MAX of them.
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, expectedAdopt: ["a", "b"], challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, expectedAdopt: [""], challenge: "ABC123" })._tag).toBe("Failure");
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, expectedAdopt: ["x".repeat(129)], challenge: "ABC123" })._tag).toBe("Failure");
    const ids = (n: number) => Array.from({ length: n }, (_, i) => `r${i}`);
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, expectedAdopt: ids(EXPECTED_ADOPT_MAX), challenge: "ABC123" })._tag).toBe("Success");
    expect(payload({ projectId: "p", expectedHash: "none", expectedRememberedHash: H, expectedAdopt: ids(EXPECTED_ADOPT_MAX + 1), challenge: "ABC123" })._tag).toBe("Failure");
    const success = Schema.decodeUnknownExit(AgentProjectTrustSuccess);
    expect(success({ projectId: "p", rulesHash: "none", rulesTotal: 0, trustedAt: 1, adoptedTotal: 2, rememberedHash: H })._tag).toBe("Success");
    // An older server's answer: neither.
    expect(success({ projectId: "p", rulesHash: "none", rulesTotal: 0, trustedAt: 1 })._tag).toBe("Success");
    expect(success({ projectId: "p", rulesHash: "none", rulesTotal: 0, trustedAt: 1, adoptedTotal: -1 })._tag).toBe("Failure");
  });
  it("removing an adopted rule without its project declines it on this server", () => {
    const removed = Schema.decodeUnknownExit(AgentRulesRemoveSuccess);
    expect(removed({ removed: false, declined: true })._tag).toBe("Success");
    expect(removed({ removed: false, declined: false })._tag).toBe("Failure");
  });
});
