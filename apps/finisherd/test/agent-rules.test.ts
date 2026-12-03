// Command rules (sub-project 7B Task 2, Decisions 3–5 and 7; spec §7.2): globs over command
// names, every layer combined (a `deny` anywhere wins, then `ask`, then `allow`), `where` on
// resolved values, and the stage-5 policy for agent principals whatever the transport.
import { execFile } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CredentialFile, Principal, Rule, RuleLayer, Session } from "@finisher/contracts";
import { RuleCommand, ruleOf } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, onTestFinished, test, vi } from "vitest";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { commandNaming, commandsOf } from "../src/agent/command-of.ts";
import { globMatch } from "../src/agent/glob.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { harnessLift, NOTHING_RESOLVED, type Resolved, type RuleSource, RuleSet } from "../src/agent/rules.ts";
import { settingsRules } from "../src/agent/trust.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { childEnv } from "../src/env.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { ALIAS_REGISTRY, aliasTx } from "./support/alias-registry.ts";
import { debugBin } from "./support/debug-bin.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

// --- Units --------------------------------------------------------------------------------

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

const decide = (rules: readonly Rule[], command: string, resolved: Resolved = NOTHING_RESOLVED, session: Session = SESSION) => new RuleSet(rules).decide([command], session, resolved);
const effect = (rules: readonly Rule[], command: string) => decide(rules, command).effect;

