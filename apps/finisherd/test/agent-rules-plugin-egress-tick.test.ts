// `default.plugin-egress` and the "agents may call this plugin unasked" tick (8J Task 4 review,
// round 3, #877). One invariant: the egress ask is satisfied only by the plugin's tick now, or by
// an approval given for egress and bound to the tick state it was given under.
// - The egress ask has its own card (round 4); only that card binds a remembered allow to the
//   plugin's version, egress and tick epoch; setting or clearing the tick since leaves it lifting
//   nothing.
// - A pending card and a one-time grant are matched by a hash that covers the asked rules and the
//   tick epoch: neither survives the tick being cleared.
// - The tick exempts a plugin from `default.plugin-egress` alone; every other `pluginHolds` rule
//   matches a ticked plugin by its holdings.
// - The stage gate runs again at the library write, for the principal the chain carried, and
//   records the agent as the enabler of a stage it may turn on.
// - A cold analyzer's retry across a version update is `CONFLICT {reason: pluginChanged}`.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Approval, type FinError, SCOPES, type JobOwner, type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import type { AnalyzerContribution } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, agentAsk } from "../src/agent/approvals/index.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { grantPort } from "../src/agent/grant-port.ts";
import { rememberNow } from "../src/agent/remember.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import type { PluginRecord, PluginRecords } from "../src/agent/rules-plugin-holds.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import type { AnalyzerRow } from "../src/analysis/choose.ts";
import { libraryRefusal, libraryStageGate } from "../src/analysis/stage-gate.ts";
import { stageNameOf } from "../src/analysis/stage-name.ts";
import { withChain } from "../src/chain/chain.ts";
import type { PolicyInput, PolicyRule } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { Connections } from "../src/connections.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { ANALYZE_KIND } from "../src/jobs/kinds/analyze.ts";
import { addLibrary } from "../src/library/admin.ts";
import { isPersonEnabler } from "../src/library/stage-enablers.ts";
import { stageHold } from "../src/library/stage-hold.ts";
import { libraryHandlers } from "../src/library/rpc.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { closeColdRigs, coldRig, GRANTS, ID as PROBE, VERSION } from "./support/plugin-cold-rig.ts";
import { closeLiveRigs, liveRig, liveRoots } from "./library/support/live.ts";
import { tree } from "./library/support/kinds.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const P = "01P";
const NET = "@acme/net";
const FETCH = `plugin:${NET}/fetch`;
const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_p, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
const KEY = Buffer.alloc(32, 7);

let dir: string;
let control: ControlStore;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "egress-tick-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
});
afterEach(async () => {
  await control.close();
  rmSync(dir, { recursive: true, force: true });
  await closeColdRigs();
  await closeLiveRigs();
});

