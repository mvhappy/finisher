// "Agents may call this plugin unasked" (8J Task 2, Decision 4; plugins-first-class §14.0 answer
// 10): a per-plugin record in `control.db` (`plugins.agentsUnasked`) for a plugin holding `net` or
// `secrets`, set at install from the plan's tick, by the human-only `plugin.agents.set`, preset by
// a bundled install, asked for a developer plugin, and reset to ask by an update (or a bundled
// replacement) that widens what agents could reach unasked. Audited `plugin.agents`.
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type FinError, requiredScopes, SCOPES } from "@finisher/contracts";
import type { InstallPlan, Manifest } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { checkScopes } from "../src/chain/authorize.ts";
import { withChain } from "../src/chain/chain.ts";
import { Connections } from "../src/connections.ts";
import type { Audit, AuditInput } from "../src/control/audit.ts";
import { openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { installDevPlugin } from "../src/plugins/host/dev.ts";
import { CONSOLE as CONSOLE_P, LOCAL as LOCAL_P } from "../src/principal.ts";
import { AGENT, as, CONSOLE, code, codeOf, failure, hooks, MCP, NET, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const REAL = fileURLToPath(new URL("../../../resources/plugins/bundled", import.meta.url));
const ID = "@acme/tool";
const ORIGIN_B = "https://b.example.org";
const secrets = (names: string[]) => ({ perm: "secrets", names, mode: "brokered" });
const net = (...origins: string[]) => ({ perm: "net", origins });

/** The stored column, as SQLite has it: 1, 0 or null. */
const column = (id: string) => (f.control.db.prepare("SELECT agentsUnasked FROM plugins WHERE id = ?").get(id) as { agentsUnasked: number | null } | undefined)?.agentsUnasked;
const agentRows = (s: Setup | ReturnType<typeof f.service>) => s.rows().filter((r) => r.kind === "plugin.agents");

/** Plans `id` (an update with `update`) as the owner and installs it with `accept`. */
async function approve(s: Setup, id: string, accept: object, update = false): Promise<InstallPlan> {
  const plan = await run(s.h["plugin.plan"]({ id, ...(update ? { update: true } : {}) }, as(CONSOLE)));
  await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true, ...accept } }, as(CONSOLE)));
  return plan;
}

