// Every path by which an agent can make a non-bundled `net` or `secrets` plugin's code run or keep
// running goes through one check (8J Task 4 review, round 4, #877; the table is
// `src/agent/egress-authorization.ts`' header). One test per path, through the real policy,
// approvals, grant port, rule store and plugin tables where the path has them:
//  1. `plugin.command.run`            2. the host's `tx.commit` of a plugin command
//  3. `analysis.run` of an analyzer   4. any RPC submitting a `via.plugin` job (the admission)
//  5. a queued job at dispatch        6. a library stage: turned on, edited, run by its enabler
//  7. a remembered allow              8. a one-time approval card
//  9. a plugin update                10. clearing the tick
// 11. a plugin's own child job       12. a dry run
// The round-4 findings, each reproduced: a remembered allow binds the version and the egress
// fingerprint, a secret's mode included (1); a job's authorization records its basis, re-checked
// at dispatch (2); a card's hash binds its rules and layer (3); an agent never turns on an egress
// stage (4); egress has its own card and grant (5).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Approval, type FinError, type JobView, type Principal, ruleOf } from "@finisher/contracts";
import type { AnalyzerContribution } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, agentAsk, cardOf } from "../src/agent/approvals/index.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { egressAdmission, egressTokens, type PluginAuthorization } from "../src/agent/egress-authorization.ts";
import { grantPort } from "../src/agent/grant-port.ts";
import { rememberNow } from "../src/agent/remember.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import type { PluginRecord } from "../src/agent/rules-plugin-holds.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { type AnalyzerRow, setAnalyzerSource } from "../src/analysis/choose.ts";
import { libraryRefusal, stageRefusal } from "../src/analysis/stage-gate.ts";
import { stageNameOf } from "../src/analysis/stage-name.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import { egressRefusal } from "../src/plugins/host/program.ts";
import { enablerOf, enablerReach, enablersAfter, SYSTEM_ENABLER } from "../src/library/stage-enablers.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const P = "01P";
const NET = "@acme/net";
const FETCH = `plugin:${NET}/fetch`;
const EGRESS = "default.plugin-egress";
const ORIGIN = { perm: "net" as const, origins: ["https://a.example"] };
const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_p, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
const KEY = Buffer.alloc(32, 7);

