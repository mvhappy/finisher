// `default.plugin-egress` bound to what runs (8J Task 4 review, #877): each finding through the
// real policy and, where plugin code would run, the real plugin host, job engine and chain
// (`support/plugin-command-rig.ts`), asserting that no plugin job is submitted before a person
// was asked.
// - Dry runs: M5 asks before a dry run's dispatch; a transaction-only ask keeps the dry run's pass.
// - Library stages: an agent's `library.set` that activates a `net` plugin's stage asks, named
//   per plugin and library, before the pump submits anything.
// - Drift: the handler refuses a plugin that is not the decided one; the job carries the decision
//   and the plugin host checks it at dispatch; an agent's undecided job is checked again; the
//   admission refuses an agent's plugin job without the check.
// - Double ask: one approval of a run covers its own commit (a host-only authorization), other
//   transaction rules still apply, and a grant is spent once plugin code may have run.
// - Remembered lifts are bound to the approved egress.
// - Name order: a higher layer's rule on an old name wins over the default ask; hooks still match it.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Approval, defaultScopes, type FinError, type JobView, type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import type { AnalyzerContribution, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, type Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock } from "../src/agent/clock.ts";
import { commandsOf } from "../src/agent/command-of.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { egressRefusal } from "../src/plugins/host/program.ts";
import { agentJobPolicy } from "../src/agent/job-policy.ts";
import { rememberNow } from "../src/agent/remember.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { type Lifts, LayeredRules, RuleSet, type RuleSource } from "../src/agent/rules.ts";
import type { PluginRecord, PluginRecords } from "../src/agent/rules-plugin-holds.ts";
import "../src/agent/store.ts";
import { type AnalyzerRow, setAnalyzerSource } from "../src/analysis/choose.ts";
import { stageNameOf } from "../src/analysis/stage-name.ts";
import type { GrantPort } from "../src/agent/approvals.ts";
import type { PolicyInput, PolicyRule } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { chainHooks } from "../src/hooks/chain.ts";
import { COMMAND_KIND } from "../src/jobs/kinds/plugin.command.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { chainHarness } from "./support/chain-harness.ts";
import { type CommandRig, commandRig, errorOf, value } from "./support/plugin-command-rig.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const ARGS = { type: "object", properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 }, fail: { type: "string", maxLength: 1000 } }, required: ["op"], additionalProperties: false };
const COMMANDS = [{ name: "edit", title: "cmd.edit", args: ARGS, writes: true }, { name: "look", title: "cmd.look", args: ARGS }];
const NET = { perm: "net", origins: ["https://api.example.org"] };
const GRANTS = [{ perm: "project:read" }, { perm: "project:write" }, NET];
/** A hook's `fin` credential: an agent principal with no session (the default layer binds it). */
const AGENT: Principal = { kind: "agent", id: "01H0000000000000000000000H", scopes: defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read") || s.startsWith("library.") || s === "jobs.submit"), projects: "*", branches: "*", human: false };
const NO_SESSIONS = { get: (): Session | undefined => undefined };

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

/** A server data folder of the test's own for the layers' files (none written), removed at its end. */
const scratch = (): string => {
  const d = mkdtempSync(join(tmpdir(), "egress-sd-"));
  cleanups.push(() => rmSync(d, { recursive: true, force: true }));
  return d;
};
/** The production rule layers and plugin records over `control` (the default layer for every agent principal). */
const layersOf = (control: ControlStore, serverData: string): LayeredRules => new LayeredRules({ serverData, store: new RuleStore(control.db), roles: BUNDLED_ROLES, dirOf: () => undefined });
const production = (o: { grants?: GrantPort; source?: (control: ControlStore) => RuleSource; after?: PolicyRule } = {}) => (control: ControlStore): PolicyRule[] => [
  commandRules(o.source?.(control) ?? layersOf(control, scratch()), NO_SESSIONS, { plugins: pluginRecordsFor(control), ...(o.grants === undefined ? {} : { grants: o.grants }) }),
  ...(o.after === undefined ? [] : [o.after]),
];

async function rig(o: { policies?: (control: ControlStore) => ReadonlyArray<PolicyRule>; admission?: boolean; agentsUnasked?: boolean; grants?: ReadonlyArray<object> } = {}): Promise<CommandRig> {
  const r = await commandRig({
    id: ID,
    cleanups,
    grants: o.grants ?? GRANTS,
    setup: [],
    // The rig's agent runs in a draft session rooted at main (its rights' branch reach); the rules see no session.
    sessions: (id) => (id === AGENT.id ? { id } : undefined),
    place: (full) => {
      cpSync(FIXTURE, full, { recursive: true });
      const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
      writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, messages: "messages", locales: ["en"], contributes: { commands: COMMANDS } }));
      mkdirSync(join(full, "messages"));
      writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.edit": "Edit", "cmd.look": "Look" }));
    },
    ...(o.policies === undefined ? {} : { policies: o.policies }),
    ...(o.admission === undefined ? {} : { admission: o.admission }),
    ...(o.agentsUnasked === undefined ? {} : { agentsUnasked: o.agentsUnasked }),
  });
  r.as(AGENT);
  return r;
}
const jobsOf = (r: CommandRig): JobView[] => r.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === COMMAND_KIND);
const run = (r: CommandRig, command: string, a: Record<string, unknown>, more: Record<string, unknown> = {}): Promise<Exit.Exit<PluginCommandRunResult, FinError>> => r.run(command, { op: "command", ...a }, more);
const dataOut = JSON.stringify({ kind: "data", value: { n: 1 } });
const emptyTx = JSON.stringify({ kind: "tx", ops: [] });
const asked = (e: Exit.Exit<unknown, FinError>) => errorOf(e)?.code === "APPROVAL_REQUIRED" ? String((errorOf(e)?.details as { reason?: unknown } | undefined)?.reason) : undefined;