describe("units", () => {
  test("glob_matches_segments", () => {
    const yes: Array<[string, string]> = [
      ["render", "render"],
      ["asset.*", "asset.add"],
      ["asset.*", "asset.remove"],
      ["**", "asset.add"],
      ["**", "render"],
      ["**", "plugin:@acme/tools/x"],
      ["asset.**", "asset.add"],
      ["*.add", "marker.add"],
      ["caption.*", "caption.set-text"],
      ["rpc:history.*", "rpc:history.undo"],
      // `rpc:` is free text, as `plugin:` and `tool:` are: `rpc:*` is any RPC.
      ["rpc:*", "rpc:history.undo"],
      ["rpc:*", "rpc:jobs.submit"],
      ["plugin:@acme/*", "plugin:@acme/tools/trim-silence"],
      ["plugin:*/publish", "plugin:@acme/tools/publish"],
      ["tool:Bash(curl *)", "tool:Bash(curl https://example.com/a.b)"],
      ["tool:WebFetch", "tool:WebFetch"],
    ];
    const no: Array<[string, string]> = [
      ["render", "render.x"],
      ["render", "rende"],
      ["asset.*", "asset"],
      ["asset.*", "asset.add.x"],
      ["*", "asset.add"],
      ["asset.add", "Asset.add"],
      ["plugin:@acme/*", "plugin:@other/tools/x"],
      ["plugin:*/publish", "plugin:@acme/tools/unpublish"],
      ["tool:Bash(curl *)", "tool:Bash(wget x)"],
      ["tool:Bash(curl *)", "tool:Bash(curl x) && rm"],
      ["asset.(add)", "asset.add"],
      ["rpc:*", "render"],
      ["rpc:jobs.*", "rpc:history.undo"],
    ];
    for (const [p, n] of yes) expect(globMatch(p, n), `${p} ~ ${n}`).toBe(true);
    for (const [p, n] of no) expect(globMatch(p, n), `${p} !~ ${n}`).toBe(false);
    // No pattern makes a long name slow (no backtracking).
    const long = `tool:Bash(${"a".repeat(20_000)})`;
    const t0 = Date.now();
    expect(globMatch(`tool:${"*a".repeat(90)}*b`, long)).toBe(false);
    expect(Date.now() - t0).toBeLessThan(2000);
  });

  test("patterns_that_match_nothing_are_refused: uppercase in a command glob; a tool's name keeps its case", () => {
    const decode = Schema.decodeUnknownExit(RuleCommand);
    for (const bad of ["Render", "asset.Add", "rpc:History.undo", "plugin:@Acme/x", "RPC:history.undo"]) expect(decode(bad)._tag, bad).toBe("Failure");
    for (const good of ["render", "asset.*", "rpc:*", "plugin:@acme/*", "tool:Bash(curl *)", "tool:WebFetch"]) expect(decode(good)._tag, good).toBe("Success");
  });

  test("layers_matrix: deny anywhere, then ask, then allow; no match is allow; ties name the higher layer", () => {
    const layers: RuleLayer[] = ["managed", "local", "project", "user", "role"];
    for (const deny of layers) {
      for (const other of layers) {
        expect(effect([rule(other, "allow", "render"), rule(deny, "deny", "render")], "render"), `${deny} deny vs ${other} allow`).toBe("deny");
        expect(effect([rule(other, "ask", "render"), rule(deny, "deny", "render")], "render"), `${deny} deny vs ${other} ask`).toBe("deny");
        expect(effect([rule(other, "allow", "render"), rule(deny, "ask", "render")], "render"), `${deny} ask vs ${other} allow`).toBe("ask");
      }
    }
    expect(effect([], "render")).toBe("allow");
    expect(effect([rule("user", "deny", "asset.*")], "render")).toBe("allow");
    expect(effect([rule("user", "allow", "render")], "render")).toBe("allow");
    // A role's deny and ask always apply; its allow never overrides a user's ask.
    expect(effect([rule("role", "deny", "plugin.install")], "plugin.install")).toBe("deny");
    expect(effect([rule("role", "ask", "workspace.gc")], "workspace.gc")).toBe("ask");
    expect(effect([rule("role", "allow", "render"), rule("user", "ask", "render")], "render")).toBe("ask");
    // The winning rule is the highest layer's of the winning effect, whatever the order given.
    const o = decide([rule("role", "deny", "render"), rule("user", "deny", "render"), rule("managed", "deny", "**")], "render");
    expect(o).toMatchObject({ effect: "deny", layer: "managed", rule: { id: "managed.deny.**" } });
  });

  test("local_allow_does_not_override_project_deny", () => {
    expect(decide([rule("local", "allow", "render"), rule("project", "deny", "render")], "render")).toMatchObject({ effect: "deny", layer: "project" });
  });

  test("local_allow_does_not_override_project_ask", () => {
    expect(decide([rule("local", "allow", "render"), rule("project", "ask", "render")], "render")).toMatchObject({ effect: "ask", layer: "project" });
  });

  test("user_deny_beats_local_allow", () => {
    expect(decide([rule("local", "allow", "**"), rule("user", "deny", "asset.add")], "asset.add")).toMatchObject({ effect: "deny", layer: "user" });
  });

  test("managed_deny_cannot_be_overridden", () => {
    for (const lifter of ["local", "project", "user", "role"] as const) {
      expect(decide([rule(lifter, "allow", "plugin.install"), rule("managed", "deny", "plugin.*")], "plugin.install"), lifter).toMatchObject({ effect: "deny", layer: "managed" });
      expect(decide([rule(lifter, "allow", "render"), rule("managed", "ask", "render")], "render"), lifter).toMatchObject({ effect: "ask", layer: "managed" });
    }
  });

  test("a remembered allow of workspace.gc never lifts its ask (#668: a record written before its card stopped offering remember)", () => {
    for (const command of ["workspace.gc", "rpc:workspace.gc"]) {
      const lift = rule("local", "allow", command, undefined, `remembered.${command}`);
      const set = new RuleSet([lift, rule("role", "ask", "workspace.gc"), rule("role", "ask", "render")], { remembered: new Map([[lift, { projectId: "01P" }]]), projectIds: ["01P"] });
      expect(set.decide(["workspace.gc", "rpc:workspace.gc"], SESSION, NOTHING_RESOLVED), command).toMatchObject({ effect: "ask", layer: "role" });
    }
    // Any other command's remembered allow still lifts.
    const render = rule("local", "allow", "render", undefined, "remembered.render");
    expect(new RuleSet([render, rule("role", "ask", "render")], { remembered: new Map([[render, { projectId: "01P" }]]), projectIds: ["01P"] }).decide(["render"], SESSION, NOTHING_RESOLVED).effect).toBe("allow");
  });

  test("remembered_allow_lifts_ask: an exact remembered allow lifts asks below managed, never a deny or a managed ask", () => {
    // `remembered` is the set of allows whose record proves a person's `remember` wrote them.
    const lift = rule("local", "allow", "render", undefined, "remembered");
    const lifted = (rules: readonly Rule[], names: readonly string[] = ["render"], remembered: readonly Rule[] = [lift]) =>
      new RuleSet([lift, ...rules], { remembered: new Map(remembered.map((r) => [r, { projectId: "01P" }])), projectIds: ["01P"] }).decide(names, SESSION, NOTHING_RESOLVED);
    for (const layer of ["local", "project", "user", "role"] as const) {
      expect(lifted([rule(layer, "ask", "render")]).effect, `${layer} ask`).toBe("allow");
      expect(lifted([rule(layer, "ask", "*")]).effect, `${layer} ask glob`).toBe("allow");
      expect(lifted([rule(layer, "deny", "render")]), `${layer} deny`).toMatchObject({ effect: "deny", layer });
      // Not remembered: an allow like any other.
      expect(lifted([rule(layer, "ask", "render")], ["render"], []), `${layer} ask, plain allow`).toMatchObject({ effect: "ask", layer });
    }
    expect(lifted([rule("managed", "ask", "render")])).toMatchObject({ effect: "ask", layer: "managed" });
    expect(lifted([rule("managed", "ask", "render"), rule("user", "ask", "render")])).toMatchObject({ effect: "ask", layer: "managed" });
    expect(lifted([rule("managed", "deny", "**")])).toMatchObject({ effect: "deny", layer: "managed" });
    // Another name of the same call: its ask stands.
    expect(lifted([rule("user", "ask", "render"), rule("user", "ask", "rpc:jobs.submit")], ["render", "rpc:jobs.submit"])).toMatchObject({ effect: "ask", command: "rpc:jobs.submit" });
    expect(lifted([rule("user", "ask", "**")], ["render", "rpc:jobs.submit"])).toMatchObject({ effect: "ask", command: "rpc:jobs.submit" });
    // A remembered allow for another command, or one with a `where`, is not exact for this call.
    const other = rule("local", "allow", "export", undefined, "remembered.export");
    expect(lifted([rule("user", "ask", "render"), other], ["render"], [other])).toMatchObject({ effect: "ask" });
    const narrowed = rule("local", "allow", "render", { mode: "draft" }, "remembered.where");
    expect(lifted([rule("user", "ask", "render"), narrowed], ["render"], [narrowed])).toMatchObject({ effect: "ask" });
  });

  test("a remembered allow is pinned to its exact command: a glob in it lifts nothing", () => {
    const lifts = (r: Rule) => ({ remembered: new Map([[r, { projectId: "01P" }]]), projectIds: ["01P"] });
    const glob = rule("local", "allow", "rend*", undefined, "remembered.glob");
    expect(new RuleSet([glob, rule("user", "ask", "render")], lifts(glob)).decide(["render"], SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "ask" });
    const all = rule("local", "allow", "**", undefined, "remembered.all");
    expect(new RuleSet([all, rule("user", "ask", "**")], lifts(all)).decide(["render"], SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "ask" });
    const exact = rule("local", "allow", "render", undefined, "remembered.exact");
    expect(new RuleSet([exact, rule("user", "ask", "**")], lifts(exact)).decide(["render"], SESSION, NOTHING_RESOLVED).effect).toBe("allow");
  });

  test("a remembered allow lifts only the asks of its own project, and a session's only for that session", () => {
    const A = "01PA";
    const B = "01PB";
    const liftA = rule("local", "allow", "render", undefined, "remembered.A");
    const liftB = rule("local", "allow", "render", undefined, "remembered.B");
    const askA = rule("local", "ask", "render", undefined, "ask.A");
    const askB = rule("project", "ask", "render", undefined, "ask.B");
    const userAsk = rule("user", "ask", "render");
    const decideIn = (rules: readonly Rule[], projectIds: readonly string[], remembered: ReadonlyArray<readonly [Rule, { projectId: string; sessionId?: string }]>) =>
      new RuleSet(rules, { remembered: new Map(remembered), projectOf: new Map([[askA, A], [askB, B], [liftA, A], [liftB, B]]), projectIds }).decide(["render"], SESSION, NOTHING_RESOLVED);
    // A's own ask, and an ask of every project, in a call naming A alone: lifted.
    expect(decideIn([liftA, askA, userAsk], [A], [[liftA, { projectId: A }]]).effect).toBe("allow");
    // A call naming A and B: B's ask stands, and an ask of every project (B's too) stands.
    expect(decideIn([liftA, askA, askB], [A, B], [[liftA, { projectId: A }]])).toMatchObject({ effect: "ask", rule: askB });
    expect(decideIn([liftA, askA, userAsk], [A, B], [[liftA, { projectId: A }]])).toMatchObject({ effect: "ask", rule: userAsk });
    // Remembered for both: lifted.
    expect(decideIn([liftA, liftB, askA, askB, userAsk], [A, B], [[liftA, { projectId: A }], [liftB, { projectId: B }]]).effect).toBe("allow");
    // A session's remembered allow lifts nothing for another session.
    expect(decideIn([liftA, askA], [A], [[liftA, { projectId: A, sessionId: "01SOTHER" }]])).toMatchObject({ effect: "ask", rule: askA });
    expect(decideIn([liftA, askA], [A], [[liftA, { projectId: A, sessionId: SESSION.id }]]).effect).toBe("allow");
  });

  test("every name a call could be is evaluated: the strictest wins", () => {
    // A transaction padded with an `asset.add` is `batch`, `asset.add` and `rpc:tx.commit`.
    const names = commandsOf("tx.commit", { tx: { ops: [{ op: "marker.add" }, { op: "asset.add" }] } });
    expect(names).toEqual(expect.arrayContaining(["asset.add", "batch", "rpc:tx.commit"]));
    const set = new RuleSet([rule("user", "deny", "asset.add"), rule("local", "allow", "batch")]);
    expect(set.decide(names, SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "deny", command: "asset.add" });
    // A rule may name the RPC itself.
    expect(new RuleSet([rule("user", "deny", "rpc:tx.*")]).decide(names, SESSION, NOTHING_RESOLVED).effect).toBe("deny");
  });

  test("render_is_named_from_a_render_job: a deny render refuses it", () => {
    const names = commandsOf("jobs.submit", { kind: "media.render", project: "01P" });
    expect(names).toEqual(["render", "rpc:jobs.submit"]);
    expect(new RuleSet([rule("local", "deny", "render")]).decide(names, SESSION, NOTHING_RESOLVED)).toMatchObject({ effect: "deny", command: "render" });
    expect(new RuleSet([rule("local", "deny", "render")]).decide(commandsOf("jobs.submit", { kind: "media.look" }), SESSION, NOTHING_RESOLVED).effect).toBe("allow");
  });

  test("bundled_role_defaults_are_the_default_layer (8J Task 4)", () => {
    const editor = { rules: [...BUNDLED_ROLES.get("editor")!.rules, ...DEFAULT_RULES] };
    expect(effect(editor.rules, "plugin.install")).toBe("deny");
    // Neither layer carries a gc rule (#731): the built-in managed ask asks (`agent-rules-gc.test.ts`).
    expect(effect(editor.rules, "workspace.gc")).toBe("allow");
    // No rule on asset.add (7G OD2 removed `default.asset-add`).
    expect(effect(editor.rules, "asset.add")).toBe("allow");
    // `ask render` holds over 10 minutes in draft only.
    const long: Resolved = { ...NOTHING_RESOLVED, minutes: 11 };
    expect(decide(editor.rules, "render", long).effect).toBe("ask");
    expect(decide(editor.rules, "render", { ...NOTHING_RESOLVED, minutes: 10 }).effect).toBe("allow");
    expect(decide(editor.rules, "render", long, { ...SESSION, mode: "auto" }).effect).toBe("allow");
    // Unknown minutes: the condition does not hold.
    expect(decide(editor.rules, "render").effect).toBe("allow");
  });
});