let dir: string;
let control: ControlStore;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "egress-paths-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
});
afterEach(async () => {
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

type Ask = { rule: string; layer: string; command: string; rules?: string[]; reason: string; egress?: Record<string, unknown> } & Record<string, unknown>;
type Out = { ask?: Ask; deny?: FinError; allow?: true; authorization?: PluginAuthorization } | undefined;

/**
 * A running agent session over the production layers, the net plugin `NET` ticked or not, its
 * grants `grants`, and (`ordinary`) a local ask of its command in a higher layer than the default.
 */
async function world(o: { ticked: boolean; ordinary?: boolean; grants?: ReadonlyArray<object> }) {
  const clock = manualClock(Date.now());
  const tables = new PluginTables(control);
  const row = { id: NET, source: "registry" as const, treeHash: "t", dir, kind: "code" as const, enabled: true, state: "active" as const };
  tables.addPlugin({ ...row, version: "1.0.0", agentsUnasked: o.ticked, installedBy: "console:console", installedAt: 0 });
  const grant = (version: string, grants: ReadonlyArray<object>) => tables.setGrants(NET, version, grants.map((g) => JSON.stringify(g)), "console:console", 0);
  grant("1.0.0", o.grants ?? [ORIGIN]);
  const agents = new AgentStore(control, dir, clock, systemIds(clock));
  const approvals = new AgentApprovals({ control, store: agents, clock, approve: (id, decision, by) => Effect.sync(() => ({ approval: agents.answerApproval(id, decision, `${by.kind}:${by.id}`).approval })) });
  const ids = systemIds(clock);
  const fresh: NewSession = { id: ids.ulid(), projectId: P, harness: "builtin", provider: "openrouter", model: "anthropic/claude-sonnet-5.5", weights: "closed", role: "editor", mode: "draft", rootBranch: `agent/editor-${ids.ulid()}`, base: { branch: "main", seq: 3 }, budget: {}, createdBy: { principal: { kind: "local", id: "local" } } };
  const s = await agents.createSession(fresh);
  agents.apply(s.id, { kind: "ready" });
  agents.startRun(s.id, { trigger: "prompt", headAtStart: 3 });
  const ruleStore = new RuleStore(control.db);
  if (o.ordinary === true) ruleStore.add({ id: "local.fetch", effect: "ask", command: FETCH, projectId: P, source: "agent.rules.add", createdAt: 0 });
  const layers = new LayeredRules({ serverData: dir, store: ruleStore, roles: BUNDLED_ROLES, dirOf: () => undefined });
  const records = pluginRecordsFor(control);
  const policy = commandRules(layers, agents, { plugins: records, grants: grantPort(approvals, agents, KEY) });
  const principal: Principal = { kind: "agent", id: s.id, scopes: ["project.read", "project.write", "plugin.read"], projects: [P], branches: "*", human: false };
  const input = (tag: string, payload: Record<string, unknown>, host?: PolicyInput["host"]): PolicyInput => ({ tag: tag as PolicyInput["tag"], rule: ruleOf(tag as PolicyInput["tag"]), principal, payload, projects: PROJECTS, projectIds: [P], ...(host === undefined ? {} : { host }) });
  const call = input("plugin.command.run", { projectId: P, name: FETCH, args: {} });
  const decide = (i: PolicyInput = call) => Effect.runPromise(policy(i)) as Promise<Out>;
  /** The card the chain's ask opens for the call now (`APPROVAL_PENDING`). */
  const card = async (i: PolicyInput = call): Promise<{ approval: Approval; reused: boolean }> => {
    const out = await decide(i);
    if (out?.ask === undefined) throw new Error(`the call did not ask: ${JSON.stringify(out)}`);
    const pending = (await Effect.runPromise(agentAsk(approvals, agents, KEY)({ ...i, ask: out.ask as never }))) as FinError;
    const d = pending.details as { approval: string; reused: boolean };
    return { approval: agents.approval(d.approval)!, reused: d.reused };
  };
  const answer = (a: Approval) => Effect.runPromise(approvals.answer(a.id, "allow", PERSON));
  const deps = { ruleStore, sessions: agents, dirOf: () => undefined, audit: { append: () => {} } as never, clock };
  const remember = (a: Approval) => rememberNow(deps, a, "allow", "projectLocal", PERSON);
  const tick = (on: boolean) => tables.setAgentsUnasked(NET, on, 1);
  /** An update to `version` with `grants` (the row is updated in place, as `replacePlugin` does): the tick and its epoch are kept. */
  const update = (version: string, grants: ReadonlyArray<object> = o.grants ?? [ORIGIN]) => {
    tables.replacePlugin({ ...row, version, agentsUnasked: tables.installedOne(NET)?.agentsUnasked === true }, 1);
    grant(version, grants);
  };
  /** An agent's queued job of the plugin's command carrying `authorization`, as the handler submits it. */
  const job = (authorization: PluginAuthorization | undefined, version = "1.0.0"): JobView =>
    ({ id: "01JOB", kind: "plugin.command", owner: { kind: "agent", id: s.id }, params: { command: "fetch" }, via: { plugin: `${NET}@${version}` }, ...(authorization === undefined ? {} : { host: { egress: authorization } }) }) as unknown as JobView;
  const dispatch = (j: JobView) => egressRefusal(j, NET, (id) => records.of(id));
  return { decide, card, answer, remember, tick, update, job, dispatch, input, agents, approvals };
}

const allowed = (out: Out): PluginAuthorization => {
  expect(out?.ask).toBeUndefined();
  expect(out?.deny).toBeUndefined();
  expect(out?.authorization).toBeDefined();
  return out!.authorization!;
};

describe("path 1: plugin.command.run", () => {
  test("path_command_run_asks_egress: a net plugin's command asks default.plugin-egress (default layer) on its own card", async () => {
    const w = await world({ ticked: false });
    expect((await w.decide())?.ask).toMatchObject({ rule: EGRESS, layer: "default", command: FETCH, rules: [EGRESS] });
  });
});

describe("path 2: the host's tx.commit of a plugin command", () => {
  test("path_host_commit_asks_unless_authorized: a host commit of the command asks egress; the run's own authorized commit does not ask it again", async () => {
    const w = await world({ ticked: false });
    const host = { via: { plugin: `${NET}@1.0.0`, command: "fetch" }, dryRun: false };
    const commit = w.input("tx.commit", { projectId: P, tx: { branch: "main", ops: [] } }, host);
    expect((await w.decide(commit))?.ask).toMatchObject({ rule: EGRESS, command: FETCH });
    const authorized = { job: "01JOB", principal: { kind: commit.principal.kind, id: commit.principal.id }, plugin: `${NET}@1.0.0`, command: "fetch", projectId: P, branch: "main" };
    expect((await w.decide(w.input("tx.commit", { projectId: P, tx: { branch: "main", ops: [] } }, { ...host, authorized })))?.ask).toBeUndefined();
  });
});

describe("path 3: analysis.run of a plugin analyzer", () => {
  let restore: () => void;
  beforeEach(() => {
    const contribution = { id: "transcribe", artifact: "transcript", appliesTo: { languages: ["en"] } } as unknown as AnalyzerContribution;
    const row: AnalyzerRow = { id: `${NET}:transcribe`, plugin: { id: NET, version: "1.0.0", source: "registry", bundled: false }, grants: [ORIGIN], contribution, models: [] };
    restore = setAnalyzerSource(() => [row]);
  });
  afterEach(() => restore());

  test("path_analysis_run_asks_egress: analysis.run naming the net plugin's analyzer asks, and a ticked one is let through on a tick basis", async () => {
    const w = await world({ ticked: false });
    const analyze = w.input("analysis.run", { projectId: P, asset: "a1", kind: "transcript", language: "en", analyzer: `${NET}:transcribe` });
    expect((await w.decide(analyze))?.ask).toMatchObject({ rule: EGRESS, command: `plugin:${NET}/analyze:transcribe` });
    w.tick(true);
    expect(allowed(await w.decide(analyze)).basis).toMatchObject({ kind: "tick" });
  });
});

describe("path 4: any RPC submitting a via.plugin job", () => {
  test("path_admission_refuses_unchecked_job: an agent's plugin job without a decision is refused at submit; a decided one is admitted", () => {
    const owner = { kind: "agent" as const, id: "01S" };
    expect(egressAdmission(owner, { kind: "plugin.command", via: { plugin: `${NET}@1.0.0` } })).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
    const decided: PluginAuthorization = { plugin: NET, version: "1.0.0", grants: "g", entry: "fetch", basis: { kind: "approval" } };
    expect(egressAdmission(owner, { kind: "plugin.command", via: { plugin: `${NET}@1.0.0` }, host: { egress: decided } })).toBeUndefined();
  });
});

describe("path 5: a queued job at dispatch (finding 2)", () => {
  test("path_dispatch_rechecks_basis: a decided job without a basis is refused; each basis is checked against the record now", async () => {
    const w = await world({ ticked: true });
    const a = allowed(await w.decide());
    expect(w.dispatch(w.job(a))).toBeUndefined();
    const { basis: _b, ...bare } = a;
    expect(w.dispatch(w.job(bare))).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked", rule: EGRESS } });
  });
});

describe("path 6: a library stage an agent would turn on (finding 4)", () => {
  const stage = (plugin: string, bundled: boolean): AnalyzerRow => ({ id: `${plugin}:t`, plugin: { id: plugin, version: "1.0.0", source: bundled ? "bundled" : "registry", bundled }, grants: [], contribution: { id: "t", artifact: "transcript", appliesTo: { languages: ["en"] }, stage: { library: true } } as unknown as AnalyzerContribution, models: [] });
  const recs: Record<string, PluginRecord> = {
    "@acme/ticked": { version: "1.0.0", perms: ["net"], unasked: true, grants: "g", egress: ["net:"], tick: "e1" },
    "@acme/local": { version: "1.0.0", perms: ["project:read"], unasked: false, grants: "g", egress: [], tick: "e1" },
    "@finisher/speech": { version: "1.0.0", perms: ["net"], unasked: false, grants: "g", egress: ["net:"], tick: "e1" },
  };
  const deps = { records: { of: (id: string) => recs[id] }, registered: () => undefined, analyzers: () => [stage("@acme/ticked", false), stage("@acme/local", false), stage("@finisher/speech", true)] };
  const AGENT: Principal = { kind: "agent", id: "01H0000000000000000000000H", scopes: ["library.scan"], projects: "*", branches: "*", human: false };

  test("path_library_stage_ticked_refused: an agent never turns on a non-bundled egress stage, ticked or not; bundled and local stages go through; a person's change is not refused", () => {
    const e = stageRefusal(deps, AGENT, [stageNameOf("@acme/ticked", "t")]);
    expect(e).toMatchObject({ code: "HUMAN_ONLY", details: { reason: "stageEgress" } });
    expect(e?.fix).toContain("ask the person");
    expect(stageRefusal(deps, AGENT, [stageNameOf("@acme/local", "t"), stageNameOf("@finisher/speech", "t")])).toBeUndefined();
    expect(stageRefusal(deps, PERSON, [stageNameOf("@acme/ticked", "t")])).toBeUndefined();
  });

  test("path_library_edit_refused_while_egress_stage_runs (item i): no edit, removal, replacement or re-scoping of a library running a person's egress stage", () => {
    const current = { stages: [stageNameOf("@acme/ticked", "t"), stageNameOf("@acme/local", "t")] };
    for (const patch of [{ stages: [stageNameOf("@acme/local", "t")] }, { stages: [stageNameOf("@finisher/speech", "t")] }, { include: ["**/*.wav"] }, { exclude: [] }, { kinds: "all" }, { paused: false }, { hydrate: true }]) {
      expect(libraryRefusal(deps, AGENT, patch, current), JSON.stringify(patch)).toMatchObject({ code: "HUMAN_ONLY", details: { reason: "stageEgress" }, message: expect.stringContaining("cannot change a library") });
    }
    // What its stages do not run on, a library with no egress stage, and a person: not refused.
    expect(libraryRefusal(deps, AGENT, { name: "Footage" }, current)).toBeUndefined();
    expect(libraryRefusal(deps, AGENT, { include: ["**/*.wav"] }, { stages: [stageNameOf("@acme/local", "t")] })).toBeUndefined();
    expect(libraryRefusal(deps, PERSON, { include: ["**/*.wav"] }, current)).toBeUndefined();
  });

  test("path_stage_runs_by_enabler_rights (item iii): each stage records its enabler and runs only while that enabler reaches the library", () => {
    const person = "console:console";
    const first = enablersAfter({ stages: [] }, ["s.a"], person);
    expect(first).toEqual({ "s.a": person });
    // An agent's later list keeps the person's stage the person's; the stage it adds is its own.
    const second = enablersAfter({ stages: ["s.a"], stageEnablers: first }, ["s.a", "s.b"], "agent:01S");
    expect(second).toEqual({ "s.a": person, "s.b": "agent:01S" });
    const lib = { stages: ["s.a", "s.b"], stageEnablers: second, createdBy: person };
    expect(enablerOf(lib, { name: "s.b", job: {} })).toBe("agent:01S");
    // The default list: a bundled or built-in default stage is the system's; another is who set the list.
    const defaults = { stages: [], stageEnablers: enablersAfter(lib, [], "device:d1"), createdBy: person };
    expect(enablerOf(defaults, { name: "analyze:finisher.speech:t", job: {}, appInstalled: true })).toBe(SYSTEM_ENABLER);
    expect(enablerOf(defaults, { name: "pcm16m" })).toBe(SYSTEM_ENABLER);
    expect(enablerOf(defaults, { name: "analyze:acme.local:t", job: {} })).toBe("device:d1");
    let credential: Pick<Principal, "scopes"> | undefined = { scopes: ["library.read", "library.scan"] };
    let device = true;
    const reach = enablerReach({ credential: () => credential, device: () => device });
    expect([reach(SYSTEM_ENABLER, "L"), reach(person, "L"), reach("agent:01S", "L"), reach("device:d1", "L")]).toEqual([true, true, true, true]);
    credential = { scopes: ["library.read"] };
    expect(reach("agent:01S", "L")).toBe(false);
    credential = undefined;
    device = false;
    expect([reach("agent:01S", "L"), reach("device:d1", "L"), reach("anonymous:x", "L")]).toEqual([false, false, false]);
  });
});

describe("path 7: a remembered allow (finding 1)", () => {
  test("path_remembered_allow_reasked_after_update: an allow remembered from the egress card stops lifting once the plugin is updated, grants unchanged", async () => {
    const w = await world({ ticked: false });
    const { approval } = await w.card();
    expect(approval.subject).toMatchObject({ rule: EGRESS, egress: { plugin: NET, version: "1.0.0", tokens: ["net:https://a.example"] } });
    await w.remember(approval);
    expect(allowed(await w.decide()).basis).toMatchObject({ kind: "remembered" });
    w.update("1.0.1");
    expect((await w.decide())?.ask).toMatchObject({ rule: EGRESS });
  });

  test("remembered_allow_reasked_after_secret_mode_change: brokered to raw, same names, is another egress fingerprint", async () => {
    const brokered = { perm: "secrets", names: ["api-key"], mode: "brokered" };
    const raw = { ...brokered, mode: "raw" };
    expect(egressTokens([brokered])).not.toEqual(egressTokens([raw]));
    const w = await world({ ticked: false, grants: [brokered] });
    await w.remember((await w.card()).approval);
    expect((await w.decide())?.ask).toBeUndefined();
    w.update("1.0.0", [raw]);
    expect((await w.decide())?.ask).toMatchObject({ rule: EGRESS });
  });
});

describe("path 8: a one-time approval card (findings 3 and 5)", () => {
  test("path_egress_own_card_and_grant: an ordinary ask and the egress ask are two cards, the ordinary one first; both answered, the call runs on an approval basis", async () => {
    const w = await world({ ticked: false, ordinary: true });
    const first = await w.card();
    expect(first.approval.subject).toMatchObject({ rule: "local.fetch", layer: "local", rules: ["local.fetch"] });
    expect(first.approval.subject).not.toHaveProperty("egress");
    await w.answer(first.approval);
    const second = await w.card();
    expect(second.approval.id).not.toBe(first.approval.id);
    const subject = second.approval.subject as { rule: string; layer: string; rules: string[]; reason: string; egress: { plugin: string; tokens: string[] } };
    expect(subject).toMatchObject({ rule: EGRESS, layer: "default", rules: [EGRESS], egress: { plugin: NET, tokens: ["net:https://a.example"] } });
    for (const part of [EGRESS, "default layer", NET, "https://a.example"]) expect(subject.reason).toContain(part);
    // The ordinary grant was given back while egress was asked.
    expect(w.agents.approval(first.approval.id)).not.toHaveProperty("consumedAt", expect.any(Number));
    await w.answer(second.approval);
    expect(allowed(await w.decide()).basis).toMatchObject({ kind: "approval", approval: second.approval.id });
    expect(w.agents.approval(first.approval.id)?.consumedAt).toEqual(expect.any(Number));
    expect(w.agents.approval(second.approval.id)?.consumedAt).toEqual(expect.any(Number));
  });

  test("ordinary_grant_never_satisfies_egress: a grant answered while the plugin was ticked lets the egress ask stand once the tick is cleared", async () => {
    const w = await world({ ticked: true, ordinary: true });
    const { approval } = await w.card();
    await w.answer(approval);
    w.tick(false);
    expect((await w.decide())?.ask).toMatchObject({ rule: EGRESS, rules: [EGRESS] });
    expect(w.agents.approval(approval.id)).not.toHaveProperty("consumedAt", expect.any(Number));
  });

  test("card_hash_binds_rules_and_layer: one call's cards under different rules or layers never share a hash, one rule asking or several", async () => {
    const w = await world({ ticked: false });
    const i = w.input("plugin.command.run", { projectId: P, name: FETCH, args: {} });
    const hash = async (rule: string, layer: "local" | "user" | "default", rules?: string[]) => (await Effect.runPromise(cardOf(i, { command: FETCH, rule, layer, ...(rules === undefined ? {} : { rules }) }, KEY))).hash;
    const hashes = [await hash("local.fetch", "local"), await hash(EGRESS, "default"), await hash("local.fetch", "user"), await hash("local.fetch", "local", ["local.fetch", EGRESS])];
    expect(new Set(hashes).size).toBe(hashes.length);
  });
});

describe("path 9: a plugin update", () => {
  test("path_update_refuses_decided_job: a job decided on 1.0.0 is refused at dispatch once 1.0.1 is installed, whatever its basis", async () => {
    const w = await world({ ticked: false });
    await w.answer((await w.card()).approval);
    const a = allowed(await w.decide());
    expect(w.dispatch(w.job(a))).toBeUndefined();
    w.update("1.0.1");
    expect(w.dispatch(w.job(a))).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
  });
});

describe("path 10: clearing the tick (finding 2)", () => {
  test("path_tick_cleared_fails_tick_basis_job: a job let through on the tick fails at dispatch once the tick is cleared, and stays failed when it is set again", async () => {
    const w = await world({ ticked: true });
    const a = allowed(await w.decide());
    expect(a.basis).toMatchObject({ kind: "tick", epoch: expect.any(String) });
    w.tick(false);
    expect(w.dispatch(w.job(a))).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked", rule: EGRESS } });
    w.tick(true);
    expect(w.dispatch(w.job(a))).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked" } });
  });

  test("approval_basis_job_stands_after_tick_cleared: the person's yes to this call stands", async () => {
    const w = await world({ ticked: false });
    await w.answer((await w.card()).approval);
    const a = allowed(await w.decide());
    w.tick(true);
    w.tick(false);
    expect(w.dispatch(w.job(a))).toBeUndefined();
  });

  test("remembered_basis_job_fails_after_tick_change: a job a remembered allow let through fails once the tick state it was bound to changes", async () => {
    const w = await world({ ticked: false });
    await w.remember((await w.card()).approval);
    const a = allowed(await w.decide());
    expect(w.dispatch(w.job(a))).toBeUndefined();
    w.tick(true);
    expect(w.dispatch(w.job(a))).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked" } });
  });
});

describe("path 11: a plugin's own child job", () => {
  test("path_child_job_carries_basis: a child analyze job copies its caller's decision, basis included, and is refused at dispatch once the tick is cleared", async () => {
    const w = await world({ ticked: true });
    const a = allowed(await w.decide());
    const child = { ...w.job({ ...a, entry: "analyze:transcribe" }), kind: "plugin.analyze", params: { analyzer: "transcribe" } } as unknown as JobView;
    expect(w.dispatch(child)).toBeUndefined();
    w.tick(false);
    expect(w.dispatch(child)).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked" } });
  });
});

describe("path 12: a dry run", () => {
  test("path_dry_run_asks_egress: a dry run of the command runs plugin code, so egress asks on its own card; the ordinary ask lets a dry run pass", async () => {
    const w = await world({ ticked: false, ordinary: true });
    const dry = w.input("plugin.command.run", { projectId: P, name: FETCH, args: {}, dryRun: true });
    expect((await w.decide(dry))?.ask).toMatchObject({ rule: EGRESS, rules: [EGRESS] });
  });
});

describe("path 13: plugin.file.run (8L Task 7)", () => {
  const FILE = `plugin:${NET}/import-srt`;
  const file = { projectId: P, name: FILE, args: {}, from: "workspace/shared/a.srt" };

  test("path_file_run_asks_egress: a net plugin's file command asks default.plugin-egress on its own card, named plugin-first; its authorization is the call's", async () => {
    const w = await world({ ticked: false });
    const call = w.input("plugin.file.run", file);
    expect((await w.decide(call))?.ask).toMatchObject({ rule: EGRESS, layer: "default", command: FILE, rules: [EGRESS] });
    w.tick(true);
    const a = allowed(await w.decide(call));
    expect(a).toMatchObject({ plugin: NET, version: "1.0.0", entry: "import-srt" });
  });

  test("path_file_admission_refuses_unchecked_job: an agent's plugin.file job without a decision is refused at submit; a decided one is admitted", () => {
    const owner = { kind: "agent" as const, id: "01S" };
    expect(egressAdmission(owner, { kind: "plugin.file", via: { plugin: `${NET}@1.0.0` } })).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked", kind: "plugin.file" } });
    const decided: PluginAuthorization = { plugin: NET, version: "1.0.0", grants: "g", entry: "import-srt", basis: { kind: "approval" } };
    expect(egressAdmission(owner, { kind: "plugin.file", via: { plugin: `${NET}@1.0.0` }, host: { egress: decided } })).toBeUndefined();
  });

  test("path_file_dispatch_checks_entry: a decided file job runs only its decided command; another command of the plugin is refused", async () => {
    const w = await world({ ticked: true });
    const a = allowed(await w.decide(w.input("plugin.file.run", file)));
    const job = (command: string): JobView => ({ ...w.job(a), kind: "plugin.file", params: { command, direction: "import" } }) as unknown as JobView;
    expect(w.dispatch(job("import-srt"))).toBeUndefined();
    expect(w.dispatch(job("export-edl"))).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
  });
});
