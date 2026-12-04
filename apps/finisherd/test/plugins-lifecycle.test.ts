// The plugin lifecycle (8A plan Task 9b): plans from verified registry targets, the owner's
// approval of a person's plan, updates (automatic only for a person's refresh of content that
// widens nothing), enable, disable, remove, advisories, suggestions and the audit log, over
// fin-node's `Registry` and the `plugins` chain of `control.db`.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, type Principal, requiredScopes, SCOPES, type Scope } from "@finisher/contracts";
import { Registry, testHooks } from "@finisher/fin-node";
import { Effect, Exit, Layer } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { checkScopes } from "../src/chain/authorize.ts";
import { withChain } from "../src/chain/chain.ts";
import { Connections } from "../src/connections.ts";
import { Audit, type AuditInput } from "../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { CONSOLE as CONSOLE_P, LOCAL as LOCAL_P } from "../src/principal.ts";

/** `LOCAL` without the owner's subject: the base of a non-person principal in these fixtures (arch D53). */
const { subject: _ownerSubject, ...NOT_A_PERSON } = LOCAL_P;
import { makePlugins, type MakePluginsOptions } from "../src/plugins/registries.ts";
import { type ManifestCheck, refusalOf } from "../src/plugins/manifest-check.ts";
import type { InstallPlan, ValidationReport } from "@finisher/core-types";
import { finError } from "../src/errors.ts";
import { pluginHandlers } from "../src/plugins/rpc.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { MAX_SUGGESTIONS, pluginSuggestions } from "../src/reviews/suggestions.ts";
import { PLUGINS_MIGRATIONS, PluginTables } from "../src/plugins/tables.ts";
import { SAMPLE_PAYLOADS } from "./support/payloads.ts";
import { currentSandboxStatus } from "../src/sandbox/status.ts";
import type { Lineage } from "../src/agent/cli-lineage.ts";
import { registry as registryCommand } from "../src/console/registry.ts";
import type { ConsoleConnection } from "../src/console/client.ts";
import { parseArgs } from "../src/console/format.ts";
import { AuditTag } from "../src/control/audit.ts";
import { ControlStoreTag } from "../src/control/db.ts";
import { Fonts, type FontsShape } from "../src/fonts.ts";
import { layerPlugins, PluginsTag } from "../src/plugins/registries.ts";
import type { RegistryListResult } from "@finisher/contracts";
import { person } from "./support/person.ts";

/** Whether this host confines plugins (7C's `plugin` profile in `READY` and enforced, sp8b Task 16). */
const CONFINED = currentSandboxStatus().plugin.kind === "enforced";

const hooks = testHooks!;
const CONSOLE = { kind: "console", id: "console", human: true, present: true } as const;
/** An owner's paired device (5B): a person, holding the owner's scopes. */
const DEVICE = { kind: "device", id: "01device00000000000000000a", human: true, present: true } as const;
const LOCAL = { kind: "local", id: "local", human: false, present: false } as const;
const AGENT = { kind: "agent", id: "01agent000000000000000000a", human: false, present: false } as const;
const MCP = { kind: "mcp", id: "01mcp00000000000000000000a", human: false, present: false } as const;
type Who = { readonly kind: string; readonly id: string; readonly human: boolean; readonly present: boolean };
const MINUTE = 60_000;

let tmp: string;
let serverData: string;
let control: ControlStore;
let now: number;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-lifecycle-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true });
  control = openControlStore(serverData, { serverId: "sid-1", checkpoint: false });
  now = Date.now();
});

