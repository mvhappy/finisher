// Command rules bind `mcp` principals (8J Task 4b, Decision 6; plugins-first-class §14.0 design
// addition 5, §6.3 M5): an external agent calling through MCP meets the managed, local, project,
// user and default layers as a session-less agent credential does, never a role layer (it has no
// session, and its id is never read as one). An `ask` for it is `APPROVAL_REQUIRED` (agent §7.3):
// there is no session to hold a card. A person's remembered allow lifts it per project.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Approval, type JobView, type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock } from "../src/agent/clock.ts";
import { commandRules, type RuleSessions } from "../src/agent/command-rules.ts";
import { rememberNow } from "../src/agent/remember.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import "../src/agent/store.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { egressAdmission, type PluginAuthorization } from "../src/agent/egress-authorization.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import { egressRefusal } from "../src/plugins/host/program.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { approvalRequired } from "../src/chain/fixes.ts";
import { chainHarness } from "./support/chain-harness.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const P = "01P";
const Q = "01Q";
const SESSION = { id: "01S0000000000000000000000S", projectId: P, role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
/** An MCP client's credential, confined to its project. */
const mcp = (projectId = P, id = "01M0000000000000000000000M"): Principal => ({ kind: "mcp", id, scopes: ["project.read", "plugin.read", "jobs.submit"], projects: [projectId], branches: "*", human: false });
const PERSON: Principal = { kind: "console", id: "owner", subject: "owner", scopes: [], projects: "*", branches: "*", human: true } as Principal;
const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };

let dir: string;
let control: ControlStore;
let store: RuleStore;
let layered: LayeredRules;
/** Every id the policy asked the session store for. */
let read: string[];
let sessions: RuleSessions;
let tables: PluginTables;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-rules-mcp-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  store = new RuleStore(control.db);
  layered = new LayeredRules({ serverData: dir, store, roles: BUNDLED_ROLES, dirOf: () => undefined });
  read = [];
  sessions = {
    get: (id) => {
      read.push(id);
      return id === SESSION.id ? SESSION : undefined;
    },
  };
  // A net plugin the person did not tick "agents may call this plugin unasked" for.
  tables = new PluginTables(control);
  tables.addPlugin({ id: "@acme/net", version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked: false, installedBy: "console:console", installedAt: 0 });
  tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ perm: "net", origins: ["https://api.example.org"] })], "console:console", 0);
});

afterEach(() => {
  control.close();
  rmSync(dir, { recursive: true, force: true });
});

const policy = () => commandRules(layered, sessions, { plugins: pluginRecordsFor(control) });
const input = (principal: Principal, tag: string, payload: Record<string, unknown>, projectId = P): PolicyInput => ({ tag: tag as PolicyInput["tag"], rule: ruleOf(tag as PolicyInput["tag"]), principal, payload, projects: PROJECTS, projectIds: [projectId] });
type Out = { ask?: { rule: string; layer: string; command: string }; deny?: { code: string; details: Record<string, unknown> } } | undefined;
const decide = async (principal: Principal, tag: string, payload: Record<string, unknown>, projectId = P): Promise<Out> => (await Effect.runPromise(policy()(input(principal, tag, payload, projectId)))) as Out;
const fetchRun = (projectId = P) => ({ projectId, name: "plugin:@acme/net/fetch", args: {} });
const INSTALL = { planId: "p", digest: "d", challenge: "c" };

