// Plugin command aliases in rules and hooks (#550, arch D54 for `plugin:` names): over the plugin
// host's record of command names (`plugins/command-names.ts`, a real `plugins` chain), a plugin
// command is named by every spelling of its set; a deny or ask through any of them holds for
// ever; a remembered allow lifts only through a current name or a live alias of the installed
// version (never a sibling's name, never a dropped or retired one); a version moving a spelling
// to another command is refused, so an allow never follows it (#727); a hook's `match` on an old
// name still fires; a listed rule reports a plugin alias.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import { REGISTRY } from "@finisher/contracts/registry";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type CommandNaming, commandNaming } from "../src/agent/command-of.ts";
import { liftPort } from "../src/agent/lift-record.ts";
import { commandRules, ruleDenied } from "../src/agent/command-rules.ts";
import { NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import { listed } from "../src/agent/rules-rpc.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { chainHooks } from "../src/hooks/chain.ts";
import { HookConfig } from "../src/hooks/config.ts";
import { type HookAt, makeHookEngine } from "../src/hooks/engine.ts";
import { globMatch } from "../src/agent/glob.ts";
import { commandNamesOf, type ManifestCommand, pluginNames } from "../src/plugins/command-names.ts";
import "../src/plugins/tables.ts";

const ID = "@acme/tool";
const P = (c: string) => `plugin:${ID}/${c}`;
const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "project.write"], projects: ["01P"], branches: ["br1"], human: false };

let dir: string;
let control: ControlStore;
let naming: CommandNaming;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "plugin-aliases-"));
  control = openControlStore(dir, { serverId: "sid-1", checkpoint: false });
  naming = commandNaming(REGISTRY, pluginNames(commandNamesOf(control)));
});