afterEach(async () => {
  await control.close();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

interface Built {
  readonly dir: string;
  readonly keys: string;
  readonly rootSha256: string;
}

let built = 0;
function registry(spec: object): Built {
  const dir = join(tmp, `registry-${++built}`);
  const keys = join(tmp, `keys-${built}`);
  const r = JSON.parse(hooks.buildRegistry(dir, keys, JSON.stringify(spec))) as { rootSha256: string };
  return { dir, keys, rootSha256: r.rootSha256 };
}
const publish = (r: Built, spec: object) => hooks.publishToRegistry(r.dir, r.keys, JSON.stringify(spec));

const code = (id: string, version: string, permissions: object[] = [{ perm: "project:read" }]) => ({ id, version, kind: "code", permissions });
const NET = { perm: "net", origins: ["https://api.example.org"] };
const advisory = (plugin: string, versions: string, action: "warn" | "disable" = "disable") => ({ id: `ADV-${plugin.length}-${versions.length}`, plugin, versions, severity: "high", action, summary: "a test advisory" });

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
async function failure(e: Effect.Effect<unknown, FinError>): Promise<FinError | undefined> {
  const exit = await Effect.runPromiseExit(e);
  return Exit.isSuccess(exit) ? undefined : (Exit.findErrorOption(exit) as { value?: FinError }).value;
}
const codeOf = async (e: Effect.Effect<unknown, FinError>) => (await failure(e))?.code;

function service(options: MakePluginsOptions = {}) {
  const native = Registry.open(serverData);
  const tables = new PluginTables(control);
  const audit = new Audit(control, () => now);
  // Revocations are audited where they are applied, in the plugins service (`advisories.ts`).
  const plugins = makePlugins(serverData, native, tables, () => now, { audit, ...options });
  const h = pluginHandlers({ plugins, audit, guard: (_tag, self) => self });
  const rows = () =>
    (control.db.prepare("SELECT kind, principalKind, outcome, code, details FROM audit WHERE kind LIKE 'plugin.%' OR kind LIKE 'registry.%' ORDER BY id").all() as Array<{ kind: string; principalKind: string; outcome: string; code: string | null; details: string }>).map((r) => ({
      ...r,
      details: JSON.parse(r.details) as Record<string, unknown>,
    }));
  return { native, tables, plugins, life: plugins.lifecycle, audit, h, rows };
}
type Service = ReturnType<typeof service>;

/** A service with registry `team` built from `spec`, added by the owner and refreshed. */
async function setup(spec: object, options: MakePluginsOptions = {}): Promise<Service & { reg: Built }> {
  const reg = registry(spec);
  const s = service(options);
  await run(s.plugins.add({ cfg: { id: "team", path: reg.dir }, root: { kind: "sha256", sha256: reg.rootSha256 } }, CONSOLE));
  await run(s.plugins.refresh("team", CONSOLE));
  return { ...s, reg };
}

const as = (p: Who, scopes: ReadonlyArray<Scope> = []) => ({ headers: {}, guard: { denyBranches: [] }, principal: { ...p, scopes, projects: "*", branches: "*" }, origin: () => undefined });

/** Plans `id` as `by` and installs it as the owner. */
async function install(s: Service, id: string, o: { by?: Who; accept?: object; autoUpdate?: boolean; update?: boolean; version?: string } = {}) {
  const plan = (await run(s.life.plan({ id, ...(o.update === true ? { update: true } : {}), ...(o.version === undefined ? {} : { version: o.version }) }, o.by ?? CONSOLE))).plan;
  return run(s.life.install({ planId: plan.planId, digest: plan.digest, ...(o.accept === undefined ? {} : { accept: o.accept }), ...(o.autoUpdate === undefined ? {} : { autoUpdate: o.autoUpdate }) }, CONSOLE));
}

/** `control.db`'s plugin rows and grants, for "nothing changed" checks. */
const snapshot = () => ({
  plugins: control.db.prepare("SELECT * FROM plugins ORDER BY id").all(),
  grants: control.db.prepare("SELECT pluginId, version, permission FROM plugin_grants ORDER BY rowid").all(),
});
const storeDirs = (id: string) => {
  const [pub, name] = id.slice(1).split("/");
  const d = join(serverData, "plugins", "store", `@${pub}`, name!);
  return existsSync(d) ? readdir(d) : [];
};
const readdir = (d: string) => readdirSync(d).filter((n) => !n.startsWith(".")).sort();

describe("plans", () => {
  test("plan_comes_from_a_verified_registry_target", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/pack@1.1.0"] });
    const { plan } = await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    expect(plan).toMatchObject({ plugin: { id: "@acme/pack", version: "1.1.0", kind: "content" }, source: { kind: "registry", registryId: "team" }, action: "install" });
    expect(plan.targetSha256).toMatch(/^[0-9a-f]{64}$/);
    // An exact version, and one no registry signs.
    expect((await run(s.life.plan({ id: "@acme/pack", version: "1.0.0" }, CONSOLE))).plan.plugin.version).toBe("1.0.0");
    expect(await codeOf(s.life.plan({ id: "@acme/pack", version: "9.9.9" }, CONSOLE))).toBe("PLUGIN_NOT_FOUND");
    expect(await codeOf(s.life.plan({ id: "@acme/none" }, CONSOLE))).toBe("PLUGIN_NOT_FOUND");
    expect(await codeOf(s.life.plan({ id: "@acme/pack", registry: "nope" }, CONSOLE))).toBe("REGISTRY_NOT_FOUND");
    // A target whose bytes were swapped in the folder after it was signed is refused.
    const info = JSON.parse(await s.native.info("@acme/pack")) as Array<{ versions: Array<{ version: string; target: string; sha256: string }> }>;
    const v = info[0]!.versions.find((x) => x.version === "1.0.0")!;
    const [dir, base] = [v.target.slice(0, v.target.lastIndexOf("/")), v.target.slice(v.target.lastIndexOf("/") + 1)];
    const file = join(s.reg.dir, "targets", dir, `${v.sha256}.${base}`);
    const bytes = readFileSync(file);
    bytes[bytes.length - 1] = bytes[bytes.length - 1]! ^ 0xff;
    writeFileSync(file, bytes);
    expect(await codeOf(s.life.plan({ id: "@acme/pack", version: "1.0.0" }, CONSOLE))).toBe("TUF_TARGET_MISMATCH");
  });

  test("plan_names_its_registry_when_several_list_it", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const other = registry({ packages: ["@acme/pack@2.0.0"] });
    await run(s.plugins.add({ cfg: { id: "other", path: other.dir }, root: { kind: "sha256", sha256: other.rootSha256 } }, CONSOLE));
    await run(s.plugins.refresh("other", CONSOLE));
    const e = await failure(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    expect([e?.code, e?.details]).toEqual(["REGISTRY_AMBIGUOUS", { id: "@acme/pack", registries: ["other", "team"] }]);
    expect((await run(s.life.plan({ id: "@acme/pack", registry: "other" }, CONSOLE))).plan.plugin.version).toBe("2.0.0");
    // Installed from one, its updates come from that one.
    const fromTeam = (await run(s.life.plan({ id: "@acme/pack", registry: "team" }, CONSOLE))).plan;
    await run(s.life.install({ planId: fromTeam.planId, digest: fromTeam.digest }, CONSOLE));
    expect(await codeOf(s.life.plan({ id: "@acme/pack", update: true }, CONSOLE))).toBe("PLUGIN_ALREADY_INSTALLED");
  });

  test("plan_maker_recorded_and_enforced", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const before = snapshot();
    for (const maker of [AGENT, LOCAL, MCP]) {
      const { plan } = await run(s.life.plan({ id: "@acme/pack" }, maker));
      expect(s.tables.plan(plan.planId)).toMatchObject({ byKind: maker.kind, byId: maker.id, human: false, base: null, pluginId: "@acme/pack", action: "install" });
      // A person submitting it does not make it a person's plan: refused before any commit.
      const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
      expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["HUMAN_ONLY", "planMaker"]);
      expect(snapshot()).toEqual(before);
      // The row is kept so an approval is refused for what it is; the staged files are gone (M2).
      expect(s.tables.plan(plan.planId)).toMatchObject({ unusable: true });
      expect(await s.native.stagedPlan(plan.planId).then(() => "staged", (e: { code?: string }) => e.code)).toBe("PLAN_EXPIRED");
    }
    expect(readdirSync(join(serverData, "plugins", "staging"))).toEqual([]);
    const mine = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    expect(s.tables.plan(mine.planId)).toMatchObject({ byKind: "console", byId: "console", human: true });
    expect((await run(s.life.install({ planId: mine.planId, digest: mine.digest }, CONSOLE))).plugin).toMatchObject({ id: "@acme/pack", version: "1.0.0", installedBy: "console:console" });
    expect(s.tables.plan(mine.planId)).toBeUndefined();
  });

  test("agent_plan_refused_for_human_submit", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = await run(s.h["plugin.plan"]({ id: "@acme/pack" }, as(AGENT, ["plugin.read"])));
    const e = await failure(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest }, as(CONSOLE)));
    expect(e?.code).toBe("HUMAN_ONLY");
    expect(e?.fix).toMatch(/plan you made/);
    expect(s.tables.installed()).toEqual([]);
    expect(s.rows().filter((r) => r.kind === "plugin.install")).toEqual([{ kind: "plugin.install", principalKind: "console", outcome: "denied", code: "HUMAN_ONLY", details: { code: "HUMAN_ONLY", planId: plan.planId, pluginId: "@acme/pack" } }]);
  });

  test("digest_must_match", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const { plan } = await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    const e = await failure(s.life.install({ planId: plan.planId, digest: "0".repeat(64) }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "digest"]);
    expect(s.tables.installed()).toEqual([]);
    // The plan is still there for its own digest, and is used up by it.
    await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(await codeOf(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE))).toBe("PLAN_EXPIRED");
  });

  test("plan_expires", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const { plan } = await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    const other = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    now += 11 * MINUTE;
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_EXPIRED", "expired"]);
    expect(s.tables.plan(plan.planId)).toBeUndefined();
    expect(existsSync(join(serverData, "plugins", "staging", plan.planId))).toBe(false);
    // The sweep takes the other expired plan's row (its staging expires on fin-registry's clock).
    expect(s.tables.plan(other.planId)).toBeDefined();
    await run(s.life.sweep());
    expect(s.tables.plan(other.planId)).toBeUndefined();
    expect(s.tables.installed()).toEqual([]);
  });

  test("downgrade_needs_named_version_and_human", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/pack@1.1.0"] });
    await install(s, "@acme/pack");
    expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.1.0");
    expect(await codeOf(s.life.plan({ id: "@acme/pack", update: true, version: "1.0.0" }, CONSOLE))).toBe("PLUGIN_DOWNGRADE_REFUSED");
    expect(await codeOf(s.life.plan({ id: "@acme/pack", update: true, allowDowngrade: true }, CONSOLE))).toBe("PLUGIN_DOWNGRADE_REFUSED");
    expect(await codeOf(s.life.plan({ id: "@acme/pack", update: true, allowDowngrade: true, version: "1.0.0" }, LOCAL))).toBe("HUMAN_ONLY");
    // Through the chain: a downgrade needs the owner's scope, which only a person holds.
    expect(requiredScopes("plugin.plan", { id: "@acme/pack", allowDowngrade: true, version: "1.0.0" })).toEqual(["plugin.read", "plugin.install"]);
    expect(checkScopes("plugin.plan", requiredScopes("plugin.plan", { allowDowngrade: true }), LOCAL_P)?.code).toBe("HUMAN_ONLY");
    expect(requiredScopes("plugin.plan", { id: "@acme/pack", version: "1.0.0" })).toEqual(["plugin.read"]);
    const { plan } = await run(s.life.plan({ id: "@acme/pack", update: true, allowDowngrade: true, version: "1.0.0" }, CONSOLE));
    expect([plan.action, plan.from, plan.plugin.version]).toEqual(["downgrade", "1.1.0", "1.0.0"]);
    expect((await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE))).action).toBe("downgrade");
    expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.0.0");
    expect(storeDirs("@acme/pack").map((d) => d.split("-")[0])).toEqual(["1.0.0"]);
  });
});

