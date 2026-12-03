// The `default` rule layer (8J Task 4, Decision 6; plugins-first-class §3.2, §6.3 M5): compiled-in
// rules every `agent` principal meets, with or without a session (a hook's or a workflow's
// session-less credential too), last in the tie-break order. Role files hold none of them and may
// neither drop nor redefine one: a role rule id starting `default.` is `ROLE_INVALID {reason: reservedId}`.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { commandRules } from "../src/agent/command-rules.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { loadRoles } from "../src/agent/roles.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LAYER_ORDER, LayeredRules, NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import "../src/agent/store.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { chainHarness } from "./support/chain-harness.ts";
import { AGENTS_PACK, BUNDLED_ROLES, ROLES_DIR } from "./support/agents-pack.ts";

const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "plugin.read"], projects: ["01P"], branches: ["br1"], human: false };
/** A hook's `fin` credential: an agent principal no session stands behind (7F Task 5). */
const HOOK: Principal = { kind: "agent", id: "01H0000000000000000000000H", scopes: ["project.read", "plugin.read"], projects: ["01P"], branches: "*", human: false };
const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
const SESSIONS = { get: (id: string) => (id === SESSION.id ? SESSION : undefined) };

let dir: string;
let control: ControlStore;
let layered: LayeredRules;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-default-layer-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  layered = new LayeredRules({ serverData: dir, store: new RuleStore(control.db), roles: BUNDLED_ROLES, dirOf: () => undefined });
});

afterEach(() => {
  control.close();
  rmSync(dir, { recursive: true, force: true });
});

const input = (principal: Principal, tag: string, payload: Record<string, unknown>): PolicyInput => ({ tag: tag as PolicyInput["tag"], rule: ruleOf(tag as PolicyInput["tag"]), principal, payload, projects: PROJECTS, projectIds: ["01P"] });
const decide = (principal: Principal, tag: string, payload: Record<string, unknown>) => Effect.runPromiseExit(commandRules(layered, SESSIONS)(input(principal, tag, payload)));
const denial = (e: Exit.Exit<unknown, unknown>) => (Exit.isSuccess(e) ? (e.value as { deny?: { code: string; details: Record<string, unknown> } } | undefined)?.deny : undefined);

describe("the default layer binds every agent principal", () => {
  test("default_layer_binds_session_agent: a session's call meets default.plugin-install in the default layer", async () => {
    const ids = layered.layers({ session: SESSION, projectIds: ["01P"] }).rules.filter((r) => r.layer === "default").map((r) => r.id);
    expect(ids).toEqual(expect.arrayContaining(["default.plugin-install", "default.render-long-draft", "default.plugin-egress"]));
    const d = denial(await decide(AGENT, "plugin.install", { planId: "p", digest: "d", challenge: "c" }));
    expect(d).toMatchObject({ code: "RULE_DENIED", details: { rule: "default.plugin-install", layer: "default" } });
  });

  test("default_layer_binds_hook_credential: a session-less credential meets default.plugin-install too", async () => {
    // No session: the role layer never reaches it, the default layer does.
    const rules = layered.layers({ projectIds: ["01P"] }).rules;
    expect(rules.some((r) => r.layer === "role")).toBe(false);
    expect(rules.filter((r) => r.layer === "default").map((r) => r.id)).toContain("default.plugin-install");
    const d = denial(await decide(HOOK, "plugin.install", { planId: "p", digest: "d", challenge: "c" }));
    expect(d).toMatchObject({ code: "RULE_DENIED", details: { rule: "default.plugin-install", layer: "default" } });
  });

  test("the default rules are the server's: layer default, source default, never a role's", () => {
    for (const r of DEFAULT_RULES) {
      expect(r.id.startsWith("default.")).toBe(true);
      expect(r).toMatchObject({ layer: "default", source: "default" });
    }
    expect(DEFAULT_RULES.map((r) => r.id).sort()).toEqual(["default.plugin-egress", "default.plugin-install", "default.render-long-draft"]);
  });

  test("ask_without_run_is_approval_required_naming_default: a session-less ask is APPROVAL_REQUIRED naming the rule and the layer default", async () => {
    // The server's own wiring: its rule layers and the plugins' records over control.db, a net plugin installed.
    const tables = new PluginTables(control);
    tables.addPlugin({ id: "@acme/net", version: "1.0.0", source: "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked: false, installedBy: "console:console", installedAt: 0 });
    tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ perm: "net", origins: ["https://api.example.org"] })], "console:console", 0);
    const policy = commandRules(layered, SESSIONS, { plugins: pluginRecordsFor(control) });
    const reached: unknown[] = [];
    const h = chainHarness({ 1: HOOK }, { projects: PROJECTS, policies: [policy], pluginCommands: { writes: () => Effect.succeed(false) } }, () => ({ "plugin.command.run": (p: unknown) => Effect.sync(() => reached.push(p)) }));
    const out = await h.call(1, "plugin.command.run", { projectId: "01P", name: "plugin:@acme/net/fetch", args: {} });
    expect(Exit.isFailure(out)).toBe(true);
    const text = JSON.stringify(Exit.isFailure(out) ? out.cause : null);
    expect(text).toContain("APPROVAL_REQUIRED");
    expect(text).toContain("default.plugin-egress");
    expect(text).toContain("default layer");
    expect(reached).toHaveLength(0);
  });
});

