// `default.plugin-egress` (8J Task 4, Decision 6; plugins-first-class §6.3 M5, §14.0 answer 10):
// an agent's call that runs the code of a plugin holding `net` or `secrets` asks, unless the
// person ticked "agents may call this plugin unasked" for it (bundled plugins come pre-ticked).
// The condition, `where.pluginHolds`, is resolved by the server from the plugin the call would
// run, named per plugin first by `commandsOf` (`plugin:<id>/<cmd>`, `plugin:<id>/analyze:<a>`),
// so a remembered allow lifts it for that one plugin. A call that runs no plugin code is outside
// the rule; one whose plugin cannot be resolved holds (fail closed) under `plugin:?/…`, a name no
// remembered allow ever lifts.
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import type { AnalyzerContribution } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type AnalyzerRow, setAnalyzerSource } from "../src/analysis/choose.ts";
import { rememberable, subjectOf } from "../src/agent/approvals/index.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { commandsOf } from "../src/agent/command-of.ts";
import { DEFAULT_RULES, PLUGIN_RUNNING_CALLS } from "../src/agent/default-rules.ts";
import type { PluginRecord, PluginRecords } from "../src/agent/rules-plugin-holds.ts";
import type { Lifts, RuleSource } from "../src/agent/rules.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { openControlStore } from "../src/control/db.ts";
import { pluginRecordsFor, pluginRecordsOf } from "../src/plugins/agent-access.ts";
import { PluginTables } from "../src/plugins/tables.ts";

const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "plugin.read", "jobs.submit"], projects: ["01P", "01Q"], branches: ["br1"], human: false };
const PROJECTS: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
const EGRESS = DEFAULT_RULES.find((r) => r.id === "default.plugin-egress")!;

/** A plugin's record: its granted permissions' names and the person's tick (version 1.0.0; `net`'s one origin). */
const rec = (perms: readonly string[], unasked: boolean): PluginRecord => ({ version: "1.0.0", perms, unasked, grants: `g:${perms.join(",")}`, egress: perms.filter((p) => p === "net" || p === "secrets").map((p) => `${p}:`), tick: "e1" });

/** The plugins' records: grants and the person's tick, by id (a missing id: no row). */
let records: Map<string, PluginRecord | "unreadable">;
const RECORDS: PluginRecords = {
  of: (id) => {
    const r = records.get(id);
    if (r === "unreadable") throw new Error("control.db is locked");
    return r;
  },
};

function analyzer(plugin: string, o: { bundled?: boolean; id?: string } = {}): AnalyzerRow {
  const id = o.id ?? "transcribe";
  const contribution = { id, artifact: "transcript", appliesTo: { languages: ["en"] } } as unknown as AnalyzerContribution;
  return { id: `${plugin}:${id}`, plugin: { id: plugin, version: "1.0.0", source: o.bundled === true ? "bundled" : "registry", bundled: o.bundled === true }, grants: [], contribution, models: [] };
}

let restore: () => void;
beforeEach(() => {
  records = new Map<string, PluginRecord | "unreadable">([
    ["@acme/net", rec(["net", "project:read"], false)],
    ["@acme/vault", rec(["secrets"], false)],
    ["@acme/local", rec(["project:read"], false)],
    ["@acme/ticked", rec(["net"], true)],
    ["@acme/asr", rec(["net"], false)],
    ["@other/asr", rec(["net"], false)],
    // A bundled install pre-sets the tick (8J Task 2).
    ["@finisher/speech", rec(["net"], true)],
  ]);
  restore = setAnalyzerSource(() => [analyzer("@finisher/speech", { bundled: true }), analyzer("@acme/asr"), analyzer("@other/asr")]);
});
afterEach(() => restore());