describe("approval", () => {
  test("commit_rechecks_installed_state", async () => {
    const s = await setup({
      packages: ["@acme/pack@1.0.0", code("@acme/tool", "1.0.0"), code("@acme/tool", "1.1.0"), { id: "@acme/fonts", version: "1.0.0", fonts: ["shared-sans"] }, { id: "@beta/fonts", version: "1.0.0", fonts: ["shared-sans"] }],
    });
    const third = { thirdPartyCode: true };
    // The installed version changed: another plan of the same install went first.
    const a = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    const b = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    await run(s.life.install({ planId: a.planId, digest: a.digest }, CONSOLE));
    let before = snapshot();
    let e = await failure(s.life.install({ planId: b.planId, digest: b.digest }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "installed"]);
    expect(snapshot()).toEqual(before);
    // The grants changed between the update's plan and its approval.
    await install(s, "@acme/tool", { accept: third, version: "1.0.0" });
    const upd = (await run(s.life.plan({ id: "@acme/tool", update: true }, CONSOLE))).plan;
    s.tables.setGrants("@acme/tool", "1.0.0", [JSON.stringify(NET)], "console:console", now);
    before = snapshot();
    e = await failure(s.life.install({ planId: upd.planId, digest: upd.digest, accept: third }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "installed"]);
    expect(snapshot()).toEqual(before);
    expect(storeDirs("@acme/tool").map((d) => d.split("-")[0])).toEqual(["1.0.0"]);
    // A font id was taken by a pack installed since the plan was made.
    const fa = (await run(s.life.plan({ id: "@acme/fonts" }, CONSOLE))).plan;
    const fb = (await run(s.life.plan({ id: "@beta/fonts" }, CONSOLE))).plan;
    await run(s.life.install({ planId: fa.planId, digest: fa.digest }, CONSOLE));
    before = snapshot();
    e = await failure(s.life.install({ planId: fb.planId, digest: fb.digest }, CONSOLE));
    expect([e?.code, e?.details]).toEqual(["PLAN_MISMATCH", { reason: "installed", field: "catalogIds", rule: "catalogIdTaken", entry: "shared-sans" }]);
    expect(snapshot()).toEqual(before);
    expect(storeDirs("@beta/fonts")).toEqual([]);
    // Planned now, it is refused at plan time.
    expect((await failure(s.life.plan({ id: "@beta/fonts" }, CONSOLE)))?.details).toMatchObject({ reason: "catalogIdTaken" });
  });

  test("approval_matrix", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", code("@acme/tool", "1.0.0")] });
    const owner = (p: Who): Principal => ({ ...p, kind: p.kind as Principal["kind"], scopes: p.human ? [...SCOPES] : [...SCOPES].filter((x) => x !== "plugin.install" && x !== "plugin.admin"), projects: "*", branches: "*" });
    const approvers: Who[] = [CONSOLE, DEVICE, LOCAL, AGENT];
    const makers: Who[] = [CONSOLE, AGENT];
    const risks = [
      { id: "@acme/pack", risk: "low", accept: {} },
      { id: "@acme/tool", risk: "high", accept: { thirdPartyCode: true } },
    ] as const;
    const outcomes: string[] = [];
    for (const r of risks) {
      for (const maker of makers) {
        for (const approver of approvers) {
          // Plans a person did not use stay open for ten minutes: the cap is tested on its own.
          control.db.exec("DELETE FROM plugin_plans");
          const { plan } = await run(s.life.plan({ id: r.id }, maker));
          expect(plan.risk).toBe(r.risk);
          // The chain refuses a non-human approver first; the lifecycle refuses it again.
          const chain = checkScopes("plugin.install", requiredScopes("plugin.install", { planId: plan.planId, digest: plan.digest }), owner(approver))?.code;
          const got = await failure(s.life.install({ planId: plan.planId, digest: plan.digest, accept: r.accept }, approver));
          outcomes.push(`${r.risk} ${maker.kind}→${approver.kind}: ${chain ?? "pass"}/${got?.code ?? "ok"}`);
          if (got === undefined) await run(s.life.remove(r.id, false));
        }
      }
    }
    expect(outcomes).toEqual(
      ["low", "high"].flatMap((risk) => [
        `${risk} console→console: pass/ok`,
        `${risk} console→device: pass/ok`,
        `${risk} console→local: HUMAN_ONLY/HUMAN_ONLY`,
        `${risk} console→agent: HUMAN_ONLY/HUMAN_ONLY`,
        `${risk} agent→console: pass/HUMAN_ONLY`,
        `${risk} agent→device: pass/HUMAN_ONLY`,
        `${risk} agent→local: HUMAN_ONLY/HUMAN_ONLY`,
        `${risk} agent→agent: HUMAN_ONLY/HUMAN_ONLY`,
      ]),
    );
  });

  test("fin_install_is_human_only_for_local_and_agent", async () => {
    const tags = ["plugin.install", "plugin.remove", "plugin.enable", "plugin.disable"] as const;
    for (const tag of tags) {
      for (const p of [LOCAL_P, { ...NOT_A_PERSON, kind: "agent" as const, id: AGENT.id, scopes: [...SCOPES] }, { ...NOT_A_PERSON, kind: "mcp" as const, id: MCP.id, scopes: [...SCOPES] }]) {
        const seen: string[] = [];
        const audited: AuditInput[] = [];
        const connections = new Connections("socket", () => "/sd/run/fin.sock");
        connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
        connections.get(1)!.principal = p;
        const audit = { append: (e: AuditInput) => audited.push(e) } as unknown as Audit;
        const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
        const chained = withChain({ [tag]: () => Effect.sync(() => (seen.push(tag), {})) }, { connections, projects, audit }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
        expect(await codeOf(chained[tag]!(SAMPLE_PAYLOADS[tag], { client: { id: 1 }, headers: {} })), `${tag} × ${p.kind}`).toBe("HUMAN_ONLY");
        expect(seen).toEqual([]);
      }
    }
    // The console's credential passes the scopes of each.
    for (const tag of tags) expect(checkScopes(tag, requiredScopes(tag, SAMPLE_PAYLOADS[tag]), CONSOLE_P)).toBeUndefined();
  });

  test("third_party_code_needs_acceptance", async () => {
    const s = await setup({ packages: [code("@acme/tool", "1.0.0")] });
    const plan = await run(s.h["plugin.plan"]({ id: "@acme/tool" }, as(CONSOLE)));
    expect(plan.risk).toBe("high");
    expect(plan.warnings?.[0]).toEqual({ code: "thirdPartyCode", details: { confined: CONFINED } });
    for (const accept of [undefined, {}, { copyleft: true }, { thirdPartyCode: false }]) {
      const e = await failure(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, ...(accept === undefined ? {} : { accept }) }, as(CONSOLE)));
      expect(e?.code).toBe("THIRD_PARTY_CODE_NOT_ACCEPTED");
      expect(s.tables.installed()).toEqual([]);
    }
    const done = await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, as(CONSOLE)));
    expect(done).toMatchObject({ action: "install", plugin: { id: "@acme/tool", kind: "code" } });
    const installs = s.rows().filter((r) => r.kind === "plugin.install");
    expect(installs.map((r) => [r.outcome, r.code])).toEqual([...Array(4).fill(["denied", "THIRD_PARTY_CODE_NOT_ACCEPTED"]), ["ok", null]]);
    expect(installs.at(-1)?.details).toEqual({ pluginId: "@acme/tool", version: "1.0.0", registryId: "team", permissionsAdded: 1, risk: "high", thirdPartyCode: { accepted: true, confined: CONFINED } });
    expect(s.rows().find((r) => r.kind === "plugin.grant")?.details).toEqual({ pluginId: "@acme/tool", version: "1.0.0", registryId: "team", permissionsAdded: 1 });
  });

  test("code_plugin_installs_disabled", async () => {
    const s = await setup({ packages: [code("@acme/tool", "1.0.0"), "@acme/pack@1.0.0"] });
    const tool = await install(s, "@acme/tool", { accept: { thirdPartyCode: true }, autoUpdate: true });
    expect(tool.plugin).toMatchObject({ kind: "code", enabled: false, state: "disabled", autoUpdate: false });
    expect(s.tables.grants("@acme/tool")).toEqual(['{"perm":"project:read"}']);
    // A content pack is active at install.
    expect((await install(s, "@acme/pack")).plugin).toMatchObject({ kind: "content", enabled: true, state: "active" });
  });

  test("enable_code_plugin_is_runtime_unavailable", async () => {
    const s = await setup({ packages: [code("@acme/tool", "1.0.0"), "@acme/pack@1.0.0"] });
    await install(s, "@acme/tool", { accept: { thirdPartyCode: true } });
    await install(s, "@acme/pack");
    const e = await failure(s.h["plugin.enable"]({ id: "@acme/tool" }, as(CONSOLE)));
    expect(e?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    expect(JSON.stringify(e)).not.toContain("SANDBOX");
    expect(s.tables.installedOne("@acme/tool")).toMatchObject({ enabled: false, state: "disabled" });
    // Content packs turn off and on; an unknown id is not installed.
    expect((await run(s.h["plugin.disable"]({ id: "@acme/pack" }, as(CONSOLE)))).plugin).toMatchObject({ enabled: false, state: "disabled" });
    expect((await run(s.h["plugin.enable"]({ id: "@acme/pack" }, as(CONSOLE)))).plugin).toMatchObject({ enabled: true, state: "active" });
    expect(await codeOf(s.h["plugin.enable"]({ id: "@acme/none" }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
    expect(s.rows().filter((r) => r.kind === "plugin.enable" || r.kind === "plugin.disable").map((r) => [r.kind, r.outcome, r.code])).toEqual([
      ["plugin.enable", "failed", "PLUGIN_RUNTIME_UNAVAILABLE"],
      ["plugin.disable", "ok", null],
      ["plugin.enable", "ok", null],
      ["plugin.enable", "failed", "PLUGIN_NOT_INSTALLED"],
    ]);
  });

  test("enable_content_pack_validates_its_required_features", async () => {
    // A pack an older or other build installed, whose stored manifest requires an id this host
    // does not serve (`call:media.frames` is reserved, not served), re-enables nowhere: not even on a
    // server without a code-plugin host.
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.h["plugin.disable"]({ id: "@acme/pack" }, as(CONSOLE)));
    const [dir] = storeDirs("@acme/pack");
    const file = join(serverData, "plugins", "store", "@acme", "pack", dir!, "finisher-plugin.json");
    const manifest = JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>;
    // The store is read-only as installed.
    chmodSync(file, 0o644);
    writeFileSync(file, JSON.stringify({ ...manifest, requires: ["kind:captionStyles", "call:media.frames"] }));
    const e = await failure(s.h["plugin.enable"]({ id: "@acme/pack" }, as(CONSOLE)));
    expect(e?.code).toBe("PLUGIN_HOST_API");
    expect(e?.details).toMatchObject({ missing: ["call:media.frames"], plugin: "@acme/pack" });
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false, state: "disabled" });
    // A manifest this host cannot read (a newer `manifestVersion`) is refused too.
    writeFileSync(file, JSON.stringify({ ...manifest, manifestVersion: 2 }));
    expect(await failure(s.h["plugin.enable"]({ id: "@acme/pack" }, as(CONSOLE)))).toMatchObject({ code: "PLUGIN_MANIFEST_INVALID" });
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false, state: "disabled" });
    expect(s.rows().filter((r) => r.kind === "plugin.enable").map((r) => [r.kind, r.outcome, r.code])).toEqual([
      ["plugin.enable", "failed", "PLUGIN_HOST_API"],
      ["plugin.enable", "failed", "PLUGIN_MANIFEST_INVALID"],
    ]);
    // The same manifest without the unserved id enables.
    writeFileSync(file, JSON.stringify({ ...manifest, requires: ["kind:captionStyles"] }));
    expect((await run(s.h["plugin.enable"]({ id: "@acme/pack" }, as(CONSOLE)))).plugin).toMatchObject({ enabled: true, state: "active" });
  });

  test("any_validation_problem_refuses_an_enable_what_the_host_lacks_named_first", () => {
    const report = (code: string, reason?: string) => ({ ok: false, errors: [{ code, message: code, details: reason === undefined ? {} : { reason } }] }) as unknown as ValidationReport;
    // A newer key or `manifestVersion`, a bad `requires` id, an unreadable manifest, a damaged
    // contribution file: every problem refuses, for content packs and code plugins alike.
    for (const reason of ["schema", "manifestVersion", "featureId", "duplicateFeature", "utf8", "missing", "captionStyle", "fileMissing", "duplicateTemplate"]) {
      expect(refusalOf(report("PLUGIN_MANIFEST_INVALID", reason))?.code).toBe("PLUGIN_MANIFEST_INVALID");
    }
    expect(refusalOf(report("MANIFEST_TOO_LARGE"))?.code).toBe("MANIFEST_TOO_LARGE");
    // What this host lacks is the error named, whatever else is wrong.
    const both = { ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: "x", details: { reason: "captionStyle" } }, { code: "PLUGIN_HOST_API", message: "y", details: { missing: ["call:job.submit"] } }] } as unknown as ValidationReport;
    expect(refusalOf(both)?.code).toBe("PLUGIN_HOST_API");
    expect(refusalOf({ ok: true } as ValidationReport)).toBeUndefined();
  });

  test("approve_checks_the_placed_manifest_against_this_host", async () => {
    // #300: a plan made on another build (one that served what the pack requires) and approved
    // here: the commit checks the placed manifest against this host and installs nothing.
    let refuse = false;
    const manifestCheck: ManifestCheck = (row) => (refuse ? Effect.fail(finError("PLUGIN_HOST_API", "this host lacks call:job.submit", { wanted: "^1.0.0", host: "1.0.0", missing: ["call:job.submit"], plugin: row.id })) : Effect.void);
    const s = await setup({ packages: ["@acme/pack@1.0.0"] }, { manifestCheck });
    const before = snapshot();
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    refuse = true;
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(e).toMatchObject({ code: "PLUGIN_HOST_API", details: { missing: ["call:job.submit"] } });
    expect(snapshot()).toEqual(before);
    expect(storeDirs("@acme/pack")).toEqual([]);
    // The plan is spent: approving it again is not found.
    expect(await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE))).toMatchObject({ code: "PLAN_EXPIRED", details: { reason: "missing" } });
  });

  test("rollback_removes_only_tree_it_created", async () => {
    // 8H Task 8: a commit that finds the same tree already in the store (a tree kept with no row,
    // as one kept for a pin) reuses it; a refused install rolls back only what it created.
    let refuse = false;
    const manifestCheck: ManifestCheck = (row) => (refuse ? Effect.fail(finError("PLUGIN_HOST_API", "this host lacks call:job.submit", { wanted: "^1.0.0", host: "1.0.0", missing: ["call:job.submit"], plugin: row.id })) : Effect.void);
    const s = await setup({ packages: ["@acme/pack@1.0.0"] }, { manifestCheck });
    const first = (await install(s, "@acme/pack")).plugin;
    const kept = s.tables.installedFull("@acme/pack")!;
    s.tables.store.tx(() => s.tables.deletePlugin("@acme/pack"));
    refuse = true;
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    expect(await codeOf(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE))).toBe("PLUGIN_HOST_API");
    expect(storeDirs("@acme/pack")).toEqual([kept.dir.split("/").pop()]);
    expect(existsSync(join(serverData, "plugins", kept.dir, "finisher-plugin.json"))).toBe(true);
    expect(first.version).toBe("1.0.0");
    // A tree the refused commit created is removed.
    rmSync(join(serverData, "plugins", "store"), { recursive: true, force: true });
    const again = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    expect(await codeOf(s.life.install({ planId: again.planId, digest: again.digest }, CONSOLE))).toBe("PLUGIN_HOST_API");
    expect(storeDirs("@acme/pack")).toEqual([]);
  });

  test("remove_retires_the_row_before_the_tree", async () => {
    // Review blocker 4: the row goes first; a store removal that then fails leaves an orphan
    // folder (the next start's reconcile removes it), never a row without its tree.
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const dir = s.tables.installedFull("@acme/pack")!.dir;
    const failing = new Proxy(s.native, {
      get(target, key) {
        if (key === "removeTree") return () => Promise.reject(finError("IO_ERROR", "the disk refused", { op: "rename" }));
        const v = Reflect.get(target, key) as unknown;
        return typeof v === "function" ? (v as (...a: unknown[]) => unknown).bind(target) : v;
      },
    });
    const broken = makePlugins(serverData, failing, s.tables, () => now, { audit: s.audit });
    expect(await codeOf(broken.lifecycle.remove("@acme/pack", false))).toBe("IO_ERROR");
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
    expect(existsSync(join(serverData, "plugins", dir))).toBe(true);
    await run(s.plugins.reconcileStore());
    expect(existsSync(join(serverData, "plugins", dir))).toBe(false);
  });

  // Root reads and writes through any mode, and on Windows chmod cannot take a folder's access
  // away: these refusals cannot be made there, so the tests skip.
  const cannotRevoke = process.platform === "win32" || process.getuid?.() === 0;

  test.skipIf(cannotRevoke)("remove_with_purge_can_be_retried", async () => {
    // Re-review blocker 1: the row goes first, so a removal whose store rename fails returns an
    // error with the row already gone; the retry finishes it (the leftover folder and the data
    // go) and succeeds; with nothing left, it is `PLUGIN_NOT_INSTALLED` again.
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const dir = join(serverData, "plugins", s.tables.installedFull("@acme/pack")!.dir);
    const data = join(serverData, "plugins", "pdata", "@acme", "pack", "_", "owner");
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, "state.json"), "{}");
    const parent = join(dir, "..");
    chmodSync(parent, 0o555);
    const blocked = await codeOf(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)));
    chmodSync(parent, 0o755);
    expect(blocked).toBe("IO_ERROR");
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
    expect(existsSync(dir)).toBe(true);
    expect(existsSync(data)).toBe(true);
    expect(await run(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toEqual({ removed: true });
    expect(existsSync(dir)).toBe(false);
    expect(existsSync(join(serverData, "plugins", "pdata", "@acme", "pack"))).toBe(false);
    expect(await codeOf(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
    // Data alone is purged on request too; without a purge it stays and nothing is installed.
    mkdirSync(data, { recursive: true });
    expect(await codeOf(s.h["plugin.remove"]({ id: "@acme/pack" }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
    expect(existsSync(data)).toBe(true);
    expect(await run(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toEqual({ removed: true });
    expect(existsSync(data)).toBe(false);
  });

  test.skipIf(cannotRevoke)("remove_with_purge_keeps_data_it_cannot_see", async () => {
    // Re-review 2, blocker 1: data whose publisher folder cannot be searched is not "gone": the
    // purge and the retry's probe fail with `IO_ERROR`, the data stays, and a retry once it can
    // be read purges it.
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const dir = join(serverData, "plugins", s.tables.installedFull("@acme/pack")!.dir);
    const publisher = join(serverData, "plugins", "pdata", "@acme");
    const data = join(publisher, "pack", "_", "owner");
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, "state.json"), "{}");
    const parent = join(dir, "..");
    chmodSync(parent, 0o555);
    expect(await codeOf(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toBe("IO_ERROR");
    chmodSync(parent, 0o755);
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
    chmodSync(publisher, 0o000);
    const blocked = await codeOf(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)));
    chmodSync(publisher, 0o755);
    expect(blocked).toBe("IO_ERROR");
    expect(existsSync(join(data, "state.json"))).toBe(true);
    expect(await run(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toEqual({ removed: true });
    expect(existsSync(dir)).toBe(false);
    expect(existsSync(join(publisher, "pack"))).toBe(false);
    expect(await codeOf(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
  });

  test("remove_deletes_the_store_directory_and_refuses_bundled", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const data = join(serverData, "plugins", "data", "@acme", "pack");
    mkdirSync(data, { recursive: true });
    expect(storeDirs("@acme/pack")).toHaveLength(1);
    expect(await run(s.h["plugin.remove"]({ id: "@acme/pack" }, as(CONSOLE)))).toEqual({ removed: true });
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
    expect(s.tables.grants("@acme/pack")).toEqual([]);
    expect(storeDirs("@acme/pack")).toEqual([]);
    expect(existsSync(data)).toBe(true);
    await install(s, "@acme/pack");
    await run(s.h["plugin.remove"]({ id: "@acme/pack", purgeData: true }, as(CONSOLE)));
    expect(existsSync(data)).toBe(false);
    expect(await codeOf(s.h["plugin.remove"]({ id: "@acme/pack" }, as(CONSOLE)))).toBe("PLUGIN_NOT_INSTALLED");
    s.tables.addPlugin({ id: "@finisher/captions-basic", version: "1.0.0", source: "bundled", treeHash: "h", dir: "store/x", kind: "content", installedBy: "system:bundled", installedAt: now });
    expect(await codeOf(s.h["plugin.remove"]({ id: "@finisher/captions-basic" }, as(CONSOLE)))).toBe("PLUGIN_BUNDLED");
    expect(await codeOf(s.life.plan({ id: "@finisher/captions-basic", update: true }, CONSOLE))).toBe("PLUGIN_BUNDLED");
  });
});

// Arch D53, #242: the planner's person checks ask whether a person is present, as the chain's
// human-only rule does (`personPresent`): the owner's console key proved from a known agent
// session's process, or from a peer that cannot be cleared, is not a person present.
describe("a person present", () => {
  /** pid 400 descends from session S1's CLI; 600's process cannot be cleared; 500 is a person's. */
  const ORIGINS = [
    ["agentSession", 400, { session: "S1" }],
    ["unclearedPeer", 600, { unverified: "peerGone" }],
  ] as const;
  const LINEAGE: Lineage = {
    match: (p) => (p === 600 ? { unverified: "peerGone" } : p === 400 ? { session: "S1", pid: 200, start: "t:20" } : undefined),
    lives: (m) => m.session === "S1",
  };
  function chainedAt(s: Service, pid: number, lineage: Lineage = LINEAGE) {
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    Object.assign(connections.get(1)!, { principal: { ...CONSOLE_P, scopes: [...SCOPES] }, peer: { pid }, peerStart: `${pid}0` });
    connections.useLineage(lineage);
    const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
    const h = withChain(s.h, { connections, projects, audit: s.audit }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<InstallPlan, FinError>>;
    return (tag: string, payload: unknown) => h[tag]!(payload, { client: { id: 1 }, headers: {} });
  }
  /** `finisherd registry refresh` (the console command) over a chained connection from `pid`. */
  async function consoleRefresh(s: Service, pid: number): Promise<{ code: number; out: string[] }> {
    const call = chainedAt(s, pid);
    const out: string[] = [];
    const connection = {
      call: async (tag: string, payload: unknown) => {
        const exit = await Effect.runPromiseExit(call(tag, payload) as Effect.Effect<unknown, FinError>);
        return Exit.isSuccess(exit) ? { ok: true as const, value: exit.value } : { ok: false as const, error: (Exit.findErrorOption(exit) as { value: FinError }).value };
      },
      stream: () => { throw new Error("no streams here"); },
      close: async () => {},
    };
    const code = await registryCommand({
      args: parseArgs(["refresh"]),
      serverData,
      prompt: person(),
      output: { out: (t) => void out.push(t), err: (t) => void out.push(t) },
      connect: async () => connection as unknown as ConsoleConnection,
    });
    return { code, out };
  }

  test("a plan stored before a start is discarded at start: an older build's maker rule stored it", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    // What an older build stored for a console principal in an agent's process: `human = 1`, usable.
    const old = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    expect(s.tables.plan(old.planId)).toMatchObject({ human: true, unusable: false });
    expect(existsSync(join(serverData, "plugins", "staging", old.planId))).toBe(true);
    // The server starts again (`layerPlugins`): the plan, unexpired, is gone with its staged files.
    const fonts = { setExtraCatalogs: () => Effect.succeed([]) } as unknown as FontsShape;
    const bundledRoot = join(tmp, "no-bundled");
    mkdirSync(bundledRoot);
    const started = await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const p = yield* PluginsTag;
          return p.lifecycle;
        }).pipe(Effect.provide(layerPlugins(serverData, { clock: () => now, bundledRoot }).pipe(Layer.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(AuditTag, s.audit), Layer.succeed(Fonts, fonts)))))),
      ),
    );
    expect(s.tables.plan(old.planId)).toBeUndefined();
    expect(existsSync(join(serverData, "plugins", "staging", old.planId))).toBe(false);
    const e = await failure(started.install({ planId: old.planId, digest: old.digest }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_EXPIRED", "missing"]);
    // A person's plan made after the start applies; the periodic sweep keeps it while it lives.
    const s2 = service();
    const mine = (await run(s2.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    await run(s2.life.sweep());
    expect((await run(s2.life.install({ planId: mine.planId, digest: mine.digest }, CONSOLE))).plugin).toMatchObject({ id: "@acme/pack" });
  });

  test("a start sweep the database refuses does not block start; the plans it left are refused at approval (#580)", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const old = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    // The clock steps back across the restart: the refusal does not read it.
    now -= MINUTE;
    const fonts = { setExtraCatalogs: () => Effect.succeed([]) } as unknown as FontsShape;
    const bundledRoot = join(tmp, "no-bundled");
    mkdirSync(bundledRoot);
    const refuse = vi.spyOn(PluginTables.prototype, "deleteAllPlans").mockImplementation(() => {
      throw new Error("SQLITE_BUSY: database is locked");
    });
    try {
      const started = await Effect.runPromise(
        Effect.scoped(
          Effect.gen(function* () {
            const p = yield* PluginsTag;
            return p.lifecycle;
          }).pipe(Effect.provide(layerPlugins(serverData, { clock: () => now, bundledRoot }).pipe(Layer.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(AuditTag, s.audit), Layer.succeed(Fonts, fonts)))))),
        ),
      );
      expect(refuse).toHaveBeenCalled();
      // The row stays (the delete failed), but no approval uses it; the refusal frees its slot.
      expect(s.tables.plan(old.planId)).toBeDefined();
      const e = await failure(started.install({ planId: old.planId, digest: old.digest }, CONSOLE));
      expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_EXPIRED", "beforeStart"]);
      expect(s.tables.plan(old.planId)).toBeUndefined();
      // A person's plan made after the start applies.
      const mine = (await run(started.plan({ id: "@acme/pack" }, CONSOLE))).plan;
      expect((await run(started.install({ planId: mine.planId, digest: mine.digest }, CONSOLE))).plugin).toMatchObject({ id: "@acme/pack" });
    } finally {
      refuse.mockRestore();
    }
  });

  test("registry reads and the error scrubber never ask where the peer comes from", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    let asked = 0;
    const throwing: Lineage = {
      match: () => {
        asked++;
        throw new Error("lineage asked");
      },
      lives: () => true,
    };
    const call = chainedAt(s, 500, throwing);
    const list = (await run(call("registry.list", {}))) as unknown as RegistryListResult;
    expect(list.registries.map((r) => r.id)).toEqual(["team"]);
    // An unrelated plugin RPC that fails is scrubbed (or not) on `human`, without a lineage lookup.
    expect(await codeOf(call("registry.status", { id: "nope" }))).toBe("REGISTRY_NOT_FOUND");
    expect(await codeOf(call("plugin.info", { id: "@acme/none" }))).toBeDefined();
    expect(asked).toBe(0);
  });

  test("finisherd registry refresh auto-updates an opted-in pack only for a person present", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    publish(s.reg, { packages: ["@acme/pack@1.1.0"] });
    // A console whose peer cannot be cleared, or a known agent session's process, refreshes,
    // but updates nothing by itself (#580).
    for (const pid of [600, 400]) {
      const refreshed = await consoleRefresh(s, pid);
      expect(refreshed.code, String(pid)).toBe(0);
      expect(refreshed.out, String(pid)).toEqual(["team: refreshed, 1 plugins"]);
      expect(s.tables.installedOne("@acme/pack")?.version, String(pid)).toBe("1.0.0");
    }
    // A console cleared as a person's own process does.
    const cleared = await consoleRefresh(s, 500);
    expect(cleared.out).toContain("Updated @acme/pack 1.0.0 → 1.1.0 automatically (it widens nothing).");
    expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.1.0");
  });

  test("a console principal cannot plan a downgrade", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/pack@1.1.0"] });
    await install(s, "@acme/pack");
    const req = { id: "@acme/pack", update: true, allowDowngrade: true, version: "1.0.0" };
    for (const [name, pid, origin] of ORIGINS) {
      // The chain refuses the escalated scope first; the planner refuses it again.
      expect((await failure(chainedAt(s, pid)("plugin.plan", req)))?.details, name).toMatchObject({ reason: "agentProcess" });
      // What the chain hands the handler: the principal and its connection's origin.
      const handed = { ...as(CONSOLE, [...SCOPES]), origin: () => origin };
      const e = await failure(s.h["plugin.plan"](req, handed));
      expect([e?.code, (e?.details as { reason?: string }).reason], name).toEqual(["HUMAN_ONLY", "downgrade"]);
      expect(await codeOf(s.life.plan(req, { ...CONSOLE, present: false })), name).toBe("HUMAN_ONLY");
    }
    expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.1.0");
  });

  /**
   * Defence in depth (#580): through the chain, `plugin.install` from an agent's process is
   * refused by the human-only rule before the lifecycle runs, so its own `approver` check is
   * reached only by a caller that skips the chain; it is tested here directly for that reason.
   */
  test("an approval from an agent's process: the chain refuses it, and the lifecycle again", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    for (const [name, pid] of ORIGINS) {
      expect((await failure(chainedAt(s, pid)("plugin.install", { planId: plan.planId, digest: plan.digest })))?.details, name).toMatchObject({ reason: "agentProcess" });
    }
    // What either origin is to the lifecycle: a person's principal not present.
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, { ...CONSOLE, present: false }));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["HUMAN_ONLY", "approver"]);
    expect(s.tables.installed()).toEqual([]);
    expect(s.tables.plan(plan.planId)).toMatchObject({ human: true, unusable: false });
  });

  test("a plan it makes is not a person's plan and apply refuses it", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    for (const [name, pid] of ORIGINS) {
      const plan = await run(chainedAt(s, pid)("plugin.plan", { id: "@acme/pack" }));
      expect(s.tables.plan(plan.planId), name).toMatchObject({ byKind: "console", human: false, unusable: true });
      const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
      expect([e?.code, (e?.details as { reason?: string }).reason], name).toEqual(["HUMAN_ONLY", "planMaker"]);
      expect(s.tables.installed(), name).toEqual([]);
    }
    // From a person's own process, it is a person's plan.
    const mine = await run(chainedAt(s, 500)("plugin.plan", { id: "@acme/pack" }));
    expect(s.tables.plan(mine.planId)).toMatchObject({ human: true, unusable: false });
    expect((await run(s.life.install({ planId: mine.planId, digest: mine.digest }, CONSOLE))).plugin).toMatchObject({ id: "@acme/pack" });
  });
});