/** A copy of the app's bundled plugins with a code plugin `@finisher/<name>` of `version` and `permissions`, as a list entry. */
function bundledRoot(): string {
  const root = join(f.tmp, "bundled");
  cpSync(REAL, root, { recursive: true });
  return root;
}
function codeTree(root: string, name: string, version: string, permissions: object[]) {
  const dir = join(root, name);
  mkdirSync(join(dir, "dist"), { recursive: true });
  writeFileSync(join(dir, "dist", "plugin.mjs"), "export {};\n");
  const id = `@finisher/${name}`;
  writeFileSync(
    join(dir, "finisher-plugin.json"),
    JSON.stringify({
      manifestVersion: 1,
      id,
      version,
      kind: "code",
      hostApi: "^1.0",
      license: "MIT",
      publisher: { name: "Finisher" },
      platforms: ["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "win32-x64", "win32-arm64"],
      runtime: { type: "node", main: "dist/plugin.mjs", node: ">=24.0" },
      permissions,
    }),
  );
  return { id, version, treeHash: hooks.treeHash(dir) };
}
const standIn = (s: { native: { setBundledForTest(j: string | null): void } }, list: object[]) => s.native.setBundledForTest(JSON.stringify(list));
const PROBE = "@finisher/probe-net";
/** The bundled notice of `PROBE` in `plugin.list` as `who` lists it. */
const notice = async (s: { h: Setup["h"] }, who: typeof CONSOLE) => (await run(s.h["plugin.list"]({}, as(who)))).bundled?.plugins.find((p) => p.id === PROBE)?.asksMore;

describe("the install plan's tick", () => {
  test("install_records_tick", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [{ perm: "project:read" }, NET])] });
    const plan = await approve(s, ID, { agentsUnasked: true });
    expect(plan.agentAccess).toEqual({ offered: true });
    expect(column(ID)).toBe(1);
    expect(s.tables.installedOne(ID)?.agentsUnasked).toBe(true);
    expect(agentRows(s).map((r) => [r.principalKind, r.outcome, r.details])).toEqual([["console", "ok", { pluginId: ID, version: "1.0.0", unasked: true }]]);
    // `plugin.list` shows it.
    const list = await run(s.h["plugin.list"]());
    expect(list.plugins.find((p) => p.id === ID)?.agentsUnasked).toBe(true);
  });

  test("install_without_tick_records_ask", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [secrets(["api-key"])])] });
    await approve(s, ID, {});
    expect(column(ID)).toBe(0);
    expect(s.tables.installedOne(ID)?.agentsUnasked).toBe(false);
    // Ask is the default: nothing is audited for it.
    expect(agentRows(s)).toEqual([]);
  });

  test("install_tick_ignored_when_not_offered", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [{ perm: "project:read" }])] });
    const plan = await run(s.h["plugin.plan"]({ id: ID }, as(CONSOLE)));
    expect(plan.agentAccess).toBeUndefined();
    for (const agentsUnasked of [true, false]) {
      const e = await failure(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true, agentsUnasked } }, as(CONSOLE)));
      expect([e?.code, e?.details]).toEqual(["INVALID_REQUEST", { field: "accept.agentsUnasked", reason: "notOffered" }]);
    }
    expect(s.tables.installedOne(ID)).toBeUndefined();
    // The plan is still there: without the answer it installs, and the question does not arise.
    await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, as(CONSOLE)));
    expect(column(ID)).toBeNull();
    expect(s.tables.installedOne(ID)).not.toHaveProperty("agentsUnasked");
  });

  test("digest_unchanged_by_answer", async () => {
    // Ticked or not, the plan's own digest installs it: the answer is not part of what it binds.
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET]), code("@acme/tool-b", "1.0.0", [NET])] });
    for (const [id, agentsUnasked] of [[ID, true], ["@acme/tool-b", false]] as const) {
      const plan = await approve(s, id, { agentsUnasked });
      expect(plan.digest).toMatch(/^[0-9a-f]{64}$/);
      expect(column(id)).toBe(agentsUnasked ? 1 : 0);
    }
  });
});