/** A running agent session, the production layers over a local ask of the plugin's command, and the net plugin ticked or not. */
async function world(ticked: boolean) {
  const clock = manualClock(Date.now());
  const tables = new PluginTables(control);
  tables.addPlugin({ id: NET, version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked: ticked, installedBy: "console:console", installedAt: 0 });
  tables.setGrants(NET, "1.0.0", [JSON.stringify({ perm: "net", origins: ["https://a.example"] })], "console:console", 0);
  const agents = new AgentStore(control, dir, clock, systemIds(clock));
  const approvals = new AgentApprovals({ control, store: agents, clock, approve: (id, decision, by) => Effect.sync(() => ({ approval: agents.answerApproval(id, decision, `${by.kind}:${by.id}`).approval })) });
  const ids = systemIds(clock);
  const fresh: NewSession = { id: ids.ulid(), projectId: P, harness: "builtin", provider: "openrouter", model: "anthropic/claude-sonnet-5.5", weights: "closed", role: "editor", mode: "draft", rootBranch: `agent/editor-${ids.ulid()}`, base: { branch: "main", seq: 3 }, budget: {}, createdBy: { principal: { kind: "local", id: "local" } } };
  const s = await agents.createSession(fresh);
  agents.apply(s.id, { kind: "ready" });
  agents.startRun(s.id, { trigger: "prompt", headAtStart: 3 });
  const ruleStore = new RuleStore(control.db);
  // An ordinary ask of the plugin's command, in a higher layer than the default one.
  ruleStore.add({ id: "local.fetch", effect: "ask", command: FETCH, projectId: P, source: "agent.rules.add", createdAt: 0 });
  const layers = new LayeredRules({ serverData: dir, store: ruleStore, roles: BUNDLED_ROLES, dirOf: () => undefined });
  const policy = commandRules(layers, agents, { plugins: pluginRecordsFor(control), grants: grantPort(approvals, agents, KEY) });
  const principal: Principal = { kind: "agent", id: s.id, scopes: ["project.read", "project.write", "plugin.read"], projects: [P], branches: "*", human: false };
  const input: PolicyInput = { tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal, payload: { projectId: P, name: FETCH, args: {} }, projects: PROJECTS, projectIds: [P] };
  type Out = { ask?: { rule: string; rules?: string[]; reason: string; egress?: unknown } & Record<string, unknown>; allow?: true } | undefined;
  const decide = () => Effect.runPromise(policy(input)) as Promise<Out>;
  /** The card the chain's ask opens for the call now (`APPROVAL_PENDING`), and whether an open one was reused. */
  const card = async (): Promise<{ approval: Approval; reused: boolean }> => {
    const out = await decide();
    if (out?.ask === undefined) throw new Error("the call did not ask");
    const pending = (await Effect.runPromise(agentAsk(approvals, agents, KEY)({ ...input, ask: out.ask as never }))) as FinError;
    const d = pending.details as { approval: string; reused: boolean };
    return { approval: agents.approval(d.approval)!, reused: d.reused };
  };
  const deps = { ruleStore, sessions: agents, dirOf: () => undefined, audit: { append: () => {} } as never, clock };
  const remember = (a: Approval) => rememberNow(deps, a, "allow", "projectLocal", PERSON);
  const tick = (on: boolean) => tables.setAgentsUnasked(NET, on, 1);
  return { decide, card, remember, tick, approvals, agents };
}

describe("remembered allows and the tick (item 1)", () => {
  test("ticked_ordinary_allow_never_lifts_egress: an allow remembered while ticked, from a card that did not ask egress, leaves egress asked once the tick is cleared", async () => {
    const w = await world(true);
    const asked = await w.decide();
    expect(asked?.ask).toMatchObject({ rule: "local.fetch", rules: ["local.fetch"] });
    expect(asked?.ask).not.toHaveProperty("egress");
    const { approval } = await w.card();
    expect(approval.subject).toMatchObject({ rule: "local.fetch", rules: ["local.fetch"] });
    expect(approval.subject).not.toHaveProperty("egress");
    await w.remember(approval);
    expect((await w.decide())?.ask).toBeUndefined();
    w.tick(false);
    expect((await w.decide())?.ask).toMatchObject({ rule: "default.plugin-egress", layer: "default" });
  });

  test("egress_card_apart_bound_to_tick: the ordinary card and the egress card are two (round 4); the egress allow is bound to the tick state", async () => {
    const w = await world(false);
    const first = await w.card();
    expect(first.approval.subject).toMatchObject({ rule: "local.fetch", rules: ["local.fetch"] });
    expect(first.approval.subject).not.toHaveProperty("egress");
    await w.remember(first.approval);
    const { approval } = await w.card();
    const subject = approval.subject as { rule: string; layer: string; rules: string[]; reason: string; egress: { plugin: string; tokens: string[]; tick: string } };
    expect(subject).toMatchObject({ rule: "default.plugin-egress", layer: "default", rules: ["default.plugin-egress"] });
    expect(subject.reason).toContain("rule default.plugin-egress (default layer)");
    expect(subject.egress).toMatchObject({ plugin: NET, version: "1.0.0", tokens: ["net:https://a.example"], tick: expect.any(String) });
    await w.remember(approval);
    expect((await w.decide())?.ask).toBeUndefined();
    // Ticked and cleared again: the approval was given under another tick state, so egress asks again.
    w.tick(true);
    expect((await w.decide())?.ask).toBeUndefined();
    w.tick(false);
    expect((await w.decide())?.ask).toMatchObject({ rule: "default.plugin-egress" });
  });
});