describe("updates", () => {
  test("widening_update_needs_approval", async () => {
    const s = await setup({ packages: [code("@acme/tool", "1.0.0")] });
    await install(s, "@acme/tool", { accept: { thirdPartyCode: true } });
    publish(s.reg, { packages: [code("@acme/tool", "1.1.0", [{ perm: "project:read" }, NET])] });
    // A person's refresh installs nothing that widens; the old version keeps running.
    const refreshed = await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    expect(refreshed.applied).toMatchObject({ revocations: [], updates: [] });
    // It waits for a person, with the diff (owner decision 2026-11-30, #877).
    expect(refreshed.applied.pending).toEqual([
      { id: "@acme/tool", from: "1.0.0", version: "1.1.0", registryId: "team", added: [NET], widened: [], riskUp: true, foundAt: expect.any(Number) },
    ]);
    expect(s.tables.installedOne("@acme/tool")?.version).toBe("1.0.0");
    const plan = await run(s.h["plugin.plan"]({ id: "@acme/tool", update: true }, as(CONSOLE)));
    expect([plan.action, plan.from]).toEqual(["update", "1.0.0"]);
    expect(plan.diff.added).toEqual([NET]);
    await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, as(CONSOLE)));
    expect(s.tables.installedOne("@acme/tool")?.version).toBe("1.1.0");
    expect(s.tables.grants("@acme/tool").sort()).toEqual(['{"origins":["https://api.example.org"],"perm":"net"}', '{"perm":"project:read"}']);
    expect(storeDirs("@acme/tool").map((d) => d.split("-")[0])).toEqual(["1.1.0"]);
    const update = s.rows().find((r) => r.kind === "plugin.update");
    expect(update?.details).toMatchObject({ pluginId: "@acme/tool", version: "1.1.0", permissionsAdded: 1, thirdPartyCode: { accepted: true, confined: CONFINED } });
  });

  test("third_party_code_update_needs_acceptance_again", async () => {
    const s = await setup({ packages: [code("@acme/tool", "1.0.0")] });
    await install(s, "@acme/tool", { accept: { thirdPartyCode: true } });
    publish(s.reg, { packages: [code("@acme/tool", "1.0.1")] });
    await run(s.plugins.refresh("team", CONSOLE));
    const { plan } = await run(s.life.plan({ id: "@acme/tool", update: true }, CONSOLE));
    expect(plan.diff).toEqual({ added: [], widened: [], removed: [], riskUp: false });
    expect(await codeOf(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE))).toBe("THIRD_PARTY_CODE_NOT_ACCEPTED");
    expect(s.tables.installedOne("@acme/tool")?.version).toBe("1.0.0");
    await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(s.tables.installedOne("@acme/tool")?.version).toBe("1.0.1");
  });

  test("content_autoupdate_only_when_nothing_widens", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/manual@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    await install(s, "@acme/manual");
    publish(s.reg, { packages: ["@acme/pack@1.1.0", "@acme/manual@1.1.0"] });
    const first = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(first.applied.updates).toEqual([{ id: "@acme/pack", from: "1.0.0", to: "1.1.0" }]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ version: "1.1.0", autoUpdate: true, enabled: true, state: "active" });
    // Automatic updates are off by default.
    expect(s.tables.installedOne("@acme/manual")?.version).toBe("1.0.0");
    expect(s.rows().filter((r) => r.kind === "plugin.update").map((r) => [r.principalKind, r.details])).toEqual([["console", { pluginId: "@acme/pack", version: "1.1.0", registryId: "team", permissionsAdded: 0, risk: "low", auto: true }]]);
    // 1.2 turns into code with network access: that widens, so it waits for a person.
    publish(s.reg, { packages: [code("@acme/pack", "1.2.0", [NET])] });
    const second = await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    expect(second.applied.updates).toEqual([]);
    expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.1.0");
    // Nothing of the declined plan is left behind.
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM plugin_plans").get()).toEqual({ n: 0 });
  });

  test("agent_facing_kind_never_autoupdates", async () => {
    const s = await setup({ packages: ["@acme/prompts@1.0.0", "@acme/pack@1.0.0"] }, { testAgentFacing: (id) => id === "@acme/prompts" });
    await install(s, "@acme/prompts", { autoUpdate: true });
    await install(s, "@acme/pack", { autoUpdate: true });
    publish(s.reg, { packages: ["@acme/prompts@1.1.0", "@acme/pack@1.1.0"] });
    const r = await run(s.plugins.refresh("team", CONSOLE));
    expect(r.applied.updates.map((u) => u.id)).toEqual(["@acme/pack"]);
    expect(s.tables.installedOne("@acme/prompts")?.version).toBe("1.0.0");
    // A person may still update it, from a plan that says it is agent-facing.
    const { plan } = await run(s.life.plan({ id: "@acme/prompts", update: true }, CONSOLE));
    expect(plan.agentFacing).toBe(true);
    await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(s.tables.installedOne("@acme/prompts")?.version).toBe("1.1.0");
  });

  test("agent_refresh_installs_nothing", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/bad@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    await install(s, "@acme/bad", { autoUpdate: true });
    const trusted = (await run(s.plugins.status("team"))).trusted;
    publish(s.reg, { packages: ["@acme/pack@1.1.0"], advisories: [advisory("@acme/bad", "<1.1.0")] });
    for (const by of [AGENT, LOCAL]) {
      const r = await run(s.h["registry.refresh"]({ id: "team" }, as(by, ["plugin.read"])));
      expect(r.byHuman).toBe(false);
      expect(r.applied.updates).toEqual([]);
    }
    // The metadata moved and the advisory applied; the update waits for a person.
    expect((await run(s.plugins.status("team"))).trusted.snapshotVersion).toBeGreaterThan(trusted.snapshotVersion!);
    expect(s.tables.installedOne("@acme/bad")).toMatchObject({ state: "revoked", enabled: false });
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ version: "1.0.0", state: "active" });
    expect(s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => [r.principalKind, r.code, r.details])).toEqual([["agent", "PLUGIN_REVOKED", { pluginId: "@acme/bad", version: "1.0.0", registryId: "team", code: "PLUGIN_REVOKED" }]]);
    // A person's refresh installs it.
    expect((await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)))).applied.updates).toEqual([{ id: "@acme/pack", from: "1.0.0", to: "1.1.0" }]);
  });

  test("advisory_disable_on_refresh", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/other@1.0.0"] });
    await install(s, "@acme/pack");
    await install(s, "@acme/other");
    publish(s.reg, { advisories: [advisory("@acme/pack", "<1.1.0"), advisory("@acme/other", ">=1.0.0", "warn")] });
    const r = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(r.applied.revocations).toEqual([{ id: "@acme/pack", version: "1.0.0", advisory: "ADV-10-6" }]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
    // A `warn` advisory changes nothing.
    expect(s.tables.installedOne("@acme/other")).toMatchObject({ state: "active", enabled: true });
    expect(await codeOf(s.life.enable("@acme/pack"))).toBe("PLUGIN_REVOKED");
    expect((await run(s.life.disable("@acme/pack"))).state).toBe("revoked");
    // A fixed version is installable again and active.
    publish(s.reg, { packages: ["@acme/pack@1.1.0"] });
    const { plan } = await run(s.life.plan({ id: "@acme/pack", update: true }, CONSOLE));
    await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ version: "1.1.0", state: "active", enabled: true });
    // A plan's own refresh applies advisories too (audited by the plan's caller).
    publish(s.reg, { advisories: [advisory("@acme/other", ">=1.0.0")] });
    await run(s.h["plugin.plan"]({ id: "@acme/pack", version: "1.0.0", update: true, allowDowngrade: true }, as(CONSOLE)));
    expect(s.tables.installedOne("@acme/other")?.state).toBe("revoked");
    expect(s.rows().filter((x) => x.kind === "plugin.revoke").map((x) => x.details.pluginId)).toEqual(["@acme/pack", "@acme/other"]);
  });

  test("refresh_failure_keeps_installed_plugins_running", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    const before = snapshot();
    const other = registry({ packages: ["@acme/pack@9.0.0"] });
    writeFileSync(join(s.reg.dir, "metadata", "timestamp.json"), readFileSync(join(other.dir, "metadata", "timestamp.json")));
    expect(await codeOf(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)))).toMatch(/^(TUF_|REGISTRY_)/);
    const all = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(all.results[0]?.kind).toBe("failed");
    expect(all.applied).toEqual({ revocations: [], updates: [], pending: [] });
    expect(snapshot()).toEqual(before);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: true, state: "active" });
    // A plan from it fails with the refresh's error.
    expect(await codeOf(s.life.plan({ id: "@acme/pack", update: true }, CONSOLE))).toMatch(/^(TUF_|REGISTRY_)/);
  });
});