afterEach(async () => {
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

/** Installs a version of `@acme/tool` with `commands` (as the lifecycle does, in a transaction). */
const install = (commands: ManifestCommand[], id = ID) => control.tx(() => commandNamesOf(control).record(id, commands));
/** A set an older build merged (before #727 refused it): rows written as it left them. */
const merged = (rows: ReadonlyArray<readonly [spelling: string, live: boolean, command: string]>, setId = 1) => {
  const add = control.db.prepare("INSERT INTO plugin_command_names (pluginId, spelling, setId, live, command) VALUES (?, ?, ?, ?, ?)");
  control.tx(() => rows.forEach(([spelling, on, command]) => add.run(ID, spelling, setId, on ? 1 : 0, command)));
};
const live = (name: string) => ({ name, state: "live" as const });
const retired = (name: string) => ({ name, state: "retired" as const });

const rule = (effect: Rule["effect"], command: string, id = `${effect}.${command}`): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
/** The call running `command` of the installed version, as a person's `plugin.command.run` names it. */
const run = (command: string) => naming.candidatesOf("plugin.command.run", { name: P(command) });
/** `rules` decided for running `command`, with `remembered` proven remembered allows of the session's project. */
const decide = (rules: readonly Rule[], command: string, remembered: readonly Rule[] = []) =>
  new RuleSet([...rules, ...remembered], { remembered: new Map(remembered.map((r) => [r, { projectId: "01P" }])), projectIds: ["01P"] }, naming).decide(run(command), SESSION, NOTHING_RESOLVED);

describe("naming", () => {
  test("a plugin command is named by its set: the host's spelling, its live aliases, then retired and dropped ones", () => {
    install([{ name: "tidy", aliases: [live("clean"), retired("neat")] }]);
    expect(run("tidy")).toEqual([
      { command: P("tidy"), spelling: P("tidy"), via: "server" },
      { command: P("tidy"), spelling: P("clean"), via: "alias" },
      { command: P("tidy"), spelling: P("neat"), via: "retired" },
      { spelling: "rpc:plugin.command.run", via: "rpc" },
    ]);
    // A commit the host says the plugin made is named the same way.
    expect(naming.commandsOf("tx.commit", { tx: { ops: [] } }, { via: { plugin: `${ID}@1.0.0`, command: "tidy" } }).slice(0, 3)).toEqual([P("tidy"), P("clean"), P("neat")]);
    // A version without the alias: the spelling stays in the set, no longer live.
    install([{ name: "tidy" }]);
    expect(run("tidy").map((c) => [c.spelling, c.via])).toEqual([
      [P("tidy"), "server"],
      [P("clean"), "retired"],
      [P("neat"), "retired"],
      ["rpc:plugin.command.run", "rpc"],
    ]);
    // Never recorded (another plugin, or a naming without the record): one name, as written.
    expect(run("other")[0]).toEqual({ spelling: P("other"), via: "server" });
    expect(commandNaming(REGISTRY).candidatesOf("plugin.command.run", { name: P("tidy") })[0]).toEqual({ spelling: P("tidy"), via: "server" });
  });

  test("resolve answers for recorded plugin spellings", () => {
    install([{ name: "tidy", aliases: [live("clean"), retired("neat")] }]);
    expect(naming.resolve(P("tidy"))).toEqual({ kind: "current", command: { name: P("tidy") } });
    expect(naming.resolve(P("clean"))).toEqual({ kind: "alias", command: { name: P("tidy") }, alias: { name: P("clean"), state: "live" } });
    expect(naming.resolve(P("neat"))).toEqual({ kind: "retired", command: { name: P("tidy") }, alias: { name: P("neat"), state: "retired" } });
    expect(naming.resolve(P("other"))).toEqual({ kind: "unknown" });
    expect(naming.resolve("plugin:@acme/other/tidy")).toEqual({ kind: "unknown" });
    // The registry's own names are unchanged.
    expect(naming.resolve("render").kind).toBe("current");
  });

  test("a listed rule reports a plugin alias", () => {
    install([{ name: "tidy", aliases: [live("clean"), retired("neat")] }]);
    const at = (command: string) => listed(rule("deny", command), true, false, naming);
    expect(at(P("clean"))).toMatchObject({ renamed: { to: P("tidy"), state: "live" }, oldNamesOnly: true });
    expect(at(P("neat"))).toMatchObject({ renamed: { to: P("tidy"), state: "retired" }, oldNamesOnly: true });
    expect(at(P("tidy"))).not.toHaveProperty("renamed");
    expect(at(P("tidy"))).not.toHaveProperty("oldNamesOnly");
  });
});

describe("rules", () => {
  test("a deny or ask through a dropped alias holds for ever; the outcome names the current command", () => {
    install([{ name: "tidy", aliases: [live("clean")] }]);
    install([{ name: "tidy" }]);
    expect(decide([rule("deny", P("clean"))], "tidy")).toMatchObject({ effect: "deny", command: P("tidy"), matchedAs: P("clean") });
    expect(decide([rule("ask", P("clean"))], "tidy")).toMatchObject({ effect: "ask", command: P("tidy"), matchedAs: P("clean") });
    // Through a glob over old names too.
    expect(decide([rule("deny", "plugin:@acme/tool/cl*")], "tidy").effect).toBe("deny");
    // A renamed command: the rule on the old name holds for the new one.
    install([{ name: "sweep", aliases: [retired("tidy")] }]);
    expect(decide([rule("deny", P("clean"))], "sweep")).toMatchObject({ effect: "deny", command: P("sweep"), matchedAs: P("clean") });
  });

  test("a remembered allow lifts through a current name or a live alias, never a dropped one", () => {
    install([{ name: "tidy", aliases: [live("clean"), retired("neat")] }]);
    const ask = rule("ask", P("tidy"));
    expect(decide([ask], "tidy").effect).toBe("ask");
    expect(decide([ask], "tidy", [rule("allow", P("tidy"))]).effect).toBe("allow");
    expect(decide([ask], "tidy", [rule("allow", P("clean"))]).effect).toBe("allow");
    // A retired alias lifts nothing, and the card says so.
    expect(decide([ask], "tidy", [rule("allow", P("neat"))])).toMatchObject({ effect: "ask", retiredRemembered: P("neat") });
    // The next version drops `clean`: its remembered allow lifts nothing any more.
    install([{ name: "tidy" }]);
    expect(decide([ask], "tidy", [rule("allow", P("clean"))])).toMatchObject({ effect: "ask", retiredRemembered: P("clean") });
    // An ask through the old name is lifted by the current name's remembered allow.
    expect(decide([rule("ask", P("clean"))], "tidy", [rule("allow", P("tidy"))]).effect).toBe("allow");
    // A deny is never lifted.
    expect(decide([rule("deny", P("clean"))], "tidy", [rule("allow", P("tidy"))]).effect).toBe("deny");
  });

  test("a remembered allow of a sibling in a set an older build merged lifts nothing", () => {
    // `sort` was folded into `tidy` as an alias and split out again before #727: one set, each
    // command live. A deny on either holds for both, but each lifts only itself.
    merged([
      ["sort", true, "sort"],
      ["tidy", true, "tidy"],
    ]);
    expect(naming.resolve(P("sort"))).toEqual({ kind: "current", command: { name: P("sort") } });
    const ask = rule("ask", P("tidy"));
    expect(decide([ask], "tidy", [rule("allow", P("sort"))]).effect).toBe("ask");
    expect(decide([ask], "tidy", [rule("allow", P("tidy"))]).effect).toBe("allow");
    // Each is the other's sibling: a deny on one holds for the other, and says so.
    expect(run("tidy").find((c) => c.spelling === P("sort"))).toEqual({ command: P("tidy"), spelling: P("sort"), via: "sibling" });
    expect(decide([rule("deny", P("sort"))], "tidy")).toMatchObject({ effect: "deny", matchedAs: P("sort"), sibling: true });
    expect(ruleDenied(P("tidy"), rule("deny", P("sort")), "local", P("sort"), true).message).toBe(`${P("tidy")} is denied by rule deny.${P("sort")} (local layer) through ${P("sort")}, another command its plugin's versions tied to it`);
    // An old name of this command is not a sibling.
    merged([["old", false, "tidy"]]);
    expect(decide([rule("deny", P("old"))], "tidy")).not.toHaveProperty("sibling");
  });

  test("a retired spelling names the command it was last named for, followed through renames", () => {
    install([{ name: "tidy", aliases: [retired("old")] }, { name: "sort" }]);
    expect(naming.resolve(P("old"))).toMatchObject({ kind: "retired", command: { name: P("tidy") } });
    expect(decide([rule("ask", P("tidy"))], "tidy", [rule("allow", P("old"))])).toMatchObject({ effect: "ask", retiredRemembered: P("old") });
    expect(decide([rule("ask", P("sort"))], "sort", [rule("allow", P("old"))])).not.toHaveProperty("retiredRemembered");
    expect(listed(rule("deny", P("old")), true, false, naming)).toMatchObject({ renamed: { to: P("tidy"), state: "retired" } });
    // A later version renames `tidy` to `sweep` and no longer lists `old` (the host's record is
    // not the publish window): `old` still names `tidy`, which is now `sweep`.
    install([{ name: "sweep", aliases: [retired("tidy")] }, { name: "sort" }]);
    expect(naming.resolve(P("old"))).toMatchObject({ kind: "retired", command: { name: P("sweep") } });
  });

  test("re-pointing is refused (#727): a live alias never moves to another command, so its remembered allow never lifts that one", () => {
    // 1.0: `a` with the live alias `z`, and `c`; a 2.0 giving `z` to `c` is refused at its commit
    // (and at its plan, `plugins-command-names.test.ts`), and nothing of it is recorded.
    install([{ name: "a", aliases: [live("z")] }, { name: "c" }]);
    expect(decide([rule("ask", P("a"))], "a", [rule("allow", P("z"))]).effect).toBe("allow");
    expect(() => install([{ name: "a" }, { name: "c", aliases: [live("z")] }])).toThrow(expect.objectContaining({ code: "PLUGIN_COMMAND_REPOINTED" }));
    expect(naming.resolve(P("z"))).toMatchObject({ kind: "alias", command: { name: P("a") } });
    expect(decide([rule("ask", P("c"))], "c", [rule("allow", P("z"))]).effect).toBe("ask");
    expect(decide([rule("ask", P("a"))], "a", [rule("allow", P("z"))]).effect).toBe("allow");
    // A deny of `z` holds for `a`, and names nothing of `c`.
    expect(decide([rule("deny", P("z"))], "a").effect).toBe("deny");
    expect(decide([rule("deny", P("z"))], "c").effect).toBe("allow");
  });

  test("residual (#727): on a host whose record never held the earlier sets, a remembered allow that travelled with the project lifts a re-pointed spelling", () => {
    // Remembered on another host for `a` through its alias `z`; here only a version giving `z` to
    // `c` was ever installed (from a registry that skipped the publish gate): nothing to refuse.
    install([{ name: "a" }, { name: "c", aliases: [live("z")] }]);
    expect(decide([rule("ask", P("c"))], "c", [rule("allow", P("z"))]).effect).toBe("allow");
  });

  test("a call by an old spelling a remembered allow lifts writes its decision record with the spelling (#747)", async () => {
    install([{ name: "tidy", aliases: [live("clean")] }]);
    const [ask, allow] = [rule("ask", P("tidy")), rule("allow", P("tidy"))];
    const source = { layers: () => ({ rules: [ask, allow], lifts: { remembered: new Map([[allow, { projectId: "01P" }]]), projectIds: ["01P"] }, projects: new Map() }) };
    const nodes: Array<[string, Record<string, unknown>]> = [];
    const lifts = liftPort({ approvalLifted: async (id, payload) => void nodes.push([id, payload]) });
    const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, ref: string) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
    const call = (name: string, rules = commandRules(source, { get: () => SESSION }, { naming, lifts })) =>
      Effect.runPromise(rules({ tag: "plugin.command.run", rule: ruleOf("plugin.command.run"), principal: AGENT, payload: { projectId: "01P", name: P(name) }, projects, projectIds: ["01P"] } as PolicyInput));
    expect(await call("clean")).toBeUndefined();
    expect(nodes).toEqual([[SESSION.id, { kind: "rule", decision: "allow", by: "policy", reason: "remembered", rule: ask.id, layer: "local", command: P("tidy"), spelling: P("clean") }]]);
    // By its current name: the record names no spelling.
    expect(await call("tidy")).toBeUndefined();
    expect(nodes[1]![1]).not.toHaveProperty("spelling");
    // Nothing lifted, nothing recorded: no rule asks.
    const quiet = commandRules({ layers: () => ({ rules: [], projects: new Map() }) }, { get: () => SESSION }, { naming, lifts });
    expect(await call("clean", quiet)).toBeUndefined();
    expect(nodes).toHaveLength(2);
  });

  describe("the decision record of a lift, once per call (#758)", () => {
    const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, ref: string) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
    /** A policy where `allow` (proven remembered) lifts `ask`, recording into `nodes` through a sink that fails when `failing`. */
    const lifted = (ask: Rule, allow: Rule, sink: { failing?: boolean } = {}) => {
      const nodes: Record<string, unknown>[] = [];
      const logged: Array<[string, Record<string, unknown> | undefined]> = [];
      const source = { layers: () => ({ rules: [ask, allow], lifts: { remembered: new Map([[allow, { projectId: "01P" }]]), projectIds: ["01P"] }, projects: new Map() }) };
      const lifts = liftPort({ approvalLifted: async (_, payload) => (sink.failing === true ? Promise.reject(new Error("disk full")) : void nodes.push(payload)) }, (m, d) => void logged.push([m, d]));
      const policy = commandRules(source, { get: () => SESSION }, { naming, lifts });
      const call = (tag: "plugin.command.run" | "tx.commit", payload: Record<string, unknown>, host?: PolicyInput["host"]) =>
        Effect.runPromise(policy({ tag, rule: ruleOf(tag), principal: AGENT, payload: { projectId: "01P", ...payload }, projects, projectIds: ["01P"], ...(host === undefined ? {} : { host }) } as PolicyInput));
      return { nodes, logged, call };
    };
    /** The commit the plugin host makes for running `command` (its channel, never the payload). */
    const commit = (command: string, dryRun = false) => ["tx.commit", { tx: { ops: [] }, generation: 0, expectRev: 0 }, { via: { plugin: `${ID}@1.0.0`, command }, dryRun }] as const;

    test("a writing command run by an old name writes one node, with the spelling; its commit none", async () => {
      install([{ name: "tidy", aliases: [live("clean")] }]);
      const { nodes, call } = lifted(rule("ask", P("tidy")), rule("allow", P("tidy")));
      expect(await call("plugin.command.run", { name: P("clean") })).toBeUndefined();
      // The host's commit, named by the plugin command (by the spelling run, or the current name).
      expect(await call(...commit("clean"))).toBeUndefined();
      expect(await call(...commit("tidy"))).toBeUndefined();
      expect(nodes).toEqual([{ kind: "rule", decision: "allow", by: "policy", reason: "remembered", rule: `ask.${P("tidy")}`, layer: "local", command: P("tidy"), spelling: P("clean") }]);
    });

    test("a host commit lifted on another of its names is a decision of its own and is recorded", async () => {
      install([{ name: "tidy" }]);
      const { nodes, call } = lifted(rule("ask", "rpc:tx.commit"), rule("allow", "rpc:tx.commit"));
      expect(await call(...commit("tidy"))).toBeUndefined();
      expect(nodes).toEqual([expect.objectContaining({ command: "rpc:tx.commit", rule: "ask.rpc:tx.commit" })]);
    });

    test("a host commit lifted on its plugin command and on another name records the other, once", async () => {
      install([{ name: "tidy", aliases: [live("clean")] }]);
      const [plugin, tx] = [rule("allow", P("tidy")), rule("allow", "rpc:tx.commit")];
      const nodes: Record<string, unknown>[] = [];
      const source = { layers: () => ({ rules: [rule("ask", P("tidy")), rule("ask", "rpc:tx.commit"), plugin, tx], lifts: { remembered: new Map([[plugin, { projectId: "01P" }], [tx, { projectId: "01P" }]]), projectIds: ["01P"] }, projects: new Map() }) };
      const policy = commandRules(source, { get: () => SESSION }, { naming, lifts: liftPort({ approvalLifted: async (_, payload) => void nodes.push(payload) }) });
      const call = (tag: "plugin.command.run" | "tx.commit", payload: Record<string, unknown>, host?: PolicyInput["host"]) =>
        Effect.runPromise(policy({ tag, rule: ruleOf(tag), principal: AGENT, payload: { projectId: "01P", ...payload }, projects, projectIds: ["01P"], ...(host === undefined ? {} : { host }) } as PolicyInput));
      expect(await call("plugin.command.run", { name: P("clean") })).toBeUndefined();
      expect(await call(...commit("clean"))).toBeUndefined();
      expect(nodes).toEqual([
        expect.objectContaining({ command: P("tidy"), spelling: P("clean"), rule: `ask.${P("tidy")}` }),
        { kind: "rule", decision: "allow", by: "policy", reason: "remembered", rule: "ask.rpc:tx.commit", layer: "local", command: "rpc:tx.commit" },
      ]);
    });

    test("a lifted dry run writes no node, as its ask opens no card", async () => {
      install([{ name: "tidy", aliases: [live("clean")] }]);
      const { nodes, call } = lifted(rule("ask", P("tidy")), rule("allow", P("tidy")));
      expect(await call("plugin.command.run", { name: P("clean"), dryRun: true })).toBeUndefined();
      expect(await call(...commit("tidy", true))).toBeUndefined();
      const tx = lifted(rule("ask", "rpc:tx.commit"), rule("allow", "rpc:tx.commit"));
      expect(await tx.call(...commit("tidy", true))).toBeUndefined();
      expect(await tx.call("tx.commit", { tx: { ops: [] }, generation: 0, expectRev: 0, dryRun: true })).toBeUndefined();
      expect([...nodes, ...tx.nodes]).toEqual([]);
    });

    test("a record that cannot be written is logged and the call still goes ahead", async () => {
      install([{ name: "tidy", aliases: [live("clean")] }]);
      const { nodes, logged, call } = lifted(rule("ask", P("tidy")), rule("allow", P("tidy")), { failing: true });
      expect(await call("plugin.command.run", { name: P("clean") })).toBeUndefined();
      expect(nodes).toEqual([]);
      expect(logged).toEqual([["agent runtime: a lifted call's decision could not be recorded", { session: SESSION.id, command: P("tidy"), error: "Error: disk full" }]]);
    });
  });

  test("a call by a live alias is asked under the command's current name (its card adds the spelling, #727)", () => {
    install([{ name: "tidy", aliases: [live("clean")] }]);
    expect(decide([rule("ask", P("tidy"))], "clean")).toMatchObject({ effect: "ask", command: P("tidy") });
    expect(decide([rule("ask", P("clean"))], "clean")).toMatchObject({ effect: "ask", command: P("tidy") });
  });

  test("a plugin's names are its own: another plugin's spelling lifts and denies nothing", () => {
    install([{ name: "tidy", aliases: [live("clean")] }]);
    install([{ name: "tidy" }], "@acme/other");
    expect(decide([rule("deny", "plugin:@acme/other/clean")], "tidy").effect).toBe("allow");
    expect(decide([rule("ask", P("tidy"))], "tidy", [rule("allow", "plugin:@acme/other/tidy")]).effect).toBe("ask");
  });

  test("uninstalled: the names stay and nothing lifts; a deny still holds", () => {
    install([{ name: "tidy", aliases: [live("clean")] }]);
    commandNamesOf(control).uninstalled(ID);
    expect(naming.resolve(P("clean")).kind).toBe("retired");
    expect(decide([rule("deny", P("clean"))], "tidy").effect).toBe("deny");
    expect(decide([rule("ask", P("tidy"))], "tidy", [rule("allow", P("clean"))]).effect).toBe("ask");
  });

  test("a developer plugin's own manifest names it, recorded nowhere", () => {
    const names = commandNamesOf(control);
    names.useDev("@dev/probe", [{ name: "tidy", aliases: [live("clean"), retired("neat")] }]);
    const dev = (c: string) => `plugin:@dev/probe/${c}`;
    expect(naming.candidatesOf("plugin.command.run", { name: dev("tidy") }).map((c) => c.spelling)).toEqual([dev("tidy"), dev("clean"), dev("neat"), "rpc:plugin.command.run"]);
    expect(names.all("@dev/probe")).toEqual([]);
    names.dropDev("@dev/probe");
    expect(naming.resolve(dev("clean"))).toEqual({ kind: "unknown" });
  });
});