describe("role files and the default layer", () => {
  test("role_files_hold_no_default_rules: the seven bundled roles carry no default.* rule", () => {
    expect(BUNDLED_ROLES.size).toBe(7);
    for (const role of BUNDLED_ROLES.values()) expect(role.rules.filter((r) => r.id.startsWith("default.")), role.name).toEqual([]);
  });

  test("role_file_cannot_drop_or_redefine_default: a default.* id is ROLE_INVALID reservedId; a role without them still meets them", () => {
    const roles = join(dir, "roles");
    mkdirSync(roles);
    const editor = JSON.parse(readFileSync(new URL("editor.json", ROLES_DIR), "utf8")) as { name: string; rules: unknown[]; spawn?: unknown };
    const write = (rules: unknown[]) => writeFileSync(join(roles, "editor.json"), JSON.stringify({ ...editor, rules, spawn: undefined }));
    // Redefining one: refused.
    write([{ id: "default.plugin-install", effect: "allow", command: "render" }]);
    expect(() => loadRoles(new URL(`file://${roles}/`), AGENTS_PACK)).toThrow(expect.objectContaining({ code: "ROLE_INVALID", details: expect.objectContaining({ field: "rules[0].id", reason: "reservedId" }) }));
    write([{ id: "default.other", effect: "ask", command: "render" }]);
    expect(() => loadRoles(new URL(`file://${roles}/`), AGENTS_PACK)).toThrow(expect.objectContaining({ code: "ROLE_INVALID", details: expect.objectContaining({ reason: "reservedId" }) }));
    // Dropping them: the role holds none, the layer still applies to its sessions.
    write([]);
    const own = loadRoles(new URL(`file://${roles}/`), AGENTS_PACK);
    const store = new RuleStore(control.db);
    const rules = new LayeredRules({ serverData: dir, store, roles: own, dirOf: () => undefined }).layers({ session: SESSION, projectIds: ["01P"] }).rules;
    expect(rules.find((r) => r.id === "default.plugin-install")).toMatchObject({ layer: "default", effect: "deny" });
  });

  test("layer_order_tie_break_default_last: an ask of the role layer and one of the default layer on one name: the role's is named", () => {
    expect(LAYER_ORDER.at(-1)).toBe("default");
    expect(LAYER_ORDER.indexOf("role")).toBe(LAYER_ORDER.length - 2);
    const of = (layer: Rule["layer"], id: string): Rule => ({ id, effect: "ask", command: "render", layer, source: layer, createdAt: 0 });
    const set = new RuleSet([of("default", "default.x"), of("role", "role.x")]);
    expect(set.decide(["render"], SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "ask", layer: "role", rule: { id: "role.x" } });
    // A deny anywhere still wins over an ask, the default layer's included.
    const deny: Rule = { ...of("default", "default.d"), effect: "deny" };
    expect(new RuleSet([of("managed", "m.x"), deny]).decide(["render"], SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "deny", layer: "default" });
  });
});