const source = (rules: readonly Rule[], lifts?: Lifts): RuleSource => ({ layers: () => ({ rules, projects: new Map(), ...(lifts === undefined ? {} : { lifts }) }) });
const input = (tag: string, payload: Record<string, unknown>, host?: PolicyInput["host"], principal: Principal = AGENT): PolicyInput => ({
  tag: tag as PolicyInput["tag"],
  rule: ruleOf(tag as PolicyInput["tag"]),
  principal,
  payload,
  projects: PROJECTS,
  projectIds: typeof payload.projectId === "string" ? [payload.projectId] : ["01P"],
  ...(host === undefined ? {} : { host }),
});
type Asked = { ask?: { rule: string; layer: string; command: string }; deny?: unknown } | undefined;
async function decide(tag: string, payload: Record<string, unknown>, o: { rules?: readonly Rule[]; lifts?: Lifts; host?: PolicyInput["host"]; records?: PluginRecords | null; principal?: Principal } = {}): Promise<Asked> {
  const plugins = o.records === null ? {} : { plugins: o.records ?? RECORDS };
  const policy = commandRules(source(o.rules ?? DEFAULT_RULES, o.lifts), { get: (id) => (id === SESSION.id ? SESSION : undefined) }, plugins);
  return (await Effect.runPromise(policy(input(tag, payload, o.host, o.principal)))) as Asked;
}
const run = (name: string, projectId = "01P") => ({ projectId, name, args: {} });
const analyze = (o: Record<string, unknown> = {}) => ({ projectId: "01P", asset: "a1", kind: "transcript", language: "en", ...o });
/** Let through: no opinion, or an allow (carrying the plugin it was decided on). */
const lets = (o: Asked): boolean => o === undefined || (o.ask === undefined && o.deny === undefined);
const egressAsk = (command: string) => ({ ask: expect.objectContaining({ rule: "default.plugin-egress", layer: "default", command }) });