/** A grant port that grants each listed rule's ask `times` times, counting asks and gives-back. */
function grantsFor(rule: string, times = 1) {
  const got = { asked: [] as Array<{ command: string; rule: string; authorization: unknown }>, restored: 0, left: times };
  const port: GrantPort = (_input, ask) =>
    Effect.sync(() => {
      got.asked.push({ command: ask.command, rule: ask.rule, authorization: ask.authorization });
      if (ask.rule !== rule || got.left === 0) return undefined;
      got.left -= 1;
      return Effect.sync(() => void (got.restored += 1));
    });
  return { port, got };
}

describe("dry runs (finding 1)", () => {
  test("m5_asks_before_dry_run_dispatch: a dry run of a net plugin's command asks, and no job is submitted", async () => {
    const r = await rig({ policies: production() });
    const out = await run(r, "edit", { out: emptyTx }, { dryRun: true });
    expect(asked(out)).toContain("default.plugin-egress");
    expect(jobsOf(r)).toHaveLength(0);
    // Not a dry run either.
    expect(asked(await run(r, "look", { out: dataOut }))).toContain("default.plugin-egress");
    expect(jobsOf(r)).toHaveLength(0);
  });

  test("transaction_only_ask_keeps_dry_run_pass: another rule's ask of a dry run, and of the host's dry-run commit, lets it through", async () => {
    const tidy: Rule = { id: "local.tidy", effect: "ask", command: `plugin:${ID}/edit`, layer: "local", source: "agent.rules.add", createdAt: 1 };
    const txAsk: Rule = { id: "local.tx", effect: "ask", command: "rpc:tx.commit", layer: "local", source: "agent.rules.add", createdAt: 1 };
    // A local-only plugin: M5 does not hold; the other asks keep the dry run's pass.
    const r = await rig({ grants: [{ perm: "project:read" }, { perm: "project:write" }], policies: production({ source: () => ({ layers: () => ({ rules: [...DEFAULT_RULES, tidy, txAsk], projects: new Map() }) }) }) });
    expect(value(await run(r, "edit", { out: emptyTx }, { dryRun: true }))).toMatchObject({ outcome: "data", ops: [] });
    expect(jobsOf(r)).toHaveLength(1);
    // Without dryRun the same rule asks before any job.
    expect(asked(await run(r, "edit", { out: emptyTx }))).toContain("local.tidy");
    expect(jobsOf(r)).toHaveLength(1);
  });
});