const PROJECT_DIR = join(tmpdir(), "finisher-rules-unit-P");

/** Fake projects: `main`, `br1` beneath it, `br2` beneath `br1`; names resolve to ids. */
const PROJECTS: ChainProjects = {
  isOpen: () => true,
  dirOf: (id) => (id === "01P" ? PROJECT_DIR : undefined),
  resolveBranch: (_, ref) => (["main", "br1", "br2"].includes(ref) ? Effect.succeed(ref) : ref === "review" ? Effect.succeed("br2") : Effect.fail({ code: "BRANCH_NOT_FOUND" } as never)),
  branches: () => Effect.succeed([]),
};

const source = (rules: readonly Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });

function policyInput(tag: string, payload: Record<string, unknown>, principal: Principal = AGENT): PolicyInput {
  return { tag: tag as PolicyInput["tag"], rule: ruleOf(tag as PolicyInput["tag"]), principal, payload, projects: PROJECTS, projectIds: ["01P"] };
}

const outcome = (rules: readonly Rule[], tag: string, payload: Record<string, unknown>, options = {}, principal: Principal = AGENT) =>
  Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, options)(policyInput(tag, payload, principal)));

describe("the policy", () => {
  test("host_commit_names_its_plugin_command_and_dry_run (sp8b Task 9 review)", async () => {
    const commitOf = (host?: PolicyInput["host"]) =>
      Effect.runPromise(commandRules(source([rule("user", "deny", "plugin:@acme/*"), rule("user", "ask", "rpc:tx.commit")]), { get: (id) => (id === SESSION.id ? SESSION : undefined) })({ ...policyInput("tx.commit", { projectId: "01P", tx: { branch: "br1", ops: [] } }), ...(host === undefined ? {} : { host }) }));
    const via = { plugin: "@acme/tools@1.0.0", command: "go" };
    // The plugin host's commit is the plugin command too: its deny holds.
    expect(await commitOf({ via, dryRun: false })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // Without the host's channel there is no plugin command, only the ask on the RPC.
    expect(await commitOf()).toMatchObject({ ask: {} });
    const askOnly = (host?: PolicyInput["host"]) =>
      Effect.runPromise(commandRules(source([rule("user", "ask", "rpc:tx.commit")]), { get: (id) => (id === SESSION.id ? SESSION : undefined) })({ ...policyInput("tx.commit", { projectId: "01P", tx: { branch: "br1", ops: [] } }), ...(host === undefined ? {} : { host }) }));
    // The host's dry run keeps nothing: no card.
    expect(await askOnly({ via, dryRun: true })).toBeUndefined();
    expect(await askOnly({ via, dryRun: false })).toMatchObject({ ask: {} });
  });

  test("where_uses_resolved_values: a branch reference resolved per project, a render's minutes, an asset's bytes", async () => {
    const onReview = [rule("user", "deny", "checkpoint", { branch: "review" })];
    // `review` is br2: a checkpoint on br2 is refused, on br1 it is not.
    expect(await outcome(onReview, "history.checkpoint", { projectId: "01P", branch: "br2", name: "c" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await outcome(onReview, "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" })).toBeUndefined();
    // A reference that names no branch holds nowhere.
    expect(await outcome([rule("user", "deny", "checkpoint", { branch: "gone" })], "history.checkpoint", { projectId: "01P", branch: "br2", name: "c" })).toBeUndefined();
    // Reads count their branch too.
    expect(await outcome([rule("user", "deny", "rpc:snapshot.get", { branch: "main" })], "snapshot.get", { projectId: "01P", branch: "main" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // minutesOver on the resolved minutes.
    const long = [rule("role", "ask", "render", { minutesOver: 10, mode: "draft" })];
    const minutes = (m: number) => ({ minutes: () => Effect.succeed({ minutes: m }) });
    expect(await outcome(long, "jobs.submit", { kind: "media.render", project: "01P" }, minutes(11))).toMatchObject({ ask: {} });
    expect(await outcome(long, "jobs.submit", { kind: "media.render", project: "01P" }, minutes(9))).toBeUndefined();
    expect(await outcome(long, "jobs.submit", { kind: "media.render", project: "01P" })).toBeUndefined();
    // bytesOver on the files an asset.add adds.
    const big = [rule("user", "deny", "asset.add", { bytesOver: 1000 })];
    const sizes = (n: number) => ({ sizeOf: async () => n });
    const add = { projectId: "01P", tx: { branch: "br1", ops: [addAsset()] } };
    expect(await outcome(big, "tx.commit", add, sizes(5000))).toMatchObject({ deny: { details: { rule: "user.deny.asset.add", layer: "user", command: "asset.add" } } });
    expect(await outcome(big, "tx.commit", add, sizes(10))).toBeUndefined();
    // A relative path is the project folder's, as the store resolves it; an unknown size fails closed.
    const seen: string[] = [];
    const relative = { projectId: "01P", tx: { branch: "br1", ops: [{ ...addAsset(), path: "media/a.mov" }] } };
    expect(await outcome(big, "tx.commit", relative, { sizeOf: async (p: string) => (seen.push(p), 10) })).toBeUndefined();
    expect(seen).toEqual([join(PROJECT_DIR, "media", "a.mov")]);
    expect(await outcome(big, "tx.commit", add, { sizeOf: async () => undefined })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await outcome([rule("user", "ask", "asset.add", { bytesOver: 1000 })], "tx.commit", add, { sizeOf: async () => undefined })).toMatchObject({ ask: {} });
    // A call that adds no file is 0 bytes: the condition does not hold.
    expect(await outcome([rule("user", "deny", "**", { bytesOver: 0 })], "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" })).toBeUndefined();
    // mode and preset are the session's.
    expect(await outcome([rule("user", "deny", "checkpoint", { mode: "auto" })], "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" })).toBeUndefined();
    expect(await outcome([rule("user", "deny", "checkpoint", { preset: "openrouter" })], "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" })).toMatchObject({ deny: {} });
  });

  test("resolves_only_for_deciding_rules (#342): a call no where.branch rule can decide opens no engine", async () => {
    const asked: string[] = [];
    const counting: ChainProjects = { ...PROJECTS, resolveBranch: (p, ref) => (asked.push(ref), PROJECTS.resolveBranch(p, ref)) };
    const run = (rules: readonly Rule[], tag: string, payload: Record<string, unknown>, options = {}) =>
      Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, options)({ ...policyInput(tag, payload), projects: counting }));
    const everywhere = [rule("user", "deny", "**", { branch: "review" })];
    // `project.list` (the session's project, no branch named) and a read naming none resolve nothing.
    expect(await run(everywhere, "project.list", {})).toBeUndefined();
    expect(await run(everywhere, "snapshot.get", { projectId: "01P" })).toBeUndefined();
    expect(asked).toEqual([]);
    // An allow never decides; a rule whose command does not match the call does not either.
    expect(await run([rule("user", "allow", "**", { branch: "review" })], "history.checkpoint", { projectId: "01P", branch: "br2", name: "c" })).toBeUndefined();
    expect(await run([rule("user", "deny", "checkpoint", { branch: "review" })], "snapshot.get", { projectId: "01P", branch: "br2" })).toBeUndefined();
    expect(asked).toEqual([]);
    // A branch that does not resolve: no reference is resolved, and nothing holds.
    expect(await run(everywhere, "history.checkpoint", { projectId: "01P", branch: "gone", name: "c" })).toBeUndefined();
    expect(asked.length > 0 && asked.every((r) => r === "gone")).toBe(true);
    // A deciding rule still resolves both and refuses.
    asked.length = 0;
    expect(await run(everywhere, "history.checkpoint", { projectId: "01P", branch: "review", name: "c" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(new Set(asked)).toEqual(new Set(["review"]));
    // A size no deciding rule reads is never looked up.
    let stats = 0;
    const sizeOf = async () => (stats++, 5000);
    const add = { projectId: "01P", tx: { branch: "br1", ops: [addAsset()] } };
    expect(await run([rule("user", "deny", "checkpoint", { bytesOver: 1000 })], "tx.commit", add, { sizeOf })).toBeUndefined();
    expect(stats).toBe(0);
    expect(await run([rule("user", "deny", "asset.add", { bytesOver: 1000 })], "tx.commit", add, { sizeOf })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(stats).toBe(1);
  });

  test("branch_default_is_resolved (#501): a call omitting a branch its RPC defaults is held at main", async () => {
    const asked: string[] = [];
    const counting: ChainProjects = { ...PROJECTS, resolveBranch: (p, ref) => (asked.push(ref), PROJECTS.resolveBranch(p, ref)) };
    const run = (rules: readonly Rule[], tag: string, payload: Record<string, unknown>) =>
      Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) })({ ...policyInput(tag, payload), projects: counting }));
    const run1 = { projectId: "01P", name: "plugin:@acme/tools/go", args: {} };
    const onMain = [rule("user", "deny", "plugin:@acme/*", { branch: "main" })];
    // A data-only run names no branch: the rule holds on the runner's `main`.
    expect(await run(onMain, "plugin.command.run", run1)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(asked).toContain("main");
    // Another branch: neither the default nor an explicit branch is held by it.
    expect(await run([rule("user", "deny", "plugin:@acme/*", { branch: "review" })], "plugin.command.run", run1)).toBeUndefined();
    expect(await run(onMain, "plugin.command.run", { ...run1, branch: "br1" })).toBeUndefined();
    // A read with the default.
    expect(await run([rule("user", "deny", "rpc:media.look", { branch: "main" })], "media.look", { projectId: "01P", timeline: "tl1", at: "0" })).toMatchObject({ deny: {} });
    // `media.url`'s `{key, file}` form names no project: no branch, the session's project notwithstanding.
    asked.length = 0;
    expect(await run([rule("user", "deny", "rpc:media.url", { branch: "main" })], "media.url", { key: "k", file: "f" })).toBeUndefined();
    // A rule that cannot decide the call (another command) resolves no default either (#342).
    expect(await run([rule("user", "deny", "checkpoint", { branch: "main" })], "plugin.command.run", run1)).toBeUndefined();
    expect(asked).toEqual([]);
    // A call whose RPC declares no default (`project.list`, `snapshot.get` without its branch) resolves nothing (#342).
    expect(await run([rule("user", "deny", "**", { branch: "main" })], "project.list", {})).toBeUndefined();
    expect(asked).toEqual([]);
  });

  test("branch_fields_are_read (#533): a review request is held on its source and its into, main when it omits it", async () => {
    const asked: string[] = [];
    const counting: ChainProjects = { ...PROJECTS, resolveBranch: (p, ref) => (asked.push(ref), PROJECTS.resolveBranch(p, ref)) };
    const run = (rules: readonly Rule[], payload: Record<string, unknown>) =>
      Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) })({ ...policyInput("review.request", payload), projects: counting }));
    const onMain = [rule("user", "deny", "rpc:review.request", { branch: "main" })];
    const req = { projectId: "01P", title: "t" };
    // `into` omitted is `main` (the handler's default), named or as the source.
    expect(await run(onMain, { ...req, source: "br1" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await run(onMain, { ...req, source: "br1", into: "main" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await run(onMain, { ...req, source: "main", into: "br2" })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await run(onMain, { ...req, source: "br1", into: "br2" })).toBeUndefined();
    // Any reference holds on the source.
    expect(await run([rule("user", "deny", "rpc:review.request", { branch: "review" })], { ...req, source: "br2", into: "br1" })).toMatchObject({ deny: {} });
    // A rule that cannot decide the call resolves nothing (#342).
    asked.length = 0;
    expect(await run([rule("user", "deny", "checkpoint", { branch: "main" })], { ...req, source: "br1" })).toBeUndefined();
    expect(await run([rule("user", "allow", "**", { branch: "main" })], { ...req, source: "br1" })).toBeUndefined();
    expect(asked).toEqual([]);
  });

  test("kind_branch_fields_are_read (#534): a submitted job is held on its params' branch, its kind's default when it omits it", async () => {
    const asked: string[] = [];
    const counting: ChainProjects = { ...PROJECTS, resolveBranch: (p, ref) => (asked.push(ref), PROJECTS.resolveBranch(p, ref)) };
    const withDefault = [{ field: "branch", default: "main" as const }];
    const run = (rules: readonly Rule[], payload: Record<string, unknown>, kindBranchFields?: readonly { field: string; default?: "main" }[]) =>
      Effect.runPromise(
        commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) })({ ...policyInput("jobs.submit", payload), projects: counting, ...(kindBranchFields === undefined ? {} : { facts: { kindBranchFields } }) }),
      );
    const onMain = [rule("user", "deny", "rpc:jobs.submit", { branch: "main" })];
    const job = { kind: "test.kind", project: "01P" };
    expect(await run(onMain, { ...job, params: { branch: "main" } }, withDefault)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // The kind's default, as its handler reads it.
    expect(await run(onMain, { ...job, params: {} }, withDefault)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await run(onMain, { ...job, params: { branch: "br1" } }, withDefault)).toBeUndefined();
    // A non-string value is the default too, as the handler's `?? "main"` reads `null`.
    expect(await run(onMain, { ...job, params: { branch: null } }, withDefault)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // No default without the job's project; a required field with no default holds only when named.
    expect(await run(onMain, { kind: "test.kind", params: {} }, withDefault)).toBeUndefined();
    expect(await run(onMain, { ...job, params: {} }, [{ field: "branch" }])).toBeUndefined();
    expect(await run(onMain, { ...job, params: { branch: "main" } }, [{ field: "branch" }])).toMatchObject({ deny: {} });
    // A kind that declares none (or no kind facts at all) reads no branch.
    expect(await run(onMain, { ...job, params: { branch: "main" } }, [])).toBeUndefined();
    expect(await run(onMain, { ...job, params: { branch: "main" } })).toBeUndefined();
    // A rule that cannot decide the call resolves nothing (#342).
    asked.length = 0;
    expect(await run([rule("user", "deny", "checkpoint", { branch: "main" })], { ...job, params: { branch: "main" } }, withDefault)).toBeUndefined();
    expect(asked).toEqual([]);
  });

  test("closed_project_sizes_from_the_index (#342 review): a relative add's size is read from the indexed folder while it names the project", async () => {
    const dir = mkdtempSync(join(tmpdir(), "finisher-rules-closed-"));
    onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
    writeFileSync(join(dir, "finisher.project.json"), JSON.stringify({ id: "01P", name: "p" }));
    let indexed = dir;
    // Closed here: no open folder, only the index's.
    const closed: ChainProjects = { ...PROJECTS, dirOf: () => undefined, indexedDirOf: () => indexed };
    const seen: string[] = [];
    const run = (rules: readonly Rule[], payload: Record<string, unknown>) =>
      Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, { sizeOf: async (p: string) => (seen.push(p), 10) })({ ...policyInput("tx.commit", payload), projects: closed }));
    const big = [rule("user", "deny", "asset.add", { bytesOver: 1000 })];
    const relative = { projectId: "01P", tx: { branch: "br1", ops: [{ ...addAsset(), path: "media/a.mov" }] } };
    expect(await run(big, relative)).toBeUndefined();
    expect(seen).toEqual([join(realpathSync(dir), "media", "a.mov")]);
    // A stale index entry (the folder names another project) gives no folder: the size is unknown, fail closed.
    writeFileSync(join(dir, "finisher.project.json"), JSON.stringify({ id: "01OTHER", name: "p" }));
    expect(await run(big, relative)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    indexed = join(dir, "missing");
    expect(await run(big, relative)).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(seen).toHaveLength(1);
  });

  test("dry_run_passes_ask: a dry run keeps nothing, so an ask lets it through; a deny still denies it; only an RPC that takes dryRun", async () => {
    const asks = [rule("local", "ask", "checkpoint")];
    const cp = { projectId: "01P", branch: "br1", name: "c" };
    expect(await outcome(asks, "history.checkpoint", cp)).toMatchObject({ ask: {} });
    expect(await outcome(asks, "history.checkpoint", { ...cp, dryRun: true })).toBeUndefined();
    expect(await outcome(asks, "history.checkpoint", { ...cp, dryRun: false })).toMatchObject({ ask: {} });
    expect(await outcome([...asks, rule("user", "deny", "checkpoint")], "history.checkpoint", { ...cp, dryRun: true })).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // `tx.commit {dryRun: true}` (spec 4 §4.9.7 question 10) is the store's plan: it passes an ask too; the real commit asks.
    const add = { projectId: "01P", tx: { branch: "br1", ops: [addAsset()] }, dryRun: true };
    expect(await outcome([rule("local", "ask", "asset.add")], "tx.commit", add)).toBeUndefined();
    expect(await outcome([rule("local", "ask", "asset.add")], "tx.commit", { ...add, dryRun: false })).toMatchObject({ ask: {} });
    expect(await outcome([rule("local", "deny", "asset.add")], "tx.commit", add)).toMatchObject({ deny: { code: "RULE_DENIED" } });
  });

  test("rules apply to agent and mcp principals only", async () => {
    const all = [rule("managed", "deny", "**")];
    for (const kind of ["local", "console", "device"] as const) {
      expect(await outcome(all, "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" }, {}, { ...AGENT, kind, id: kind }), kind).toBeUndefined();
    }
    // A hand-minted agent credential (no session) still meets the server's layers, and so does an MCP client's (8J Task 4b).
    expect(await outcome(all, "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" }, {}, { ...AGENT, id: "01MINTED00000000000000000A" })).toMatchObject({ deny: {} });
    expect(await outcome(all, "history.checkpoint", { projectId: "01P", branch: "br1", name: "c" }, {}, { ...AGENT, kind: "mcp", id: "mcp" })).toMatchObject({ deny: {} });
  });
});