describe("hooks", () => {
  test("a PreCommand hook's match on an old name fires for the renamed command", async () => {
    install([{ name: "sweep", aliases: [live("tidy")] }]);
    const fired: HookAt[] = [];
    const engine = {
      fire: (_event: string, at: HookAt) => Effect.sync(() => (fired.push(at), {})),
      observe: () => undefined,
    };
    const points = chainHooks({ engine: engine as never, sessions: { get: () => SESSION }, reviews: () => undefined, naming });
    const input = { tag: "plugin.command.run", principal: AGENT, payload: { name: P("sweep") }, projectIds: ["01P"] } as unknown as PolicyInput;
    await Effect.runPromise(points.preCommand(input));
    const names = fired[0]!.names!;
    expect(names).toContain(P("tidy"));
    expect(names.some((n) => globMatch(P("tidy"), n))).toBe(true);
    // Without the record a hook on the old name sees only the new one.
    const bare = chainHooks({ engine: engine as never, sessions: { get: () => SESSION }, reviews: () => undefined });
    await Effect.runPromise(bare.preCommand(input));
    expect(fired[1]!.names).toEqual([P("sweep"), "rpc:plugin.command.run"]);
  });

  test("a plugin's PreCommand handler sees the old name among the call's commands", async () => {
    install([{ name: "sweep", aliases: [live("tidy")] }]);
    const serverData = join(dir, "hooks-data");
    mkdirSync(serverData);
    const seen: Array<{ payload?: { commands?: string[] } }> = [];
    const config = new HookConfig({ serverData, trustOf: () => undefined, dirOf: () => undefined, plugins: () => [{ plugin: "@acme/guard", event: "PreCommand", handler: "h" }], naming });
    const engine = makeHookEngine({
      config,
      serverData,
      audit: { append: () => undefined },
      notices: { notice: () => undefined, deliver: () => undefined },
      log: () => undefined,
      plugins: { run: async (_h, req) => (seen.push(req as never), { reply: "allow" }), digest: () => "d" },
    });
    try {
      const points = chainHooks({ engine, sessions: { get: () => SESSION }, reviews: () => undefined, naming });
      const input = { tag: "plugin.command.run", principal: AGENT, payload: { name: P("sweep") }, projectIds: ["01P"] } as unknown as PolicyInput;
      await Effect.runPromise(points.preCommand(input));
      expect(seen).toHaveLength(1);
      expect(seen[0]!.payload?.commands).toEqual([P("sweep"), P("tidy"), "rpc:plugin.command.run"]);
    } finally {
      await engine.close();
    }
  });
});