describe("library stages (finding 2)", () => {
  const contribution = (id: string, stage: { library: true; default?: boolean }) => ({ id, artifact: "transcript", appliesTo: { languages: ["en"] }, stage }) as unknown as AnalyzerContribution;
  const row = (plugin: string, id: string, stage: { library: true; default?: boolean }, bundled = false): AnalyzerRow => ({ id: `${plugin}:${id}`, plugin: { id: plugin, version: "1.0.0", source: bundled ? "bundled" : "registry", bundled }, grants: [], contribution: contribution(id, stage), models: [] });
  const recs = new Map<string, PluginRecord>([
    ["@acme/asr", { version: "1.0.0", perms: ["net"], unasked: false, grants: "g1", egress: ["net:"] }],
    ["@finisher/speech", { version: "1.0.0", perms: ["net"], unasked: true, grants: "g2", egress: ["net:"] }],
  ]);
  const RECORDS: PluginRecords = { of: (id) => recs.get(id) };
  let restore: () => void;
  beforeEach(() => {
    restore = setAnalyzerSource(() => [row("@acme/asr", "transcribe", { library: true }), row("@finisher/speech", "transcribe", { library: true, default: true }, true)]);
  });
  afterEach(() => restore());
  const decide = (payload: Record<string, unknown>, rules: readonly Rule[] = DEFAULT_RULES, lifts?: Lifts) =>
    Effect.runPromise(
      commandRules({ layers: () => ({ rules, projects: new Map(), ...(lifts === undefined ? {} : { lifts }) }) }, NO_SESSIONS, { plugins: RECORDS })({ tag: "library.set", rule: ruleOf("library.set"), principal: AGENT, payload, projects: PROJECTS, projectIds: ["01P"] }),
    ) as Promise<{ ask?: { rule: string; command: string; layer: string } } | undefined>;
  const ASR = stageNameOf("@acme/asr", "transcribe");

  test("library_stage_activation_asks_per_plugin_and_library: naming a net plugin's stage asks, named by plugin and library", async () => {
    expect(commandsOf("library.set", { id: "01LIB", stages: [ASR] })[0]).toBe("plugin:@acme/asr/stage:transcribe:lib:01lib");
    expect(await decide({ id: "01LIB", stages: [ASR] })).toEqual({ ask: expect.objectContaining({ rule: "default.plugin-egress", layer: "default", command: "plugin:@acme/asr/stage:transcribe:lib:01lib" }) });
    // An empty list runs the default stages: the bundled, pre-ticked one is not asked.
    expect((await decide({ id: "01LIB", stages: [] }))?.ask).toBeUndefined();
    // A call that sets no stages names no plugin.
    expect(commandsOf("library.set", { id: "01LIB", paused: false }).some((n) => n.startsWith("plugin:"))).toBe(false);
    expect((await decide({ id: "01LIB", paused: false }))?.ask).toBeUndefined();
  });

  test("library_stage_remembered_per_plugin_and_library: a remembered allow lifts that plugin's stage in that library only", async () => {
    const command = "plugin:@acme/asr/stage:transcribe:lib:01lib";
    const allow: Rule = { id: "r1", effect: "allow", command, layer: "local", source: "approval:x", createdAt: 1 };
    const lifts: Lifts = { remembered: new Map([[allow, { projectId: "01P", egress: { plugin: "@acme/asr", tokens: ["net:"] } }]]), projectIds: ["01P"] };
    expect((await decide({ id: "01LIB", stages: [ASR] }, [...DEFAULT_RULES, allow], lifts))?.ask).toBeUndefined();
    expect((await decide({ id: "02LIB", stages: [ASR] }, [...DEFAULT_RULES, allow], lifts))?.ask?.command).toBe("plugin:@acme/asr/stage:transcribe:lib:02lib");
  });

  test("library_set_handler_not_reached_before_approval: through the chain, the call asks and its handler (the pump's kick) never runs", async () => {
    const reached: unknown[] = [];
    const h = chainHarness({ 1: AGENT }, { projects: PROJECTS, policies: [commandRules({ layers: () => ({ rules: DEFAULT_RULES, projects: new Map() }) }, NO_SESSIONS, { plugins: RECORDS })] }, () => ({ "library.set": (p: unknown) => Effect.sync(() => reached.push(p)) }));
    expect(asked(await h.call(1, "library.set", { id: "01LIB", stages: [ASR] }))).toContain("default.plugin-egress");
    expect(reached).toHaveLength(0);
  });
});