// --- On a server --------------------------------------------------------------------------

/** Waits until a change made now gets a later ctime than `path`'s (a fresh probe file's, its sibling). */
function untilCtimeTicks(path: string): void {
  const was = statSync(path, { bigint: true }).ctimeNs;
  const probe = `${path}.tick`;
  const deadline = performance.now() + 5_000;
  try {
    do {
      if (performance.now() > deadline) throw new Error("the filesystem's ctime did not move in 5 s");
      writeFileSync(probe, "");
    } while (statSync(probe, { bigint: true }).ctimeNs <= was);
  } finally {
    rmSync(probe, { force: true });
  }
}

let tmp: string;
let server: AgentServer;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-rules-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

async function setUp() {
  await server.start();
  const local = await server.local();
  const projectDir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const opened = await open(server.core, local, projectId);
  const a = await server.agent(opened.credentialPath);
  const owner = await server.console();
  return { local, owner, projectId, projectDir, session: opened.session, credentialPath: opened.credentialPath, a };
}

const checkpoint = (c: NdjsonClient, projectId: string, branch: string) => c.call("history.checkpoint", { projectId, branch, name: `c${++n}`, txId: id(), author: "someone" });
const denied = (e: Exit) => (e.ok ? undefined : { code: e.error.code, rule: (e.error.details as { rule?: string }).rule, layer: (e.error.details as { layer?: string }).layer });