describe("updates", () => {
  const widening: ReadonlyArray<[string, object[], object[]]> = [
    ["update_adding_net_resets_to_ask", [secrets(["api-key"])], [secrets(["api-key"]), NET]],
    ["update_adding_origin_resets", [NET], [net(...NET.origins, ORIGIN_B)]],
    ["update_adding_secret_name_resets", [NET, secrets(["api-key"])], [NET, secrets(["api-key", "other-key"])]],
    ["update_secret_to_raw_resets", [secrets(["api-key"])], [{ ...secrets(["api-key"]), mode: "raw" }]],
  ];
  for (const [name, from, to] of widening) {
    test(name, async () => {
      const s = await f.setup({ packages: [code(ID, "1.0.0", from)] });
      await approve(s, ID, { agentsUnasked: true });
      f.publish(s.reg, { packages: [code(ID, "1.1.0", to)] });
      const plan = await approve(s, ID, {}, true);
      expect(plan.agentAccess).toEqual({ offered: true, current: true, reset: true });
      expect([s.tables.installedOne(ID)?.version, column(ID)]).toEqual(["1.1.0", 0]);
      expect(agentRows(s).map((r) => r.details)).toEqual([
        { pluginId: ID, version: "1.0.0", unasked: true },
        { pluginId: ID, version: "1.1.0", unasked: false, reset: true },
      ]);
    });
  }

  test("update_reset_holds_when_record_changes_after_plan", async () => {
    // The plan was made while the record was ask; the person sets unasked before approving it.
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET])] });
    await approve(s, ID, {});
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [net(...NET.origins, ORIGIN_B)])] });
    const plan = await run(s.h["plugin.plan"]({ id: ID, update: true }, as(CONSOLE)));
    expect(plan.agentAccess).toEqual({ offered: true, current: false, reset: true });
    await run(s.h["plugin.agents.set"]({ id: ID, unasked: true }, as(CONSOLE)));
    await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, as(CONSOLE)));
    expect(column(ID)).toBe(0);
    expect(agentRows(s).at(-1)?.details).toEqual({ pluginId: ID, version: "1.1.0", unasked: false, reset: true });
  });

  test("update_keeping_grants_keeps_choice", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET, secrets(["api-key", "other-key"])])] });
    await approve(s, ID, { agentsUnasked: true });
    // The same origin, fewer secret names: nothing new is reachable.
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [NET, secrets(["api-key"])])] });
    const plan = await approve(s, ID, {}, true);
    expect(plan.agentAccess).toEqual({ offered: true, current: true });
    expect(column(ID)).toBe(1);
    // A person's ask is kept as well, and a person may answer again on an update.
    await run(s.h["plugin.agents.set"]({ id: ID, unasked: false }, as(CONSOLE)));
    f.publish(s.reg, { packages: [code(ID, "1.2.0", [NET, secrets(["api-key"])])] });
    await approve(s, ID, {}, true);
    expect(column(ID)).toBe(0);
    f.publish(s.reg, { packages: [code(ID, "1.3.0", [NET, secrets(["api-key"])])] });
    await approve(s, ID, { agentsUnasked: true }, true);
    expect(column(ID)).toBe(1);
    // An update that drops `net` and `secrets` drops the question.
    f.publish(s.reg, { packages: [code(ID, "1.4.0", [{ perm: "project:read" }])] });
    expect((await approve(s, ID, {}, true)).agentAccess).toBeUndefined();
    expect(column(ID)).toBeNull();
    // Clearing a person's unasked is audited, as a reset is.
    expect(agentRows(s).at(-1)?.details).toEqual({ pluginId: ID, version: "1.4.0", unasked: false, dropped: true });
  });
});

describe("plugin.agents.set", () => {
  test("agents_set_human_only_audited_revocable", async () => {
    // Only a person: `plugin.admin` is human-only, for `local`, `agent` and `mcp` alike.
    const { subject: _s, ...notAPerson } = LOCAL_P;
    for (const p of [LOCAL_P, { ...notAPerson, kind: "agent" as const, id: AGENT.id, scopes: [...SCOPES] }, { ...notAPerson, kind: "mcp" as const, id: MCP.id, scopes: [...SCOPES] }]) {
      const seen: string[] = [];
      const connections = new Connections("socket", () => "/sd/run/fin.sock");
      connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
      connections.get(1)!.principal = p;
      const audit = { append: (_: AuditInput) => undefined } as unknown as Audit;
      const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
      const chained = withChain({ "plugin.agents.set": () => Effect.sync(() => (seen.push(p.kind), {})) }, { connections, projects, audit }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
      expect(await codeOf(chained["plugin.agents.set"]!({ id: ID, unasked: true }, { client: { id: 1 }, headers: {} })), p.kind).toBe("HUMAN_ONLY");
      expect(seen).toEqual([]);
    }
    expect(requiredScopes("plugin.agents.set", { id: ID, unasked: true })).toEqual(["plugin.admin"]);
    expect(checkScopes("plugin.agents.set", ["plugin.admin"], CONSOLE_P)).toBeUndefined();

    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET]), code("@acme/plain", "1.0.0")] });
    expect(await codeOf(s.h["plugin.agents.set"]({ id: ID, unasked: true }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
    await approve(s, ID, {});
    const set = await run(s.h["plugin.agents.set"]({ id: ID, unasked: true }, as(CONSOLE)));
    expect(set.plugin).toMatchObject({ id: ID, agentsUnasked: true });
    expect(column(ID)).toBe(1);
    // Revocable: back to ask.
    expect((await run(s.h["plugin.agents.set"]({ id: ID, unasked: false }, as(CONSOLE)))).plugin.agentsUnasked).toBe(false);
    expect(column(ID)).toBe(0);
    expect(agentRows(s).map((r) => [r.principalKind, r.outcome, r.details])).toEqual([
      ["console", "failed", { pluginId: ID, unasked: true, code: "PLUGIN_NOT_INSTALLED" }],
      ["console", "ok", { pluginId: ID, unasked: true }],
      ["console", "ok", { pluginId: ID, unasked: false }],
    ]);
    // A plugin holding neither `net` nor `secrets` has no such record.
    await approve(s, "@acme/plain", {});
    const e = await failure(s.h["plugin.agents.set"]({ id: "@acme/plain", unasked: true }, as(CONSOLE)));
    expect([e?.code, e?.details]).toEqual(["INVALID_REQUEST", { field: "id", reason: "notOffered" }]);
    expect(column("@acme/plain")).toBeNull();
    expect(agentRows(s).at(-1)).toMatchObject({ outcome: "failed", code: "INVALID_REQUEST" });
  });
});