describe("pending cards and one-time grants (item 2)", () => {
  test("pending_card_not_reused_across_tick: the egress card opened under one tick state is not the card of the same call under another", async () => {
    const w = await world(false);
    await Effect.runPromise(w.approvals.answer((await w.card()).approval.id, "allow", PERSON));
    const first = await w.card();
    expect(first.approval.subject).toMatchObject({ rules: ["default.plugin-egress"] });
    expect((await w.card()).reused).toBe(true);
    w.tick(true);
    w.tick(false);
    const second = await w.card();
    expect(second.reused).toBe(false);
    expect(second.approval.id).not.toBe(first.approval.id);
    expect(second.approval.subject).toMatchObject({ rules: ["default.plugin-egress"] });
  });

  test("grant_not_spent_across_tick: an allow given while ticked lets nothing through once the tick is cleared", async () => {
    const w = await world(true);
    const { approval } = await w.card();
    await Effect.runPromise(w.approvals.answer(approval.id, "allow", PERSON));
    w.tick(false);
    expect((await w.decide())?.ask).toMatchObject({ rule: "default.plugin-egress", rules: ["default.plugin-egress"] });
    expect(w.agents.approval(approval.id)).not.toHaveProperty("consumedAt", expect.any(Number));
  });
});

describe("the tick exempts default.plugin-egress alone (item 4)", () => {
  const ticked: PluginRecords = { of: (): PluginRecord => ({ version: "1.0.0", perms: ["net"], unasked: true, grants: "g", egress: ["net:"], tick: "e1" }) };
  const AGENT: Principal = { kind: "agent", id: "01H0000000000000000000000H", scopes: ["project.read", "project.write"], projects: "*", branches: "*", human: false };
  const NO_SESSIONS = { get: (): Session | undefined => undefined };
  const policyOf = (more: Rule[]) => commandRules({ layers: () => ({ rules: [...DEFAULT_RULES, ...more], projects: new Map() }) }, NO_SESSIONS, { plugins: ticked });
  const run: PolicyInput = { tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal: AGENT, payload: { projectId: P, name: FETCH, args: {} }, projects: PROJECTS, projectIds: [P] };
  const commit: PolicyInput = { tag: "tx.commit", rule: ruleOf("tx.commit"), principal: AGENT, payload: { projectId: P, tx: { branch: "main", ops: [] } }, projects: PROJECTS, projectIds: [P], host: { via: { plugin: `${NET}@1.0.0`, command: "fetch" }, dryRun: false } };

  test("managed_plugin_holds_deny_matches_ticked_plugin: a managed tx.commit deny holding net blocks a ticked net plugin's commit; the default egress ask stays lifted", async () => {
    const noNet: Rule = { id: "managed.no-net-commit", effect: "deny", command: "rpc:tx.commit", layer: "managed", source: "managed", createdAt: 1, where: { pluginHolds: ["net"] } };
    expect(await Effect.runPromise(policyOf([noNet])(commit))).toMatchObject({ deny: { code: "RULE_DENIED", details: { rule: "managed.no-net-commit", layer: "managed" } } });
    // The run itself: only the default rule names it, and the tick lifts it.
    expect(((await Effect.runPromise(policyOf([noNet])(run))) as { ask?: unknown } | undefined)?.ask).toBeUndefined();
    expect(((await Effect.runPromise(policyOf([])(commit))) as { ask?: unknown; deny?: unknown } | undefined)?.ask).toBeUndefined();
  });

  test("user_plugin_holds_ask_matches_ticked_plugin: a person's own pluginHolds ask asks for a ticked plugin", async () => {
    const userAsk: Rule = { id: "user.net", effect: "ask", command: "plugin:**", layer: "user", source: "agent.rules.add", createdAt: 1, where: { pluginHolds: ["net"] } };
    const out = (await Effect.runPromise(policyOf([userAsk])(run))) as { ask?: { rule: string; rules: string[] } } | undefined;
    expect(out?.ask).toMatchObject({ rule: "user.net", rules: ["user.net"] });
  });
});