const FIN = debugBin("fin");
/** CI (`FIN_REQUIRE_SERVER=1`, as `fin`'s own server tests): a missing `fin` fails instead of skipping. */
const REQUIRE_FIN = process.env.FIN_REQUIRE_SERVER === "1";

// Arch D54 (#325): a renamed command's old names, over a synthetic registry (`item.insert` was
// `clip.put`, live, and `clip.place`, retired; `item.place` shares its RPC). Tightening never
// lapses through an old name; loosening ends when the alias retires.
describe("command aliases", () => {
  const naming = commandNaming(ALIAS_REGISTRY);
  const put = aliasTx({ op: "item.insert", asset: "a1" });
  const candidates = naming.candidatesOf("tx.commit", put);
  const remembered = (rules: readonly Rule[], allows: readonly Rule[]) =>
    new RuleSet([...rules, ...allows], { remembered: new Map(allows.map((r) => [r, { projectId: "01P" }])), projectIds: ["01P"] }, naming).decide(candidates, SESSION, NOTHING_RESOLVED);
  const policy = (rules: readonly Rule[]) =>
    Effect.runPromise(commandRules(source(rules), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, { naming })(policyInput("tx.commit", { ...put, projectId: "01P" })));

  test("deny_and_ask_hold_through_every_old_name: the refusal names the current command and the spelling it matched", async () => {
    expect(await policy([rule("user", "deny", "clip.place")])).toMatchObject({ deny: { code: "RULE_DENIED", details: { command: "item.insert", matchedAs: "clip.place", rule: "user.deny.clip.place" } } });
    expect(await policy([rule("user", "deny", "clip.*")])).toMatchObject({ deny: { details: { command: "item.insert", matchedAs: "clip.put" } } });
    const current = await policy([rule("user", "deny", "item.insert")]);
    expect(current).toMatchObject({ deny: { details: { command: "item.insert" } } });
    expect((current as { deny: { details: object } }).deny.details).not.toHaveProperty("matchedAs");
    // An ask's card names the current command too.
    expect(await policy([rule("user", "ask", "clip.place")])).toMatchObject({ ask: { command: "item.insert", rule: "user.ask.clip.place" } });
  });

  test("a_remembered_allow_resolves_its_own_spelling: a live alias lifts its own command, never a sibling of its RPC", () => {
    const allowPut = rule("local", "allow", "clip.put");
    // `item.*` asks of both commands: the alias lifts `item.insert`'s, `item.place`'s stands.
    expect(remembered([rule("user", "ask", "item.*")], [allowPut])).toMatchObject({ effect: "ask", command: "item.place" });
    expect(remembered([rule("user", "ask", "item.insert")], [allowPut]).effect).toBe("allow");
    // The current name lifts an ask raised through an old spelling.
    expect(remembered([rule("user", "ask", "clip.*")], [rule("local", "allow", "item.insert")]).effect).toBe("allow");
    // A deny is never lifted; a managed ask is never lifted.
    expect(remembered([rule("user", "deny", "clip.place")], [allowPut]).effect).toBe("deny");
    expect(remembered([rule("managed", "ask", "item.insert")], [allowPut]).effect).toBe("ask");
  });

  test("a_remembered_allow_of_a_retired_name_lifts_nothing: the card says so", async () => {
    const allowPlace = rule("local", "allow", "clip.place");
    expect(remembered([rule("user", "ask", "item.insert")], [allowPlace])).toMatchObject({ effect: "ask", command: "item.insert", retiredRemembered: "clip.place" });
    const outcome = await Effect.runPromise(
      commandRules(
        { layers: () => ({ rules: [rule("user", "ask", "item.insert"), allowPlace], lifts: { remembered: new Map([[allowPlace, { projectId: "01P" }]]), projectIds: ["01P"] }, projects: new Map() }) },
        { get: (id) => (id === SESSION.id ? SESSION : undefined) },
        { naming },
      )(policyInput("tx.commit", { ...put, projectId: "01P" })),
    );
    expect(outcome).toMatchObject({ ask: { command: "item.insert" } });
    expect((outcome as { ask: { reason: string } }).ask.reason).toMatch(/clip\.place.*retired.*item\.insert/);
  });

  test("exact_targets_that_are_no_registry_spelling_compare_by_string", () => {
    // `rpc:` and `tool:` names, and a harness call's input, are matched as they are written.
    expect(remembered([rule("user", "ask", "rpc:tx.commit")], [rule("local", "allow", "rpc:tx.commit")]).effect).toBe("allow");
    expect(remembered([rule("user", "ask", "rpc:tx.commit")], [rule("local", "allow", "rpc:tx.*")]).effect).toBe("ask");
    const allowLs = rule("local", "allow", "tool:Bash(ls)");
    const lifts = { remembered: new Map([[allowLs, { projectId: SESSION.projectId }]]), projectIds: [SESSION.projectId] };
    expect(new RuleSet([rule("user", "ask", "tool:Bash"), allowLs], lifts, naming).decide(["tool:Bash", "tool:Bash(ls)"], SESSION, NOTHING_RESOLVED, "tool:Bash(ls)").effect).toBe("allow");
    expect(harnessLift("tool:Bash(ls)", SESSION, [allowLs], lifts)).toBe(allowLs);
    expect(harnessLift("tool:Bash(ls -a)", SESSION, [allowLs], lifts)).toBeUndefined();
  });
});