const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };

describe("authorization drift (finding 3)", () => {
  test("handler_refuses_plugin_changed_after_decision: grants widened between the policy and the handler: CONFLICT pluginChanged, no job", async () => {
    // The plugin is ticked, so the egress rule lets the call through; a policy after it widens the grants.
    let widen: (() => void) | undefined;
    const r = await rig({ agentsUnasked: true, policies: production({ after: () => Effect.sync(() => (widen?.(), undefined)) }) });
    widen = () => r.tables.setGrants(ID, "1.0.0", [...GRANTS, { perm: "secrets", names: ["k"] }].map((g) => JSON.stringify(g)), "console:console", 1);
    expect(errorOf(await run(r, "look", { out: dataOut }))).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged", name: `plugin:${ID}/look` } });
    expect(jobsOf(r)).toHaveLength(0);
    // Decided again for the plugin as it is now, it runs.
    widen = undefined;
    expect(value(await run(r, "look", { out: dataOut }))).toEqual({ outcome: "data", data: { n: 1 } });
    const [job] = jobsOf(r);
    // The job carries the decision in its host-only state, never in its view.
    expect(r.engine.list({ limit: 5 }).jobs[0]).not.toHaveProperty("host");
    expect(job).toBeDefined();
  });

  test("dispatch_checks_pinned_authorization: a job whose decided grants are not the plugin's fails at dispatch, before plugin code", async () => {
    const r = await rig({ agentsUnasked: true });
    const main = await Effect.runPromise(r.projects.resolveBranch(r.projectId, "main"));
    const rights = r.host.rightsOf({ kind: AGENT.kind, id: AGENT.id, scopes: AGENT.scopes, projects: AGENT.projects }, GRANTS as never, main as never);
    const submit = (host?: unknown) =>
      Effect.runPromise(r.engine.submit({ kind: "agent", id: AGENT.id }, { kind: COMMAND_KIND, params: { command: "look", args: { op: "command", out: dataOut }, project: r.projectId, branch: main, rev: 0, snapshot: "s" }, project: r.projectId, via: { plugin: `${ID}@1.0.0` }, rights, priority: "interactive", maxAttempts: 1, ...(host === undefined ? {} : { host }) }));
    const ended = async (j: JobView) => (await Effect.runPromise(r.engine.wait([j.id], { timeoutMs: 30_000 })))[0]!;
    const bad = await ended(await submit({ egress: { plugin: ID, version: "1.0.0", grants: "sha256:other", entry: "look" } }));
    expect(bad.error).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
    const other = await ended(await submit({ egress: { plugin: ID, version: "1.0.0", grants: pluginRecordsFor(r.control).of(ID)!.grants, entry: "edit" } }));
    expect(other.error).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
  });

  test("pre_m5_job_checked_again: an agent's job with no decision runs only when the egress rule would not hold now", async () => {
    const r = await rig();
    const main = await Effect.runPromise(r.projects.resolveBranch(r.projectId, "main"));
    const rights = r.host.rightsOf({ kind: AGENT.kind, id: AGENT.id, scopes: AGENT.scopes, projects: AGENT.projects }, GRANTS as never, main as never);
    const submit = () => Effect.runPromise(r.engine.submit({ kind: "agent", id: AGENT.id }, { kind: COMMAND_KIND, params: { command: "look", args: { op: "command", out: dataOut }, project: r.projectId, branch: main, rev: 0, snapshot: "s" }, project: r.projectId, via: { plugin: `${ID}@1.0.0` }, rights, priority: "interactive", maxAttempts: 1 }));
    const job = (await Effect.runPromise(r.engine.wait([(await submit()).id], { timeoutMs: 30_000 })))[0]!;
    expect(job.error).toMatchObject({ code: "CONFLICT", details: { reason: "egressUnchecked" } });
    // Ticked since: it runs as before M5.
    r.control.db.prepare("UPDATE plugins SET agentsUnasked = 1 WHERE id = ?").run(ID);
    const again = (await Effect.runPromise(r.engine.wait([(await submit()).id], { timeoutMs: 30_000 })))[0]!;
    expect((again.error?.details as { reason?: string } | undefined)?.reason).not.toBe("egressUnchecked");
  });

  test("retry_reuses_pinned_authorization: every attempt is checked against the job's own decision, unchanged", () => {
    const records = (grants: string) => (id: string): PluginRecord | undefined => (id === ID ? { version: "1.0.0", perms: ["net"], unasked: false, grants, egress: ["net:"] } : undefined);
    const job = { id: "j1", kind: COMMAND_KIND, owner: { kind: "agent", id: AGENT.id }, params: { command: "look" }, host: { egress: { plugin: ID, version: "1.0.0", grants: "g1", entry: "look" } } } as unknown as JobView;
    // Attempt one and two read the same pinned decision: both pass while the plugin is unchanged.
    expect(egressRefusal(job, ID, records("g1"))).toBeUndefined();
    expect(egressRefusal(job, ID, records("g1"))).toBeUndefined();
    expect(egressRefusal(job, ID, records("g2"))).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
    // A person's job and a hook's are not an agent's call.
    expect(egressRefusal({ ...job, host: undefined, owner: { kind: "console", id: "c" } } as unknown as JobView, ID, records("g1"))).toBeUndefined();
    expect(egressRefusal({ ...job, host: undefined, kind: "plugin.hook" } as unknown as JobView, ID, records("g1"))).toBeUndefined();
  });

  test("every_agent_plugin_job_passed_the_egress_check: the admission refuses an agent's plugin job without its decision; a run through the policy is admitted", async () => {
    const policy = agentJobPolicy(NO_SESSIONS);
    expect(policy({ kind: "agent", id: AGENT.id }, { kind: "plugin.analyze", via: { plugin: `${ID}@1.0.0` } })).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
    expect(policy({ kind: "agent", id: AGENT.id }, { kind: COMMAND_KIND, via: { plugin: `${ID}@1.0.0` }, host: { egress: { plugin: ID, version: "0.9.0", grants: "g", entry: "look" } } })).toMatchObject({ code: "INTERNAL" });
    expect(policy({ kind: "agent", id: AGENT.id }, { kind: "plugin.hook", via: { plugin: `${ID}@1.0.0` } })).toBeUndefined();
    expect(policy({ kind: "console", id: "c" }, { kind: COMMAND_KIND, via: { plugin: `${ID}@1.0.0` } })).toBeUndefined();
    // The real path: the policy decides, the handler carries the decision into the job, the admission admits it.
    const r = await rig({ agentsUnasked: true, admission: true, policies: production() });
    expect(value(await run(r, "look", { out: dataOut }))).toEqual({ outcome: "data", data: { n: 1 } });
    // Without the policy's decision (a site that skipped the check), the same run is refused at submit.
    const bare = await rig({ agentsUnasked: true, admission: true });
    expect(errorOf(await run(bare, "look", { out: dataOut }))).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
  });

  test("grant_bound_to_decided_plugin: the grant port is asked with the decided plugin, which the card's hash binds", async () => {
    const { port, got } = grantsFor("default.plugin-egress");
    const r = await rig({ policies: production({ grants: port }) });
    expect(value(await run(r, "look", { out: dataOut }))).toEqual({ outcome: "data", data: { n: 1 } });
    expect(got.asked[0]).toMatchObject({ rule: "default.plugin-egress", authorization: { plugin: ID, version: "1.0.0", entry: "look", grants: pluginRecordsFor(r.control).of(ID)!.grants } });
  });
});