describe("the stage gate at the write (item 3)", () => {
  const ASR = stageNameOf("@acme/asr", "transcribe");
  const rows: AnalyzerRow[] = [{ id: "@acme/asr:transcribe", plugin: { id: "@acme/asr", version: "1.0.0", source: "registry", bundled: false }, grants: [], contribution: { id: "transcribe", artifact: "transcript", appliesTo: { languages: ["en"] }, stage: { library: true } } as unknown as AnalyzerContribution, models: [] }];
  const AGENT: Principal = { kind: "agent", id: "01H0000000000000000000000H", scopes: ["library.read", "library.scan"], projects: "*", branches: "*", human: false };

  test("stage_gate_rechecked_at_write: a plugin that gains net between the chain's gate and the write is HUMAN_ONLY, and the library's stages are unchanged", { timeout: 90_000 }, async () => {
    const root = join(liveRoots(), "raw");
    tree(root, { "": ["a.png"] });
    const rig = await liveRig();
    const { library } = await addLibrary(rig.svc, { root }, { kind: "console", id: "console" });
    let record: PluginRecord = { version: "1.0.0", perms: ["project:read"], unasked: false, grants: "g", egress: [], tick: "e1" };
    const deps = { records: { of: () => record }, registered: () => undefined, analyzers: () => rows };
    rig.svc.stageGate = (principal, patch, current) => libraryRefusal(deps, principal, patch, current);
    // A policy after the gate: the plugin gains net (an update a person accepted); the gate has passed, the write has not run.
    let widen = false;
    const after: PolicyRule = () => Effect.sync(() => (widen ? void (record = { ...record, perms: ["net"], egress: ["net:"], tick: "e2" }) : undefined));
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(1)!.principal = AGENT;
    const handlers = libraryHandlers({ service: rig.svc, engine: rig.t.engine, guard: <A>(_t: string, e: Effect.Effect<A, FinError>) => e });
    const chained = withChain(handlers as never, { connections, projects: PROJECTS, policies: [libraryStageGate(deps), after] }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const set = async (stages: string[]) => {
      const e = await Effect.runPromiseExit(chained["library.set"]!({ id: library.id, stages }, { client: { id: 1 }, headers: {} }));
      return Exit.isFailure(e) ? (Exit.findErrorOption(e) as { value: FinError }).value : undefined;
    };
    const before = rig.svc.registry.get(library.id)!.stages;
    widen = true;
    expect(await set([ASR])).toMatchObject({ code: "HUMAN_ONLY", details: { reason: "stageEgress" } });
    expect(rig.svc.registry.get(library.id)!.stages).toEqual(before);
    // A plugin holding neither through the write: the list is written, the agent its enabler.
    widen = false;
    record = { ...record, perms: ["project:read"], egress: [], tick: "e3" };
    expect(await set([ASR])).toBeUndefined();
    expect(rig.svc.registry.get(library.id)!).toMatchObject({ stages: [ASR], stageEnablers: { [ASR]: `agent:${AGENT.id}` } });
  });
});

describe("a person's key from an agent's process (round 6, #877)", () => {
  const NET = "@acme/net";
  const STAGE = stageNameOf(NET, "transcribe");
  const rows: AnalyzerRow[] = [{ id: `${NET}:transcribe`, plugin: { id: NET, version: "1.0.0", source: "registry", bundled: false }, grants: [], contribution: { id: "transcribe", artifact: "transcript", appliesTo: { languages: ["en"] }, stage: { library: true } } as unknown as AnalyzerContribution, models: [] }];
  const LOCAL: Principal = { kind: "local", id: "local", scopes: [...SCOPES], projects: "*", branches: "*", human: true };

  test("agent_origin_local_cannot_unhold_a_stage: the owner's local key proved from an agent session's process is refused an egress stage, and never recorded as a person", { timeout: 90_000 }, async () => {
    const root = join(liveRoots(), "held");
    tree(root, { "": ["a.png"] });
    const rig = await liveRig();
    const { library } = await addLibrary(rig.svc, { root }, { kind: "console", id: "console" });
    let record: PluginRecord = { version: "1.0.0", perms: ["net"], unasked: false, grants: "g", egress: ["net:"], tick: "e1" };
    const deps = { records: { of: () => record }, registered: () => undefined, analyzers: () => rows, library: () => rig.svc.registry.get(library.id) };
    rig.svc.stageGate = (principal, patch, current, present) => libraryRefusal(deps, principal, patch, current, present);
    // The connection proved the owner's `local` key; its peer process descends from an agent session's CLI.
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(1)!.principal = LOCAL;
    connections.get(1)!.peer = { pid: 4242 };
    connections.useLineage({ match: () => ({ session: "01S", pid: 4242, start: "s" }), lives: () => false });
    const handlers = libraryHandlers({ service: rig.svc, engine: rig.t.engine, guard: <A>(_t: string, e: Effect.Effect<A, FinError>) => e });
    const chained = withChain(handlers as never, { connections, projects: PROJECTS, policies: [libraryStageGate(deps)] }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const set = async (stages: string[]) => {
      const e = await Effect.runPromiseExit(chained["library.set"]!({ id: library.id, stages }, { client: { id: 1 }, headers: {} }));
      return Exit.isFailure(e) ? (Exit.findErrorOption(e) as { value: FinError }).value : undefined;
    };
    // The egress stage: refused HUMAN_ONLY, as an agent's would be; nothing is written.
    expect(await set([STAGE])).toMatchObject({ code: "HUMAN_ONLY", details: { reason: "stageEgress" } });
    expect(rig.svc.registry.get(library.id)!.stages).toEqual([]);
    // A stage it may set (its plugin holds no egress now) is recorded as from an agent's process, never a person's:
    // once the plugin gains net, it is held.
    record = { ...record, perms: ["project:read"], egress: [], tick: "e2" };
    expect(await set([STAGE])).toBeUndefined();
    const enabler = rig.svc.registry.get(library.id)!.stageEnablers[STAGE]!;
    expect(enabler).toBe("agentProcess:local:local");
    expect(isPersonEnabler(enabler)).toBe(false);
    expect(stageHold({ egress: true, library: library.id, enabler }, () => true)).toBe("needsPerson");
  });
});

describe("a cold analyzer's retry across a version update (item 5)", () => {
  test("cold_analyzer_retry_after_update_is_plugin_changed: the retry is CONFLICT pluginChanged, never ANALYZER_NOT_FOUND", { timeout: 90_000 }, async () => {
    const rig = await coldRig();
    const AGENT: JobOwner = { kind: "agent", id: "01agent000000000000000000a" };
    const decided = { plugin: PROBE, version: VERSION, grants: pluginRecordsFor(rig.control).of(PROBE)!.grants, entry: "analyze:transcribe" };
    // The first attempt crashes (a crash restarts the job); the plugin is updated while it runs.
    let updated = false;
    const off = rig.engine.onEvent((e) => {
      if (updated || e.type !== "state" || e.job.state !== "running") return;
      updated = true;
      rig.control.db.prepare("UPDATE plugins SET version = '1.0.1' WHERE id = ?").run(PROBE);
    });
    try {
      const job = await Effect.runPromise(rig.engine.submit(AGENT, { kind: ANALYZE_KIND, params: rig.run({ crash: true }), via: { plugin: `${PROBE}@${VERSION}` }, rights: rig.host.rightsOf({ kind: AGENT.kind, id: AGENT.id, scopes: [...SCOPES] as never, projects: "*" }, GRANTS as never, "main" as never), priority: "interactive", host: { egress: decided } }));
      const ended = await rig.wait(job.id);
      expect(updated).toBe(true);
      expect(ended.error).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged", name: `plugin:${PROBE}/analyze:transcribe` } });
    } finally {
      off();
    }
  });
});