describe("default.plugin-egress asks for a call into a plugin that can send data out", () => {
  test("egress_asks_for_net_plugin_command: plugin.command.run of a net plugin asks, naming the plugin command; a plugin with neither is not asked", async () => {
    expect(await decide("plugin.command.run", run("plugin:@acme/net/fetch"))).toEqual(egressAsk("plugin:@acme/net/fetch"));
    expect(lets(await decide("plugin.command.run", run("plugin:@acme/local/tidy")))).toBe(true);
  });

  test("egress_asks_for_net_plugin_file_command: plugin.file.run of a net plugin's file command asks, named plugin-first, for an agent and an MCP client alike; a local plugin's does not", async () => {
    const file = (name: string) => ({ projectId: "01P", name, args: {}, from: "workspace/shared/a.srt" });
    expect(commandsOf("plugin.file.run", file("plugin:@acme/net/import-srt"))[0]).toBe("plugin:@acme/net/import-srt");
    expect(await decide("plugin.file.run", file("plugin:@acme/net/import-srt"))).toEqual(egressAsk("plugin:@acme/net/import-srt"));
    expect(await decide("plugin.file.run", file("plugin:@acme/vault/export-edl"))).toEqual(egressAsk("plugin:@acme/vault/export-edl"));
    expect(lets(await decide("plugin.file.run", file("plugin:@acme/local/import-srt")))).toBe(true);
    expect(lets(await decide("plugin.file.run", file("plugin:@acme/ticked/import-srt")))).toBe(true);
    // An MCP client is outside stage 5 (agent sessions only), as for a command: a file command
    // answers it as `plugin.command.run` of the same name does.
    const mcp: Principal = { ...AGENT, kind: "mcp", id: "01H000000000000000000000MC" };
    for (const name of ["plugin:@acme/net/import-srt", "plugin:@acme/local/import-srt"]) {
      expect(await decide("plugin.file.run", file(name), { principal: mcp })).toEqual(await decide("plugin.command.run", run(name), { principal: mcp }));
    }
  });

  test("egress_asks_for_secrets_plugin", async () => {
    expect(await decide("plugin.command.run", run("plugin:@acme/vault/sign"))).toEqual(egressAsk("plugin:@acme/vault/sign"));
  });

  test("the host's commit of a net plugin's command is named by it and asks too", async () => {
    const host = { via: { plugin: "@acme/net@1.0.0", command: "fetch" }, dryRun: false };
    expect(await decide("tx.commit", { projectId: "01P", tx: { ops: [] } }, { host })).toEqual(egressAsk("plugin:@acme/net/fetch"));
  });

  test("egress_skipped_when_agents_unasked: the person's tick lifts the rule for that plugin", async () => {
    expect(lets(await decide("plugin.command.run", run("plugin:@acme/ticked/fetch")))).toBe(true);
    records.set("@acme/ticked", rec(["net"], false));
    expect(await decide("plugin.command.run", run("plugin:@acme/ticked/fetch"))).toEqual(egressAsk("plugin:@acme/ticked/fetch"));
  });

  test("bundled_preset_not_asked: the bundled analyzer's plugin holds net, pre-ticked, so its analysis is not asked", async () => {
    expect(commandsOf("analysis.run", analyze())[0]).toBe("plugin:@finisher/speech/analyze:transcribe");
    expect(lets(await decide("analysis.run", analyze()))).toBe(true);
  });

  test("egress_covers_analysis_run_of_net_analyzer: analysis.run and analysis.runLibrary of a non-bundled net analyzer ask", async () => {
    expect(await decide("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }))).toEqual(egressAsk("plugin:@acme/asr/analyze:transcribe"));
    expect(await decide("analysis.runLibrary", { library: "l1", fingerprint: "f", kind: "transcript", language: "en", analyzer: "@acme/asr:transcribe" })).toEqual(egressAsk("plugin:@acme/asr/analyze:transcribe"));
  });

  test("builtin_analyzer_run_not_held: a call that runs no plugin code is outside the rule", async () => {
    // No analysis is asked for (no kind: the RPC refuses it before any analyzer is chosen), a read, an agent's own commit.
    expect(commandsOf("analysis.run", { projectId: "01P", asset: "a1" }).some((n) => n.startsWith("plugin:"))).toBe(false);
    expect(await decide("analysis.run", { projectId: "01P", asset: "a1" })).toBeUndefined();
    expect(await decide("analysis.status", { projectId: "01P", asset: "a1", kind: "transcript" })).toBeUndefined();
    expect(await decide("tx.commit", { projectId: "01P", tx: { ops: [] } })).toBeUndefined();
    // Without the plugins' records it still asks nothing of a call that runs no plugin code.
    expect(await decide("analysis.status", { projectId: "01P", asset: "a1", kind: "transcript" }, { records: null })).toBeUndefined();
  });

  test("unresolvable_plugin_holds_fails_closed: an unknown analyzer, a plugin with no row, an unreadable row, no records at all", async () => {
    expect(await decide("analysis.run", analyze({ analyzer: "@nobody/x:transcribe" }))).toEqual(egressAsk("plugin:?/analyze:@nobody/x:transcribe"));
    expect(await decide("plugin.command.run", run("plugin:@nobody/x/go"))).toEqual(egressAsk("plugin:@nobody/x/go"));
    records.set("@acme/local", "unreadable");
    expect(await decide("plugin.command.run", run("plugin:@acme/local/tidy"))).toEqual(egressAsk("plugin:@acme/local/tidy"));
    expect(await decide("plugin.command.run", run("plugin:@acme/ticked/fetch"), { records: null })).toEqual(egressAsk("plugin:@acme/ticked/fetch"));
  });

  test("unresolvable_analyzer_name_never_remembered: its card offers no remember, and a proven allow of the name lifts nothing", async () => {
    const name = "plugin:?/analyze:@nobody/x:transcribe";
    const subject = subjectOf({ command: name, tag: "analysis.run", payload: analyze({ analyzer: "@nobody/x:transcribe" }), rule: EGRESS.id, layer: "default" });
    expect(subject).toMatchObject({ remember: false });
    expect(rememberable({ subject })).toBe(false);
    // A card stored without the marker is judged by its command too.
    expect(rememberable({ subject: { ...subject, remember: undefined } })).toBe(false);
    const allow: Rule = { id: "r1", effect: "allow", command: name, layer: "local", source: "approval:x", createdAt: 1 };
    const lifts: Lifts = { remembered: new Map([[allow, { projectId: "01P" }]]), projectIds: ["01P"] };
    expect(await decide("analysis.run", analyze({ analyzer: "@nobody/x:transcribe" }), { rules: [...DEFAULT_RULES, allow], lifts })).toEqual(egressAsk(name));
  });
});

describe("the rule's names and patterns", () => {
  test("egress_patterns_name_plugins_only: every pattern starts plugin:, none is an RPC's", () => {
    const egress = DEFAULT_RULES.filter((r) => r.id === "default.plugin-egress");
    expect(egress.length).toBeGreaterThan(0);
    for (const r of egress) {
      expect(r.command.startsWith("plugin:"), r.command).toBe(true);
      expect(["analysis.run", "analysis.runLibrary", "plugin.command.run", "tx.commit"]).not.toContain(r.command);
      expect(r.command.startsWith("rpc:")).toBe(false);
      expect(r).toMatchObject({ effect: "ask", where: { pluginHolds: ["net", "secrets"] } });
    }
  });

  test("per_plugin_name_first_in_commandsOf: the plugin's name comes before the RPC's, and the card names it", async () => {
    expect(commandsOf("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }))[0]).toBe("plugin:@acme/asr/analyze:transcribe");
    expect(commandsOf("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }))).toContain("rpc:analysis.run");
    expect(commandsOf("plugin.command.run", run("plugin:@acme/net/fetch"))[0]).toBe("plugin:@acme/net/fetch");
    expect((await decide("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" })))?.ask?.command).toBe("plugin:@acme/asr/analyze:transcribe");
  });

  test("egress_rule_lists_every_plugin_running_rpc: every site that submits a via.plugin job is a listed call, or runs inside one", () => {
    // Each file of finisherd that puts a plugin in a job's `via`, and the agent calls it serves.
    // A new site fails here until it is classified: a new RPC goes into PLUGIN_RUNNING_CALLS.
    const SITES: Record<string, readonly string[]> = {
      "analysis/run-submit.ts": ["analysis.run", "analysis.runLibrary"],
      "plugins/host/command-run.ts": ["plugin.command.run"],
      "plugins/host/commit-channel.ts": ["tx.commit"],
      // A plugin's own `job.submit`, from inside a job the call above already asked for.
      "plugins/host/job-submit.ts": [],
      // A hook's job: an event's, never an agent's call.
      "plugins/host/hooks.ts": [],
      // The library stage's jobs: the server's own, owned by `system`; an agent's `library.set`
      // that would turn on one able to send data out is refused (`analysis/stage-gate.ts`).
      "analysis/stage.ts": [],
      // The analyze kind reading its own manifest, and its submit helper for the server's stages.
      "jobs/kinds/analyze.ts": [],
      // A surface's render (8K): people-only (`plugin.ui.render`, no agent call), and its job has no
      // egress at all (`EGRESS_DENIED {reason: surfaceJob}`, fc U7), so no egress rule lists it.
      "plugins/ui/render.ts": [],
      // The file-command kind (8L): `plugin.file.run` submits it, and is listed.
      "jobs/kinds/plugin.file.ts": ["plugin.file.run"],
    };
    const src = fileURLToPath(new URL("../src/", import.meta.url));
    const files = (d: string): string[] => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? files(join(d, f)) : f.endsWith(".ts") ? [join(d, f)] : []));
    const found = files(src).filter((f) => /via: \{ ?plugin/.test(readFileSync(f, "utf8"))).map((f) => relative(src, f).split("\\").join("/"));
    expect(found.sort()).toEqual(Object.keys(SITES).sort());
    expect([...PLUGIN_RUNNING_CALLS].sort()).toEqual([...new Set(Object.values(SITES).flat())].sort());
    // Each listed call is named by its plugin first.
    expect(commandsOf("analysis.runLibrary", { library: "l1", fingerprint: "f", kind: "transcript", language: "en" })[0]).toBe("plugin:@finisher/speech/analyze:transcribe");
  });
});

describe("a remembered allow lifts the ask for one plugin and one project", () => {
  const remembered = (command: string, projectId: string): { rule: Rule; lifts: Lifts } => {
    const rule: Rule = { id: `r-${command}`, effect: "allow", command, layer: "local", source: "approval:x", createdAt: 1 };
    // As a remember of the egress card writes it: bound to the plugin's version, egress and tick epoch then (agent 0023, plugins 0013).
    const plugin = /^plugin:(@[^/]+\/[^/]+)\//.exec(command)?.[1];
    const approved = plugin === undefined ? undefined : records.get(plugin);
    const egress = plugin === undefined ? {} : { egress: { plugin, version: "1.0.0", tokens: typeof approved === "object" ? approved.egress : [], tick: "e1" } };
    return { rule, lifts: { remembered: new Map([[rule, { projectId, ...egress }]]), projectIds: [projectId] } };
  };

  test("remembered_exact_allow_lifts_per_project", async () => {
    const { rule, lifts } = remembered("plugin:@acme/net/fetch", "01P");
    expect(lets(await decide("plugin.command.run", run("plugin:@acme/net/fetch"), { rules: [...DEFAULT_RULES, rule], lifts }))).toBe(true);
    // Another project: its call names 01Q, which no remembered allow covers.
    expect(await decide("plugin.command.run", run("plugin:@acme/net/fetch", "01Q"), { rules: [...DEFAULT_RULES, rule], lifts: { ...lifts, projectIds: ["01Q"] } })).toEqual(egressAsk("plugin:@acme/net/fetch"));
    // Another command of another plugin stays asked.
    expect(await decide("plugin.command.run", run("plugin:@acme/vault/sign"), { rules: [...DEFAULT_RULES, rule], lifts })).toEqual(egressAsk("plugin:@acme/vault/sign"));
  });

  test("remembered_analysis_run_allow_does_not_lift_egress_for_other_plugin", async () => {
    // Two net analyzers with one local id: an allow remembered for one plugin's lifts that plugin's only.
    const { rule, lifts } = remembered(commandsOf("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }))[0]!, "01P");
    expect(lets(await decide("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }), { rules: [...DEFAULT_RULES, rule], lifts }))).toBe(true);
    expect(await decide("analysis.run", analyze({ analyzer: "@other/asr:transcribe" }), { rules: [...DEFAULT_RULES, rule], lifts })).toEqual(egressAsk("plugin:@other/asr/analyze:transcribe"));
    // A remembered allow of the RPC lifts no plugin's ask: the rule never names it.
    const rpc = remembered("analysis.run", "01P");
    expect(await decide("analysis.run", analyze({ analyzer: "@acme/asr:transcribe" }), { rules: [...DEFAULT_RULES, rpc.rule], lifts: rpc.lifts })).toEqual(egressAsk("plugin:@acme/asr/analyze:transcribe"));
  });
});

describe("the records the rule reads (plugins/agent-access.ts)", () => {
  test("pluginRecordsOf: an installed row's granted permissions and tick; a developer plugin is never unasked; no row is none", () => {
    const dir = mkdtempSync(join(tmpdir(), "egress-records-"));
    const control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    try {
      const tables = new PluginTables(control);
      const add = (id: string, source: "registry" | "dev", agentsUnasked: boolean | null) =>
        tables.addPlugin({ id, version: "1.0.0", source, treeHash: "t", dir, kind: "code", enabled: true, state: "active", agentsUnasked, installedBy: "console:console", installedAt: 0 });
      add("@acme/net", "registry", true);
      tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ perm: "net", origins: ["https://api.example.org"] }), JSON.stringify({ perm: "project:read" })], "console:console", 0);
      add("@acme/dev", "dev", true);
      tables.setGrants("@acme/dev", "1.0.0", [JSON.stringify({ perm: "secrets", names: ["k"], mode: "brokered" })], "console:console", 0);
      const records = pluginRecordsOf(tables);
      expect(records.of("@acme/net")).toMatchObject({ version: "1.0.0", perms: ["net", "project:read"], unasked: true, egress: ["net:https://api.example.org"] });
      expect(records.of("@acme/net")?.grants).toMatch(/^sha256:[0-9a-f]{64}$/);
      expect(records.of("@acme/dev")).toMatchObject({ perms: ["secrets"], unasked: false, egress: ["secrets(brokered):k"] });
      expect(records.of("@acme/none")).toBeUndefined();
      // The server's port opens the tables at its first read, and decides the same.
      expect(pluginRecordsFor(control).of("@acme/net")).toEqual(records.of("@acme/net"));
      // A grant entry without its permission is an error (unresolvable: the rule holds), never a grant without egress.
      tables.setGrants("@acme/net", "1.0.0", [JSON.stringify({ origins: ["https://api.example.org"] })], "console:console", 0);
      expect(() => records.of("@acme/net")).toThrow(/without its permission/);
    } finally {
      control.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