describe("one approval of a run (finding 4)", () => {
  test("run_approval_covers_its_own_commit: the run's one grant covers its commit, which is not asked again", async () => {
    const { port, got } = grantsFor("default.plugin-egress", 1);
    const r = await rig({ policies: production({ grants: port }) });
    expect(value(await run(r, "edit", { out: emptyTx }))).toMatchObject({ outcome: "data", ops: [] });
    expect(got.asked.map((a) => a.rule)).toEqual(["default.plugin-egress"]);
    expect(r.commits).toHaveLength(1);
    expect(r.commits[0]!.options).not.toHaveProperty("authorized");
  });

  test("independent_transaction_rules_still_apply_at_commit: another rule's ask of the commit still asks", async () => {
    const { port, got } = grantsFor("default.plugin-egress", 1);
    const txAsk: Rule = { id: "local.tx", effect: "ask", command: "rpc:tx.commit", layer: "local", source: "agent.rules.add", createdAt: 1 };
    const r = await rig({ policies: production({ grants: port, source: () => ({ layers: () => ({ rules: [...DEFAULT_RULES, txAsk], projects: new Map() }) }) }) });
    expect(asked(await run(r, "edit", { out: emptyTx }))).toContain("local.tx");
    expect(got.asked.map((a) => a.rule)).toEqual(["default.plugin-egress", "local.tx"]);
  });

  test("run_authorization_is_for_exactly_its_commit: another principal, command or branch is asked", async () => {
    const policy = commandRules({ layers: () => ({ rules: DEFAULT_RULES, projects: new Map() }) }, NO_SESSIONS, { plugins: { of: () => ({ version: "1.0.0", perms: ["net"], unasked: false, grants: "g", egress: ["net:"] }) } });
    const authorized = { job: "j1", principal: { kind: AGENT.kind, id: AGENT.id }, plugin: `${ID}@1.0.0`, command: "edit", projectId: "01P", branch: "main" };
    const commit = (o: { principal?: Principal; command?: string; branch?: string }) => {
      const input: PolicyInput = { tag: "tx.commit", rule: ruleOf("tx.commit"), principal: o.principal ?? AGENT, payload: { projectId: "01P", tx: { branch: o.branch ?? "main", ops: [] } }, projects: PROJECTS, projectIds: ["01P"], host: { via: { plugin: `${ID}@1.0.0`, command: o.command ?? "edit" }, dryRun: false, authorized } };
      return Effect.runPromise(policy(input)) as Promise<{ ask?: { rule: string } } | undefined>;
    };
    expect((await commit({}))?.ask).toBeUndefined();
    expect((await commit({ principal: { ...AGENT, id: "01H0000000000000000000000X" } }))?.ask?.rule).toBe("default.plugin-egress");
    expect((await commit({ command: "look" }))?.ask?.rule).toBe("default.plugin-egress");
    expect((await commit({ branch: "other" }))?.ask?.rule).toBe("default.plugin-egress");
  });

  test("grant_spent_once_plugin_code_may_run: a failure after the job is submitted keeps the grant used; one before gives it back", async () => {
    const { port, got } = grantsFor("default.plugin-egress", 3);
    const r = await rig({ policies: production({ grants: port }) });
    // The plugin fails: its code ran, the grant stays used.
    expect(errorOf(await run(r, "look", { fail: JSON.stringify({ code: "PLUGIN_COMMAND_FAILED", message: "boom" }) }))).toBeDefined();
    expect(jobsOf(r)).toHaveLength(1);
    expect(got.restored).toBe(0);
    // Arguments the schema refuses: nothing ran, the grant is given back.
    expect(errorOf(await r.run("look", { op: "nope" }))?.code).toBe("PLUGIN_COMMAND_ARGS");
    expect(jobsOf(r)).toHaveLength(1);
    expect(got.restored).toBe(1);
  });
});