describe("an mcp principal meets the command rules", () => {
  test("mcp_net_plugin_call_asks: an MCP call of a net plugin's command (agentsUnasked 0) is APPROVAL_REQUIRED naming default.plugin-egress", async () => {
    expect(await decide(mcp(), "plugin.command.run", fetchRun())).toMatchObject({ ask: { rule: "default.plugin-egress", layer: "default", command: "plugin:@acme/net/fetch" } });
    // Through the chain: no session holds a card, so the call is not run and the answer says so.
    const reached: unknown[] = [];
    const h = chainHarness({ 1: mcp() }, { projects: PROJECTS, policies: [policy()], pluginCommands: { writes: () => Effect.succeed(false) } }, () => ({ "plugin.command.run": (p: unknown) => Effect.sync(() => reached.push(p)) }));
    const out = await h.call(1, "plugin.command.run", fetchRun());
    expect(Exit.isFailure(out)).toBe(true);
    const text = JSON.stringify(Exit.isFailure(out) ? out.cause : null);
    expect(text).toContain("APPROVAL_REQUIRED");
    expect(text).toContain("default.plugin-egress");
    expect(text).not.toContain("APPROVAL_PENDING");
    expect(reached).toHaveLength(0);
  });

  test("mcp_egress_refusal_names_the_tick_command: the fix names what a person can do, not an app card that does not exist", async () => {
    const h = chainHarness({ 1: mcp() }, { projects: PROJECTS, policies: [policy()], pluginCommands: { writes: () => Effect.succeed(false) } }, () => ({ "plugin.command.run": () => Effect.void }));
    const out = await h.call(1, "plugin.command.run", fetchRun());
    const err = Exit.isFailure(out) ? (Exit.findErrorOption(out) as { value: { code: string; fix: string } }).value : undefined;
    expect(err?.code).toBe("APPROVAL_REQUIRED");
    expect(err?.fix).toContain("finisherd plugin agents @acme/net allow");
    expect(err?.fix).not.toContain("look at the request in the Finisher app");
  });

  test("mcp_unresolved_plugin_refusal_explains_no_card: an unknown analyzer's egress ask says no card holds it, naming no tick", () => {
    const e = approvalRequired("analysis.run", "a1", "r", { rule: "default.plugin-egress", command: "plugin:?/analyze:@nobody/x:transcribe" });
    expect(e.fix).toContain("No approval card holds this request");
    expect(e.fix).not.toContain("look at the request in the Finisher app");
    expect(e.fix).not.toContain("finisherd plugin agents");
    // Any other rule's session-less ask keeps its own text.
    expect(approvalRequired("history.checkpoint", "a2", "r", { rule: "r1", command: "checkpoint" }).fix).toContain("Finisher app");
  });

  test("mcp_remembered_allow_lifts: a person's remembered allow for the command and project lets the MCP call run; another project stays asked", async () => {
    const records = pluginRecordsFor(control);
    const deps = { ruleStore: store, sessions: { get: () => SESSION }, dirOf: () => undefined, audit: { append: () => {} } as never, clock: manualClock(1) };
    // The egress card a session in project P opened, which the person answered allow, remembered for the project.
    const card = {
      id: "A1",
      sessionId: SESSION.id,
      kind: "rule",
      status: "open",
      subject: { command: "plugin:@acme/net/fetch", rpc: "plugin.command.run", rule: "default.plugin-egress", rules: ["default.plugin-egress"], layer: "default", egress: { plugin: "@acme/net", version: "1.0.0", tokens: records.of("@acme/net")!.egress, tick: records.of("@acme/net")!.tick } },
      argsHash: "h",
      requestedAt: 0,
      expiresAt: 1,
    } as unknown as Approval;
    await rememberNow(deps, card, "allow", "projectLocal", PERSON);
    const lifted = await decide(mcp(P), "plugin.command.run", fetchRun(P));
    expect(lifted?.ask).toBeUndefined();
    expect(lifted?.deny).toBeUndefined();
    expect(await decide(mcp(Q), "plugin.command.run", fetchRun(Q), Q)).toMatchObject({ ask: { rule: "default.plugin-egress", layer: "default" } });
  });

  test("mcp_meets_default_plugin_install: plugin.install by an MCP client is RULE_DENIED by default.plugin-install", async () => {
    expect((await decide(mcp(), "plugin.install", INSTALL))?.deny).toMatchObject({ code: "RULE_DENIED", details: { rule: "default.plugin-install", layer: "default" } });
  });

  test("mcp_user_layer_deny_applies: a deny in the person's settings.json binds an MCP call", async () => {
    writeFileSync(join(dir, "settings.json"), JSON.stringify({ agents: { rules: [{ id: "u.no-net", effect: "deny", command: "plugin:@acme/net/fetch" }] } }));
    expect((await decide(mcp(), "plugin.command.run", fetchRun()))?.deny).toMatchObject({ code: "RULE_DENIED", details: { rule: "u.no-net", layer: "user" } });
  });

  test("mcp_has_no_role_layer: a role's deny binds its session's call, never an MCP call", async () => {
    // The editor role, given a deny of the plugin command: its sessions meet it, an MCP client does not.
    const roleDeny: Rule = { id: "role.no-fetch", effect: "deny", command: "plugin:@acme/net/fetch", layer: "role", source: "editor", createdAt: 0 };
    layered = new LayeredRules({ serverData: dir, store, roles: new Map([["editor", { ...BUNDLED_ROLES.get("editor")!, rules: [roleDeny] }]]), dirOf: () => undefined });
    const agent: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "plugin.read"], projects: [P], branches: ["br1"], human: false };
    expect((await decide(agent, "plugin.command.run", fetchRun()))?.deny).toMatchObject({ code: "RULE_DENIED", details: { rule: "role.no-fetch", layer: "role" } });
    expect(await decide(mcp(), "plugin.command.run", fetchRun())).toMatchObject({ ask: { rule: "default.plugin-egress", layer: "default" } });
  });

  test("mcp_id_never_read_as_session: an MCP id equal to a session's is never looked up, and meets no role layer", async () => {
    const roleDeny: Rule = { id: "role.no-fetch", effect: "deny", command: "plugin:@acme/net/fetch", layer: "role", source: "editor", createdAt: 0 };
    layered = new LayeredRules({ serverData: dir, store, roles: new Map([["editor", { ...BUNDLED_ROLES.get("editor")!, rules: [roleDeny] }]]), dirOf: () => undefined });
    const sameId = mcp(P, SESSION.id);
    expect(await decide(sameId, "plugin.command.run", fetchRun())).toMatchObject({ ask: { rule: "default.plugin-egress", layer: "default" } });
    expect((await decide(sameId, "plugin.install", INSTALL))?.deny).toMatchObject({ details: { layer: "default" } });
    expect(read).toEqual([]);
  });

  test("person_exempt_unchanged: a person's call meets no command rule", async () => {
    expect(await decide(PERSON, "plugin.command.run", fetchRun())).toBeUndefined();
    expect(await decide(PERSON, "plugin.install", INSTALL)).toBeUndefined();
    writeFileSync(join(dir, "settings.json"), JSON.stringify({ agents: { rules: [{ id: "u.no-net", effect: "deny", command: "plugin:@acme/net/fetch" }] } }));
    expect(await decide(PERSON, "plugin.command.run", fetchRun())).toBeUndefined();
    expect(read).toEqual([]);
  });
});