describe("rules on a server", () => {
  test.skipIf((!existsSync(FIN) && !REQUIRE_FIN) || process.platform === "win32")("rule_holds_over_any_transport: fin, a raw RPC client with the agent credential and the built-in tool", async () => {
    if (!existsSync(FIN)) throw new Error(`FIN_REQUIRE_SERVER=1 but ${FIN} is missing: run \`cargo build -p fin\``);
    const { owner, projectId, projectDir, session, credentialPath, a } = await setUp();
    const root = session.rootBranch!;
    // Allowed before the rule.
    expect(code(await checkpoint(a, projectId, root))).toBeUndefined();
    const { rule: added } = ok<{ rule: Rule }>(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "checkpoint", projectId }));
    expect(added).toMatchObject({ layer: "local", effect: "deny", command: "checkpoint", projectId });
    // 1. A raw RPC client with the agent's credential.
    expect(denied(await checkpoint(a, projectId, root))).toEqual({ code: "RULE_DENIED", rule: added.id, layer: "local" });
    // 2. `fin`, as a harness runs it with the session's environment.
    const workspace = join(projectDir, "workspace", session.id);
    mkdirSync(workspace, { recursive: true });
    const env = { ...childEnv({ FIN_SERVER: server.info.socket, FIN_SESSION: session.id, FIN_PROJECT_DIR: projectDir }), FIN_CREDENTIAL: credentialPath };
    // Asynchronously: the server runs in this process.
    const { exit, stdout } = await new Promise<{ exit: number; stdout: string }>((resolve) =>
      execFile(FIN, ["checkpoint", "by-fin"], { cwd: workspace, env, encoding: "utf8" }, (e, out) => resolve({ exit: e === null ? 0 : Number(e.code), stdout: out })),
    );
    expect(exit).toBe(7);
    expect(stdout).toContain("RULE_DENIED");
    // 3. The built-in agent's `fin` tool.
    const tools = builtinTools({ finPath: FIN, projectDirOf: () => projectDir });
    const call = { sessionId: session.id, projectId, runId: "01RUN0000000000000000000RR", callId: "01CALL00000000000000000001", providerId: "p", cwd: workspace, env };
    const r = await tools.run({ ...call, tool: "fin", input: { argv: ["checkpoint", "by-tool"] } }, new AbortController().signal);
    expect(r.ok).toBe(false);
    expect((r.output as { exit?: number }).exit).toBe(7);
    expect(JSON.stringify(r.output)).toContain("RULE_DENIED");
    // Removed, the command runs again.
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: added.id })).removed).toBe(true);
    expect(code(await checkpoint(a, projectId, root))).toBeUndefined();
  });

  test("rules_ignore_people: the local principal's command passes a deny of it; the refusal is audited", async () => {
    const { local, owner, projectId, session, a } = await setUp();
    ok(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "**" }));
    expect(code(await checkpoint(local, projectId, session.rootBranch!))).toBeUndefined();
    expect(code(await checkpoint(owner, projectId, "main"))).toBeUndefined();
    expect(code(await checkpoint(a, projectId, session.rootBranch!))).toBe("RULE_DENIED");
    // Even reads of an agent meet a `**` deny (rules name any RPC).
    expect(code(await a.call("branch.list", { projectId }))).toBe("RULE_DENIED");
    const audit = ok<{ entries: Array<{ kind: string; code?: string; details: { rule?: string } }> }>(await owner.call("auth.audit.list", { kind: "auth.denied" }));
    expect(audit.entries.some((e) => e.code === "RULE_DENIED" && e.details.rule === "commandRules")).toBe(true);
  });

  test("an ask asks a person (a session with no run keeps 5A's ask: Task 4); the editor's inert asset.add ask lets an add through", async () => {
    const { owner, projectId, session, a } = await setUp();
    const add = () => commit(a, projectId, { ...tx(id(), 1, [addAsset(`$b${n}`, "media/a.mov")]), branch: session.rootBranch! });
    expect(code(await add())).toBeUndefined();
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "asset.add", sessionId: session.id }));
    const e = await add();
    expect(e.ok ? undefined : [e.error.code, (e.error.details as { reason: string }).reason]).toEqual(["APPROVAL_REQUIRED", expect.stringContaining("(local layer)")]);
  });

  test("role_rules_come_from_the_session_role", async () => {
    const editor = BUNDLED_ROLES.get("editor")!;
    const strict = { ...editor, rules: [...editor.rules, rule("role", "deny", "checkpoint", undefined, "strict.checkpoint")] };
    server.agentOptions = { ...server.agentOptions, roles: new Map([...BUNDLED_ROLES, ["editor", strict]]) };
    const { local, projectId, session, a } = await setUp();
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toEqual({ code: "RULE_DENIED", rule: "strict.checkpoint", layer: "role" });
    // Another role's session does not carry it.
    const other = await open(server.core, local, projectId, { role: "fixer" });
    const b = await server.agent(other.credentialPath);
    expect(code(await checkpoint(b, projectId, other.session.rootBranch!))).toBeUndefined();
  });

  test("user and managed layers come from the server's files; a broken one denies", async () => {
    const { projectId, session, a } = await setUp();
    const { writeFileSync } = await import("node:fs");
    writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ agents: { rules: [{ id: "u1", effect: "deny", command: "checkpoint" }] } }));
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toEqual({ code: "RULE_DENIED", rule: "u1", layer: "user" });
    writeFileSync(join(server.serverData, "settings.json"), "{}");
    expect(code(await checkpoint(a, projectId, session.rootBranch!))).toBeUndefined();
    writeFileSync(join(server.serverData, "managed-settings.json"), "{ not json");
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toEqual({ code: "RULE_DENIED", rule: "managed.unreadable", layer: "managed" });
    writeFileSync(join(server.serverData, "managed-settings.json"), JSON.stringify({ agents: { rules: [{ id: "m1", effect: "deny", command: "rpc:history.*" }] } }));
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toEqual({ code: "RULE_DENIED", rule: "m1", layer: "managed" });
  });

  test("a changed rules file is picked up: same size, its times put back", async () => {
    const { projectId, session, a } = await setUp();
    const path = join(server.serverData, "settings.json");
    const old = new Date(Date.now() - 3_600_000);
    const write = (id: string) => {
      writeFileSync(path, JSON.stringify({ agents: { rules: [{ id, effect: "deny", command: "checkpoint" }] } }));
      utimesSync(path, old, old);
    };
    write("u1");
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toMatchObject({ rule: "u1" });
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toMatchObject({ rule: "u1" });
    write("u2");
    expect(denied(await checkpoint(a, projectId, session.rootBranch!))).toMatchObject({ rule: "u2" });
  });

  test("an unchanged rules file is parsed once; any change is read again (same size, times put back)", () => {
    const path = join(tmp, "settings.json");
    const old = new Date(Date.now() - 3_600_000);
    const write = (id: string) => {
      writeFileSync(path, JSON.stringify({ agents: { rules: [{ id, effect: "deny", command: "checkpoint" }] } }));
      utimesSync(path, old, old);
    };
    write("u1");
    // Read within RACY_MS of its change: read again each time.
    const fresh = settingsRules(path, "user", "settings.json");
    expect(settingsRules(path, "user", "settings.json")).not.toBe(fresh);
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      vi.setSystemTime(Date.now() + 10_000);
      const first = settingsRules(path, "user", "settings.json");
      expect(first.map((r) => r.id)).toEqual(["u1"]);
      expect(settingsRules(path, "user", "settings.json")).toBe(first);
      // The same size and mtime: its ctime (which no one can put back) still moves, once the
      // filesystem's clock has ticked. Only `Date` is faked here, so the real time since u1 may
      // be under one tick (a jiffy on a Linux kernel without fine-grained ctimes, NTFS's ~1-16 ms) and
      // u2 would stamp u1's very ctime; after a real read (kept only RACY_MS past a change) many
      // ticks have always passed, so the test waits for one (#495, #1012).
      untilCtimeTicks(path);
      write("u2");
      expect(settingsRules(path, "user", "settings.json").map((r) => r.id)).toEqual(["u2"]);
    } finally {
      vi.useRealTimers();
    }
  });

  test("a session-less agent credential meets the rules of the project its call names (jobs.submit's and jobs.list's `project`)", async () => {
    const { owner, projectId } = await setUp();
    const minted = ok<{ file: CredentialFile }>(await confirmed(owner, "auth.credential.mint", { kind: "agent", label: "jobs", scopes: ["jobs.submit", "jobs.read"], projects: [projectId] }));
    const { client, exit } = await server.proveAs(minted.file);
    ok(exit);
    const render = () => client.call("jobs.submit", { kind: "media.render", project: projectId, params: {} });
    expect(code(await render())).not.toBe("RULE_DENIED");
    const { rule: added } = ok<{ rule: Rule }>(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "render", projectId }));
    expect(denied(await render())).toEqual({ code: "RULE_DENIED", rule: added.id, layer: "local" });
    expect(code(await client.call("jobs.list", { project: projectId }))).toBeUndefined();
    ok(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "rpc:jobs.list", projectId }));
    expect(code(await client.call("jobs.list", { project: projectId }))).toBe("RULE_DENIED");
  });

  test("rule_admin_is_human_only: an agent and fin cannot add or remove rules; the console needs the typed code", async () => {
    const { local, owner, a } = await setUp();
    expect(denied(await a.call("agent.rules.add", { effect: "allow", command: "**" }))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(denied(await a.call("agent.rules.remove", { id: "x" }))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(denied(await local.call("agent.rules.add", { effect: "allow", command: "**" }))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(code(await owner.call("agent.rules.add", { effect: "deny", command: "render" }))).toBe("CONFIRMATION_REQUIRED");
    const { rule: added } = ok<{ rule: Rule }>(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "render" }));
    const listed = ok<{ rules: Rule[] }>(await local.call("agent.rules.list", {}));
    expect(listed.rules.map((r) => r.id)).toContain(added.id);
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "01nosuchrule000000000000000" })).removed).toBe(false);
  });

  test("agent.rules.list for a session: its role's rules and the server's default ones with the others", async () => {
    const { owner, session } = await setUp();
    ok(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "render", sessionId: session.id }));
    const { rules } = ok<{ rules: Array<Rule & { applies: boolean; session?: string }> }>(await owner.call("agent.rules.list", { sessionId: session.id }));
    expect(rules.filter((r) => r.layer === "default").map((r) => r.id)).toEqual(expect.arrayContaining(["default.plugin-install", "default.render-long-draft", "default.plugin-egress"]));
    expect(rules.find((r) => r.layer === "local")).toMatchObject({ session: session.id, applies: true });
  });
});