describe("remembered lifts bound to the approved egress (finding 5)", () => {
  let dir: string;
  let control: ControlStore;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "egress-bound-"));
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  });
  afterEach(() => {
    control.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const P = "01P";
  const SESSION = { id: "S1", projectId: P, role: "editor", mode: "draft" } as unknown as Session;

  test("remembered_lift_bound_to_approved_egress: an update that widens the egress asks again; an unresolved plugin is never lifted", async () => {
    const tables = new PluginTables(control);
    tables.addPlugin({ id: "@acme/net", version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked: false, installedBy: "console:console", installedAt: 0 });
    const grant = (origins: string[]) => tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ perm: "net", origins })], "console:console", 0);
    grant(["https://a.example"]);
    const store = new RuleStore(control.db);
    const layers = new LayeredRules({ serverData: dir, store, roles: BUNDLED_ROLES, dirOf: () => undefined });
    const deps = { ruleStore: store, sessions: { get: () => SESSION }, dirOf: () => undefined, audit: { append: () => {} } as never, clock: manualClock(1) };
    const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
    const records = pluginRecordsFor(control);
    // The card the egress ask opened: it shows the plugin's egress, which the remember binds.
    const card = { id: "A1", sessionId: "S1", kind: "rule", status: "open", subject: { command: "plugin:@acme/net/fetch", rpc: "plugin.command.run", rule: "default.plugin-egress", layer: "default", egress: { plugin: "@acme/net", tokens: records.of("@acme/net")!.egress } }, argsHash: "h", requestedAt: 0, expiresAt: 1 } as unknown as Approval;
    await rememberNow(deps, card, "allow", "projectLocal", PERSON);
    const decide = () => Effect.runPromise(commandRules(layers, { get: () => SESSION }, { plugins: records })({ tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal: { ...AGENT, id: "S1" }, payload: { projectId: P, name: "plugin:@acme/net/fetch", args: {} }, projects: PROJECTS, projectIds: [P] })) as Promise<{ ask?: { rule: string } } | undefined>;
    expect((await decide())?.ask).toBeUndefined();
    // Narrower or equal: still lifted. Another origin: asked again, as Task 2 resets the tick.
    grant(["https://b.example", "https://a.example"]);
    expect((await decide())?.ask?.rule).toBe("default.plugin-egress");
    grant(["https://a.example"]);
    expect((await decide())?.ask).toBeUndefined();
    // A remembered allow of the name without a binding (a card that showed no egress) lifts no egress ask.
    const old = { ...card, id: "A2", subject: { command: "plugin:@acme/net/other", rpc: "plugin.command.run", rule: "role.x", layer: "role" } } as unknown as Approval;
    await rememberNow(deps, old, "allow", "projectLocal", PERSON);
    const other = () => Effect.runPromise(commandRules(layers, { get: () => SESSION }, { plugins: records })({ tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal: { ...AGENT, id: "S1" }, payload: { projectId: P, name: "plugin:@acme/net/other", args: {} }, projects: PROJECTS, projectIds: [P] })) as Promise<{ ask?: { rule: string } } | undefined>;
    expect((await other())?.ask?.rule).toBe("default.plugin-egress");
    // The plugin's record cannot be read: no lift.
    tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ origins: ["https://a.example"] })], "console:console", 0);
    expect((await decide())?.ask?.rule).toBe("default.plugin-egress");
  });

  test("egress_card_shows_plugin_egress: the ask carries the plugin's egress for its card", async () => {
    const recs: PluginRecords = { of: () => ({ version: "1.0.0", perms: ["net"], unasked: false, grants: "g", egress: ["net:https://a.example"] }) };
    const out = (await Effect.runPromise(commandRules({ layers: () => ({ rules: DEFAULT_RULES, projects: new Map() }) }, NO_SESSIONS, { plugins: recs })({ tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal: AGENT, payload: { projectId: P, name: "plugin:@acme/net/fetch", args: {} }, projects: PROJECTS, projectIds: [P] }))) as { ask?: unknown };
    expect(out.ask).toMatchObject({ egress: { plugin: "@acme/net", tokens: ["net:https://a.example"] }, authorization: { plugin: "@acme/net", version: "1.0.0", grants: "g", entry: "fetch" } });
  });
});