describe("an mcp principal's plugin job (8J Task 4b, dispatch)", () => {
  test("mcp_job_rechecked_at_dispatch: the person clears the tick after an MCP job was let through on it: the job is refused at dispatch", async () => {
    tables.setAgentsUnasked("@acme/net", true, 1);
    const out = (await Effect.runPromise(policy()(input(mcp(), "plugin.command.run", fetchRun())))) as { allow?: true; authorization?: PluginAuthorization } | undefined;
    expect(out?.authorization).toMatchObject({ plugin: "@acme/net", version: "1.0.0", basis: { kind: "tick" } });
    // As the handler submits it: the decision rides on the job's host-only state.
    const job = { id: "01JOB", kind: "plugin.command", owner: { kind: "mcp", id: mcp().id }, params: { command: "fetch" }, via: { plugin: "@acme/net@1.0.0" }, host: { egress: out!.authorization } } as unknown as JobView;
    const records = pluginRecordsFor(control);
    const dispatch = (j: JobView) => egressRefusal(j, "@acme/net", (id) => records.of(id));
    expect(dispatch(job)).toBeUndefined();
    tables.setAgentsUnasked("@acme/net", false, 2);
    expect(dispatch(job)).toMatchObject({ details: { reason: "egressUnchecked" } });
    // Undecided (queued without the check): refused too, as an agent's is.
    expect(dispatch({ ...job, host: undefined } as unknown as JobView)).toMatchObject({ details: { reason: "egressUnchecked" } });
    // A person's job of the same plugin is not re-checked.
    expect(dispatch({ ...job, host: undefined, owner: { kind: "console", id: "owner" } } as unknown as JobView)).toBeUndefined();
  });

  test("mcp_job_without_decision_refused_at_admission: an MCP owner's plugin.command job carrying no decision is refused, as an agent's", () => {
    const job = { kind: "plugin.command", via: { plugin: "@acme/net@1.0.0" } };
    expect(egressAdmission({ kind: "mcp" }, job)).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
    expect(egressAdmission({ kind: "agent" }, job)).toMatchObject({ code: "INTERNAL", details: { reason: "egressUnchecked" } });
    expect(egressAdmission({ kind: "console" }, job)).toBeUndefined();
  });
});