describe("audit and suggestions", () => {
  test("audit_details_allow_list", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0", code("@acme/tool", "1.0.0", [NET])] });
    await run(s.h["plugin.install"]({ ...(await run(s.h["plugin.plan"]({ id: "@acme/pack" }, as(CONSOLE)))), accept: {} }, as(CONSOLE)).pipe(Effect.ignore));
    const plan = await run(s.h["plugin.plan"]({ id: "@acme/tool" }, as(CONSOLE)));
    await Effect.runPromiseExit(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest }, as(CONSOLE)));
    await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, as(CONSOLE)));
    await Effect.runPromiseExit(s.h["plugin.enable"]({ id: "@acme/tool" }, as(CONSOLE)));
    publish(s.reg, { advisories: [advisory("@acme/tool", "*")] });
    await run(s.h["registry.refresh"]({ id: "team" }, as(LOCAL)));
    await run(s.h["plugin.remove"]({ id: "@acme/tool", purgeData: true }, as(CONSOLE)));
    const rows = s.rows();
    expect(new Set(rows.map((r) => r.kind))).toEqual(new Set(["plugin.install", "plugin.grant", "plugin.enable", "plugin.revoke", "plugin.remove"]));
    const allowed = new Set(["pluginId", "version", "registryId", "rootSha256", "permissionsAdded", "risk", "code", "thirdPartyCode", "auto", "planId"]);
    for (const r of rows) for (const k of Object.keys(r.details)) expect(allowed, `${r.kind}.${k}`).toContain(k);
    // Nothing was dropped by the closed schema, and no path or publisher name was written.
    expect(s.audit.failures()).toBe(0);
    const text = JSON.stringify(rows);
    expect(text).not.toContain(s.reg.dir);
    expect(text).not.toContain(serverData);
    expect(text).not.toContain("Test");
  });

  test("suggest_records_plugin_suggestion", async () => {
    const store = new ReviewStore(control, () => now);
    const s = service({ suggestions: pluginSuggestions(store) });
    const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
    const r = await run(s.h["plugin.suggest"]({ id: "@acme/pack", reason: "captions in the house style", projectId: P }, as(AGENT, ["plugin.suggest", "project.read"])));
    expect(r.suggestionId).toMatch(/^[0-9a-z]{26}$/i);
    // An item now, not a row.
    expect(control.db.prepare("SELECT name FROM sqlite_master WHERE name = 'plugin_suggestions'").all()).toEqual([]);
    expect(store.list(P)).toMatchObject([
      { id: r.suggestionId, kind: "pluginSuggestion", state: "open", title: "@acme/pack", summary: "captions in the house style", requestedBy: { principal: `agent:${AGENT.id}` }, subject: { pluginId: "@acme/pack" }, createdAt: now },
    ]);
    // It installs nothing and is no approval.
    expect(s.tables.installed()).toEqual([]);
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM plugin_plans").get()).toEqual({ n: 0 });
    // Its scopes: the suggestion's own and reading the project it is about.
    expect(requiredScopes("plugin.suggest", SAMPLE_PAYLOADS["plugin.suggest"])).toEqual(["plugin.suggest", "project.read"]);
  });

  test("suggestion_is_item: one open item per plugin, project and principal, capped per principal", async () => {
    const store = new ReviewStore(control, () => now);
    const s = service({ suggestions: pluginSuggestions(store) });
    const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
    const first = await run(s.life.suggest({ id: "@acme/pack", reason: "once", projectId: P }, AGENT));
    expect(await run(s.life.suggest({ id: "@acme/pack", reason: "twice", projectId: P }, AGENT))).toEqual(first);
    expect(store.list(P).length).toBe(1);
    await run(s.life.suggest({ id: "@acme/pack", reason: "x", projectId: P }, MCP));
    for (let i = 1; i < MAX_SUGGESTIONS; i++) await run(s.life.suggest({ id: `@acme/pack-${i + 10}`, reason: "x", projectId: P }, AGENT));
    expect(await codeOf(s.life.suggest({ id: "@acme/one-more", reason: "x", projectId: P }, AGENT))).toBe("TOO_MANY_SUGGESTIONS");
    // Closing one by a person frees a slot, and the plugin may be suggested again.
    store.setState(first.suggestionId, "dismissed", "console:console");
    expect((await run(s.life.suggest({ id: "@acme/pack", reason: "again", projectId: P }, AGENT))).suggestionId).not.toBe(first.suggestionId);
  });

  test("install_supersedes_suggestion", async () => {
    const store = new ReviewStore(control, () => now);
    const s = await setup({ packages: ["@acme/pack@1.0.0", "@acme/other@1.0.0"] }, { suggestions: pluginSuggestions(store) });
    const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
    const Q = "01bbbbbbbbbbbbbbbbbbbbbbbb";
    const a = await run(s.life.suggest({ id: "@acme/pack", reason: "x", projectId: P }, AGENT));
    const b = await run(s.life.suggest({ id: "@acme/pack", reason: "x", projectId: Q }, MCP));
    const other = await run(s.life.suggest({ id: "@acme/other", reason: "x", projectId: P }, AGENT));
    await install(s, "@acme/pack");
    expect(store.get(a.suggestionId)?.state).toBe("superseded");
    expect(store.get(b.suggestionId)?.state).toBe("superseded");
    expect(store.get(other.suggestionId)?.state).toBe("open");
  });

  test("fresh_control_db_has_no_plugin_suggestions_table", () => {
    expect(control.db.prepare("SELECT name FROM sqlite_master WHERE name LIKE 'plugin_suggestions%'").all()).toEqual([]);
    expect(control.db.prepare("SELECT n FROM migrations WHERE chain = 'plugins' ORDER BY n").all()).toEqual(PLUGINS_MIGRATIONS.map((_, i) => ({ n: i + 1 })));
  });
});