describe("names and layers (findings 6, 7)", () => {
  let dir: string;
  let control: ControlStore;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "egress-names-"));
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  });
  afterEach(() => {
    control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  test("sessionless_ask_production_wiring: a hook credential's call into a net plugin is APPROVAL_REQUIRED naming default, through the server's layers and records", async () => {
    const tables = new PluginTables(control);
    tables.addPlugin({ id: "@acme/net", version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked: false, installedBy: "console:console", installedAt: 0 });
    tables.setGrants("@acme/net", "1.0.0", [JSON.stringify(NET)], "console:console", 0);
    const policy = commandRules(layersOf(control, dir), NO_SESSIONS, { plugins: pluginRecordsFor(control) });
    const reached: unknown[] = [];
    const h = chainHarness({ 1: AGENT }, { projects: PROJECTS, policies: [policy], pluginCommands: { writes: () => Effect.succeed(false) } }, () => ({ "plugin.command.run": (p: unknown) => Effect.sync(() => reached.push(p)) }));
    const reason = asked(await h.call(1, "plugin.command.run", { projectId: "01P", name: "plugin:@acme/net/fetch", args: {} }));
    expect(reason).toContain("default.plugin-egress");
    expect(reason).toContain("default layer");
    expect(reached).toHaveLength(0);
    // Ticked by a person: the same call goes through.
    control.db.prepare("UPDATE plugins SET agentsUnasked = 1 WHERE id = ?").run("@acme/net");
    expect(asked(await h.call(1, "plugin.command.run", { projectId: "01P", name: "plugin:@acme/net/fetch", args: {} }))).toBeUndefined();
    expect(reached).toHaveLength(1);
  });

  test("higher_layer_rule_on_old_name_wins: a project ask of analysis.run is named over the default ask of the plugin's name; a deny on it still refuses", () => {
    const recs: PluginRecords = { of: () => ({ version: "1.0.0", perms: ["net"], unasked: false, grants: "g", egress: ["net:"] }) };
    const reach = { kind: "plugin" as const, id: "@acme/asr", record: recs.of("@acme/asr")! };
    const names = ["plugin:@acme/asr/analyze:transcribe", "analysis.run", "rpc:analysis.run"];
    const resolved = { branches: [], refs: new Map(), bytes: 0, plugin: reach, plugins: new Map([[names[0]!, reach]]) };
    const ask = (layer: Rule["layer"], effect: Rule["effect"] = "ask"): Rule => ({ id: `${layer}.x`, effect, command: "analysis.run", layer, source: layer, createdAt: 0 });
    expect(new RuleSet([...DEFAULT_RULES, ask("project")]).decide(names, undefined, resolved)).toMatchObject({ effect: "ask", layer: "project", command: "analysis.run" });
    expect(new RuleSet([...DEFAULT_RULES, ask("user", "deny")]).decide(names, undefined, resolved)).toMatchObject({ effect: "deny", layer: "user" });
    // On a tie of layers, the plugin's name (first) is the card's.
    expect(new RuleSet([...DEFAULT_RULES, ask("default")]).decide(names, undefined, resolved)).toMatchObject({ effect: "ask", command: names[0], rule: { id: "default.plugin-egress" } });
  });

  test("hook_match_on_old_name: a PreCommand hook matching analysis.run fires for a plugin analyzer's run named plugin-first", async () => {
    const restore = setAnalyzerSource(() => [{ id: "@acme/asr:transcribe", plugin: { id: "@acme/asr", version: "1.0.0", source: "registry", bundled: false }, grants: [], contribution: { id: "transcribe", artifact: "transcript", appliesTo: { languages: ["en"] } } as unknown as AnalyzerContribution, models: [] }]);
    try {
      const fired: Array<{ names: readonly string[] | undefined; payload: unknown }> = [];
      const hooks = chainHooks({ engine: { fire: (_e, at, payload) => Effect.sync(() => (fired.push({ names: at.names, payload }), { ran: 0 }) as never), observe: () => {} }, sessions: NO_SESSIONS, reviews: () => undefined });
      const payload = { projectId: "01P", asset: "a1", kind: "transcript", language: "en", analyzer: "@acme/asr:transcribe" };
      await Effect.runPromise(hooks.preCommand({ tag: "analysis.run", rule: ruleOf("analysis.run"), principal: AGENT, payload, projects: PROJECTS, projectIds: ["01P"] }));
      expect(fired).toHaveLength(1);
      expect(fired[0]!.names?.[0]).toBe("plugin:@acme/asr/analyze:transcribe");
      expect(fired[0]!.names).toContain("analysis.run");
      expect(fired[0]!.payload).toMatchObject({ rpc: "analysis.run", command: "plugin:@acme/asr/analyze:transcribe", commands: expect.arrayContaining(["analysis.run"]) });
    } finally {
      restore();
    }
  });
});