describe("bundled and developer plugins", () => {
  test("bundled_install_preset_unasked", async () => {
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    expect(column(PROBE)).toBe(1);
    expect(agentRows(s).map((r) => [r.principalKind, r.details])).toEqual([["system", { pluginId: PROBE, version: "1.0.0", unasked: true, auto: true }]]);
  });

  test("bundled_upgrade_keeps_persons_ask", async () => {
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    await run(s.h["plugin.agents.set"]({ id: PROBE, unasked: false }, as(CONSOLE)));
    // The app update brings 1.1.0 with the same grants, then the same version rebuilt.
    standIn(s, [codeTree(root, "probe-net", "1.1.0", [NET])]);
    await run(s.plugins.syncBundled());
    expect([s.tables.installedOne(PROBE)?.version, column(PROBE)]).toEqual(["1.1.0", 0]);
    writeFileSync(join(root, "probe-net", "dist", "extra.mjs"), "export {};\n");
    standIn(s, [codeTree(root, "probe-net", "1.1.0", [NET])]);
    await run(s.plugins.syncBundled());
    expect(column(PROBE)).toBe(0);
  });

  test("bundled_upgrade_adding_origin_resets", async () => {
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    expect(column(PROBE)).toBe(1);
    standIn(s, [codeTree(root, "probe-net", "1.1.0", [net(...NET.origins, ORIGIN_B)])]);
    await run(s.plugins.syncBundled());
    expect([s.tables.installedOne(PROBE)?.version, column(PROBE)]).toEqual(["1.1.0", 0]);
    expect(agentRows(s).map((r) => r.details)).toEqual([
      { pluginId: PROBE, version: "1.0.0", unasked: true, auto: true },
      { pluginId: PROBE, version: "1.1.0", unasked: false, reset: true, auto: true },
    ]);
    // A rebuilt 1.1.0 that adds another origin is the same comparison: still ask, no new preset.
    await run(s.h["plugin.agents.set"]({ id: PROBE, unasked: true }, as(CONSOLE)));
    standIn(s, [codeTree(root, "probe-net", "1.1.0", [net(...NET.origins, ORIGIN_B, "https://c.example.org")])]);
    await run(s.plugins.syncBundled());
    expect(column(PROBE)).toBe(0);
  });

  test("bundled_widening_installs_with_one_time_notice", async () => {
    // Owner decision 2026-11-30, option (a) (Gitea #877): the app update counts as the
    // person's acceptance, so it installs; the person gets a notice with the permission diff
    // until they have seen it, and agents ask again (8J Decision 4).
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    expect(column(PROBE)).toBe(1);
    expect(await notice(s, AGENT)).toBeUndefined();
    const wider = net(...NET.origins, ORIGIN_B);
    standIn(s, [codeTree(root, "probe-net", "1.1.0", [wider, secrets(["api-key"])])]);
    await run(s.plugins.syncBundled());
    expect([s.tables.installedOne(PROBE)?.version, column(PROBE)]).toEqual(["1.1.0", 0]);
    const asksMore = { from: "1.0.0", added: [secrets(["api-key"])], widened: [{ granted: NET, asked: wider }], riskUp: expect.any(Boolean) };
    // The audit log keeps its count; never the origins, which are links (5A Decision 4).
    expect(s.rows().filter((r) => r.kind === "plugin.grant").at(-1)?.details).toEqual({ pluginId: PROBE, version: "1.1.0", permissionsAdded: 2, auto: true });
    // It outlives the run that made it: a restart before anyone looked keeps it.
    const again = f.service({ bundledRoot: root });
    standIn(again, [codeTree(root, "probe-net", "1.1.0", [wider, secrets(["api-key"])])]);
    await run(again.plugins.syncBundled());
    // An agent's listing shows it and leaves it; a person's shows it once.
    expect(await notice(again, AGENT)).toEqual(asksMore);
    expect(await notice(again, AGENT)).toEqual(asksMore);
    expect(await notice(again, CONSOLE)).toEqual(asksMore);
    expect(await notice(again, CONSOLE)).toBeUndefined();
    expect(await notice(again, AGENT)).toBeUndefined();
    // An app update that asks for nothing more carries no notice either.
    standIn(again, [codeTree(root, "probe-net", "1.2.0", [wider])]);
    await run(again.plugins.syncBundled());
    expect(await notice(again, CONSOLE)).toBeUndefined();
  });

  test("bundled_rebuild_that_widens_gets_the_notice", async () => {
    // A rebuilt app with the same version and other bytes is replaced as an install: a widening
    // there resets the tick, so it carries the notice as a version update does (review, codex).
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    const wider = net(...NET.origins, ORIGIN_B);
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [wider])]);
    await run(s.plugins.syncBundled());
    expect([s.tables.installedOne(PROBE)?.version, column(PROBE)]).toEqual(["1.0.0", 0]);
    expect(await notice(s, CONSOLE)).toEqual({ from: "1.0.0", added: [], widened: [{ granted: NET, asked: wider }], riskUp: expect.any(Boolean) });
    // A rebuild that asks for nothing more: no notice, the tick kept.
    await run(s.h["plugin.agents.set"]({ id: PROBE, unasked: true }, as(CONSOLE)));
    writeFileSync(join(root, "probe-net", "dist", "plugin.mjs"), "export const rebuilt = true;\n");
    standIn(s, [{ id: PROBE, version: "1.0.0", treeHash: hooks.treeHash(join(root, "probe-net")) }]);
    await run(s.plugins.syncBundled());
    expect([await notice(s, CONSOLE), column(PROBE)]).toEqual([undefined, 1]);
  });

  test("bundled_notice_survives_a_rebuild_and_a_crash_after_the_install", async () => {
    // Review (codex): the notice is the widening of the installed grants over the ones a person
    // last acknowledged (`plugins.bundledAck.<id>`), derived when read: no later step can lose it.
    const root = bundledRoot();
    const s = f.service({ bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    const wider = net(...NET.origins, ORIGIN_B);
    const asksMore = { from: "1.0.0", added: [], widened: [{ granted: NET, asked: wider }], riskUp: expect.any(Boolean) };
    // The crash: the replacement's install commits, and nothing after it runs.
    const v11 = codeTree(root, "probe-net", "1.1.0", [wider]);
    standIn(s, [v11]);
    await run(s.life.installBundled(root, v11));
    const restarted = f.service({ bundledRoot: root });
    standIn(restarted, [v11]);
    await run(restarted.plugins.syncBundled());
    expect([restarted.tables.installedOne(PROBE)?.version, column(PROBE)]).toEqual(["1.1.0", 0]);
    expect(await notice(restarted, AGENT)).toEqual(asksMore);
    // A rebuild of 1.1.0 that keeps the wider grants asks for nothing new: the unread notice stays.
    writeFileSync(join(root, "probe-net", "dist", "plugin.mjs"), "export const rebuilt = true;\n");
    standIn(restarted, [{ id: PROBE, version: "1.1.0", treeHash: hooks.treeHash(join(root, "probe-net")) }]);
    await run(restarted.plugins.syncBundled());
    expect(await notice(restarted, CONSOLE)).toEqual(asksMore);
    expect(await notice(restarted, CONSOLE)).toBeUndefined();
  });

  test("dev_net_plugin_asked", async () => {
    const s = f.service();
    const manifest = (id: string, permissions: object[]) =>
      ({ manifestVersion: 1, id, version: "0.1.0", kind: "code", hostApi: "^1.0", license: "MIT", publisher: { name: "Dev" }, runtime: { type: "node", main: "dist/plugin.mjs" }, permissions }) as unknown as Manifest;
    installDevPlugin(s.tables, { dir: f.tmp, manifest: manifest("@dev/net", [NET]) }, 5);
    expect(column("@dev/net")).toBe(0);
    // Not set by a person either: a developer's tree changes under the record (8J Task 2 review).
    const e = await failure(s.h["plugin.agents.set"]({ id: "@dev/net", unasked: true }, as(CONSOLE)));
    expect([e?.code, e?.details]).toEqual(["INVALID_REQUEST", { field: "id", reason: "devPlugin" }]);
    expect(column("@dev/net")).toBe(0);
    installDevPlugin(s.tables, { dir: f.tmp, manifest: manifest("@dev/plain", [{ perm: "project:read" }]) }, 5);
    expect(column("@dev/plain")).toBeNull();
  });

  test("fork_ticked_matches_original_record", async () => {
    // The fork test (plugins-first-class §2.4, design addition 6): a registry fork of a bundled
    // plugin, ticked at install, has the record the bundled original was preset with.
    const root = bundledRoot();
    const s = await f.setup({ packages: [code("@acme/probe-net", "1.0.0", [NET])] }, { bundledRoot: root });
    standIn(s, [codeTree(root, "probe-net", "1.0.0", [NET])]);
    await run(s.plugins.syncBundled());
    await approve(s, "@acme/probe-net", { agentsUnasked: true });
    const record = (id: string) => ({ column: column(id), row: s.tables.installedOne(id)?.agentsUnasked, grants: s.tables.grants(id) });
    expect(record("@acme/probe-net")).toEqual(record(PROBE));
    expect(record(PROBE).column).toBe(1);
  });
});