describe("registry paths", () => {
  test("registry_path_shown_to_people_only", async () => {
    const s = await setup({ packages: ["@acme/pack@1.0.0"] });
    for (const by of [CONSOLE, DEVICE]) {
      expect((await run(s.h["registry.list"]({}, as(by)))).registries[0]?.path, by.kind).toBe(s.reg.dir);
      expect((await run(s.h["registry.status"]({ id: "team" }, as(by)))).path, by.kind).toBe(s.reg.dir);
      const r = (await run(s.h["registry.refresh"]({ id: "team" }, as(by)))).results[0];
      expect(r?.kind === "refreshed" && r.registryView.path, by.kind).toBe(s.reg.dir);
    }
    // `local` is not a person (Decision 20): an agent in a shell authenticates as it (L1).
    for (const by of [LOCAL, AGENT, MCP]) {
      const list = await run(s.h["registry.list"]({}, as(by, ["plugin.read"])));
      expect(list.registries[0], by.kind).not.toHaveProperty("path");
      expect(list.registries[0]?.id).toBe("team");
      expect(await run(s.h["registry.status"]({ id: "team" }, as(by, ["plugin.read"])))).not.toHaveProperty("path");
      const refreshed = await run(s.h["registry.refresh"]({ id: "team" }, as(by, ["plugin.read"])));
      const r = refreshed.results[0];
      expect(r?.kind === "refreshed" && r.registryView, by.kind).not.toHaveProperty("path");
      expect(JSON.stringify(refreshed)).not.toContain(s.reg.dir);
      expect(JSON.stringify(list)).not.toContain(s.reg.dir);
    }
  });
});
