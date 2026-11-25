// The built-in managed ask on a gc deletion (#731 (b)): `workspace.gc` with a list, and
// `agent.session.delete {gcWorkspace}`, by any principal that is no person (an agent session, a
// session-less agent credential, a role without a gc rule, an MCP or plugin principal) asks a
// person whatever the role, local, project and user layers allow and whatever a remembered allow
// says; only an explicit managed `allow` of `workspace.gc` lifts it. A person's call and a dry
// run are never asked. The chain's card and the session-less `APPROVAL_REQUIRED` are
// `workspace-server.test.ts`'s.
import type { Principal, Rule, RuleLayer, Session } from "@finisher/contracts";
import { ruleOf } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { commandRules } from "../src/agent/command-rules.ts";
import { BUILTIN_GC_RULE, type Lifts, type RuleSource } from "../src/agent/rules.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { LOCAL } from "../src/principal.ts";

const rule = (layer: RuleLayer, effect: Rule["effect"], command: string, where?: Rule["where"], id = `${layer}.${effect}.${command}`): Rule => ({
  id,
  effect,
  command,
  ...(where === undefined ? {} : { where }),
  layer,
  source: layer,
  createdAt: 0,
});

const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "project.write"], projects: ["01P"], branches: ["br1"], human: false };
/** A hand-minted agent credential: no session. */
const SESSIONLESS: Principal = { ...AGENT, id: "01CRED00000000000000000000" };
const MCP: Principal = { ...AGENT, kind: "mcp", id: "01MCP000000000000000000000" };
const PLUGIN: Principal = { ...AGENT, kind: "plugin", id: "@acme/tools" };

const PROJECTS: ChainProjects = {
  isOpen: () => true,
  dirOf: () => undefined,
  resolveBranch: (_, ref) => Effect.succeed(ref),
  branches: () => Effect.succeed([]),
};

const LIST = { hash: "sha256:ab", count: 1, bytes: 1, paths: ["workspace/S/a.png"] };

const outcome = (rules: readonly Rule[], o: { tag?: string; payload?: Record<string, unknown>; principal?: Principal; lifts?: Lifts } = {}) => {
  const source: RuleSource = { layers: () => ({ rules, projects: new Map(), ...(o.lifts === undefined ? {} : { lifts: o.lifts }) }) };
  const tag = (o.tag ?? "workspace.gc") as PolicyInput["tag"];
  const input: PolicyInput = { tag, rule: ruleOf(tag), principal: o.principal ?? AGENT, payload: o.payload ?? { projectId: "01P", list: LIST }, projects: PROJECTS, projectIds: ["01P"] };
  return Effect.runPromise(commandRules(source, { get: (id) => (id === SESSION.id ? SESSION : undefined) })(input));
};

const asksBuiltin = { ask: { command: "workspace.gc", rule: BUILTIN_GC_RULE.id, layer: "managed" } };

describe("the built-in gc ask (#731)", () => {
  test("it is a managed-layer ask named builtin.workspace-gc", () => {
    expect(BUILTIN_GC_RULE).toMatchObject({ id: "builtin.workspace-gc", effect: "ask", command: "workspace.gc", layer: "managed" });
  });

  test("a role without default.workspace-gc, no rules at all, still asks", async () => {
    expect(await outcome([])).toMatchObject(asksBuiltin);
    expect(await outcome([rule("role", "ask", "render")])).toMatchObject(asksBuiltin);
  });

  test("a session-less agent credential, an MCP and a plugin principal are asked too", async () => {
    for (const principal of [SESSIONLESS, MCP, PLUGIN]) expect(await outcome([], { principal }), principal.kind).toMatchObject(asksBuiltin);
  });

  test("role JSON, local, project and user allows do not lift it", async () => {
    for (const layer of ["role", "local", "project", "user"] as const) {
      for (const command of ["workspace.gc", "rpc:workspace.gc", "workspace.*", "**"]) {
        expect(await outcome([rule(layer, "allow", command)]), `${layer} ${command}`).toMatchObject(asksBuiltin);
      }
    }
  });

  test("a remembered allow does not lift it", async () => {
    for (const command of ["workspace.gc", "rpc:workspace.gc"]) {
      const lift = rule("local", "allow", command, undefined, `remembered.${command}`);
      expect(await outcome([lift], { lifts: { remembered: new Map([[lift, { projectId: "01P" }]]), projectIds: ["01P"] } }), command).toMatchObject(asksBuiltin);
    }
  });

  test("an explicit managed allow of workspace.gc lifts it; a managed glob does not", async () => {
    for (const command of ["workspace.gc", "rpc:workspace.gc"]) expect(await outcome([rule("managed", "allow", command)]), command).toBeUndefined();
    for (const command of ["workspace.*", "**", "rpc:*"]) expect(await outcome([rule("managed", "allow", command)]), command).toMatchObject(asksBuiltin);
    // Its `where` must hold.
    expect(await outcome([rule("managed", "allow", "workspace.gc", { mode: "auto" })])).toMatchObject(asksBuiltin);
    expect(await outcome([rule("managed", "allow", "workspace.gc", { mode: "draft" })])).toBeUndefined();
    // For a session-less credential and an MCP principal too.
    for (const principal of [SESSIONLESS, MCP]) expect(await outcome([rule("managed", "allow", "workspace.gc")], { principal }), principal.kind).toBeUndefined();
  });

  test("the managed allow lifts only the built-in: another layer's ask on workspace.gc stands, and a deny anywhere wins", async () => {
    expect(await outcome([rule("managed", "allow", "workspace.gc"), rule("user", "ask", "workspace.gc")])).toMatchObject({ ask: { rule: "user.ask.workspace.gc", layer: "user" } });
    const denied = await outcome([rule("role", "deny", "workspace.gc")]);
    expect(denied).toHaveProperty("deny");
    expect((denied as { deny: { code: string } }).deny.code).toBe("RULE_DENIED");
  });

  test("a dry run, and a person's call, are never asked", async () => {
    expect(await outcome([], { payload: { projectId: "01P", dryRun: true } })).toBeUndefined();
    expect(await outcome([], { principal: LOCAL })).toBeUndefined();
  });

  test("agent.session.delete with gcWorkspace asks a non-person; without it, or from a person, it does not", async () => {
    const del = (gcWorkspace: boolean | undefined, principal: Principal = AGENT) =>
      outcome([], { tag: "agent.session.delete", principal, payload: { sessionId: SESSION.id, challenge: "x", ...(gcWorkspace === undefined ? {} : { gcWorkspace }) } });
    expect(await del(true)).toMatchObject(asksBuiltin);
    expect(await del(true, MCP)).toMatchObject(asksBuiltin);
    expect(await del(false)).toBeUndefined();
    expect(await del(undefined)).toBeUndefined();
    expect(await del(true, LOCAL)).toBeUndefined();
  });

  test("other commands of a non-agent principal see no rules (unchanged)", async () => {
    expect(await outcome([rule("user", "deny", "render")], { tag: "workspace.list", payload: { projectId: "01P" }, principal: MCP })).toBeUndefined();
  });
});