describe("plugins 0010", () => {
  const chains = (upTo: number, minReaderVersion: number): ChainRegistry => {
    const r = new ChainRegistry();
    const core = CONTROL_CHAINS.get("core")!;
    r.register("core", core.migrations, core);
    const all = CONTROL_CHAINS.get("plugins")!;
    r.register("plugins", all.migrations.slice(0, upTo), upTo === all.migrations.length ? all : { minReaderVersion });
    return r;
  };
  const dirs: string[] = [];
  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
  });

  test("migration_0010_on_a_version_9_database: the column is added, rows hold null, and readers before 10 refused", async () => {
    const dir = mkdtempSync(join(tmpdir(), "finisherd-agents-unasked-"));
    dirs.push(dir);
    const old = openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(9, 9) });
    old.db.prepare("INSERT INTO plugins (id, version, source, kind, enabled, state, autoUpdate, installedBy, installedAt, updatedAt, treeHash, dir) VALUES (?, '1.0.0', 'registry', 'code', 1, 'active', 0, 'console:console', 1, 1, 't', 'd')").run(ID);
    await old.close();
    const now = openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: CONTROL_CHAINS });
    // NULL is never `1`: a plugin holding `net` or `secrets` is asked about until its next install.
    expect({ ...(now.db.prepare("SELECT id, agentsUnasked FROM plugins").get() as object) }).toEqual({ id: ID, agentsUnasked: null });
    expect(() => now.db.prepare("UPDATE plugins SET agentsUnasked = 2").run()).toThrow(/CHECK/);
    expect(now.db.prepare("SELECT value FROM meta WHERE key = 'minReaderVersion.plugins'").get()).toMatchObject({ value: "10" });
    await now.close();
    // A server before 0010 would keep the tick through an update that widens `net` or `secrets`.
    let err: unknown;
    try {
      openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(9, 9) });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "plugins", minReaderVersion: 10, readerVersion: 9 }] } });
  });
});
