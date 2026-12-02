// Who disabled a plugin (8I Task 9, Decision 7; first-class spec §4.6 part 3): `plugins.disabledBy`
// is `person`, `advisory` or `storeMissing`, absent while the row is enabled. Only `advisory` is a
// host-made disable that keeps the plugin's guards failing closed (`plugins-hooks.test.ts`); a
// person's disable or an approved reinstall acknowledges it; `storeMissing` is a plain record.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import type { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { installedLine } from "../src/console/plugin-render.ts";
import { openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { reconcileStore } from "../src/plugins/store-sync.ts";
import { PLUGINS_FORMAT_VERSION, PluginTables } from "../src/plugins/tables.ts";
import type { HookEvent } from "@finisher/contracts";
import type { PluginHookRequest } from "@finisher/core-types";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import type { HookAt } from "../src/hooks/engine.ts";
import { systemInvoker } from "../src/plugins/host/rights.ts";
import { advisory, as, CONSOLE, code, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const PACK = "@acme/pack";
const TOOL = "@acme/tool";
const GATE = "@acme/gate";

/** A code plugin of `version` with a blocking `PreCommand` handler (`cmd`) and an observe-only `JobDone` one (`done`). */
const gated = (version: string) => ({
  ...code(GATE, version, [{ perm: "hooks:observe", hooks: ["JobDone", "PreCommand"] }]),
  manifest: { hostApi: "^1.2", contributes: { hooks: [{ event: "JobDone", handler: "done" }, { event: "PreCommand", handler: "cmd", timeoutS: 7 }] } },
});
const hookRow = (event: HookEvent, handler: string): ConfiguredHook => ({ layer: "plugin", source: GATE, id: handler, event, plugin: GATE });
const hookReq = (event: HookEvent): PluginHookRequest => ({ event, v: 1, payload: {} });
const SYSTEM: HookAt = { principal: systemInvoker("library") };

/** The stored column, as SQLite has it. */
const column = (id: string, store: { readonly db: DatabaseSync } = f.control) => (store.db.prepare("SELECT disabledBy FROM plugins WHERE id = ?").get(id) as { disabledBy: string | null } | undefined)?.disabledBy;

/** Plans `id` (`update`: an update to `version`) as the owner and approves it. */
async function approve(s: Setup, id: string, o: { update?: boolean; version?: string } = {}) {
  const { plan } = await run(s.life.plan({ id, ...(o.update === true ? { update: true } : {}), ...(o.version === undefined ? {} : { version: o.version }) }, CONSOLE));
  return run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
}
const refresh = (s: Setup) => run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));

describe("plugins 0012", () => {
  const chains = (upTo: number): ChainRegistry => {
    const r = new ChainRegistry();
    const core = CONTROL_CHAINS.get("core")!;
    r.register("core", core.migrations, core);
    const all = CONTROL_CHAINS.get("plugins")!;
    r.register("plugins", all.migrations.slice(0, upTo), upTo === all.migrations.length ? all : { minReaderVersion: 10 });
    return r;
  };
  const dirs: string[] = [];
  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
  });
  /** A version-11 database with `rows` (`[id, source, enabled, state]`), migrated to now. */
  async function migrated(rows: ReadonlyArray<readonly [string, string, 0 | 1, string]>) {
    const dir = mkdtempSync(join(tmpdir(), "finisherd-disabled-by-"));
    dirs.push(dir);
    const old = openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(11) });
    const add = old.db.prepare("INSERT INTO plugins (id, version, source, kind, enabled, state, autoUpdate, installedBy, installedAt, updatedAt, treeHash, dir) VALUES (?, '1.0.0', ?, 'code', ?, ?, 0, 'console:console', 1, 1, 't', 'd')");
    for (const [id, source, enabled, state] of rows) add.run(id, source, enabled, state);
    await old.close();
    return openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: CONTROL_CHAINS });
  }

  test("migration_marks_revoked_registry_rows_advisory: a registry row revoked and disabled reads advisory; every other disabled row person; enabled rows nothing", async () => {
    const now = await migrated([
      ["@a/revoked", "registry", 0, "revoked"],
      ["@a/bundled-revoked-off", "bundled", 0, "revoked"],
      ["@a/bundled-revoked-on", "bundled", 1, "revoked"],
      ["@a/off", "registry", 0, "disabled"],
      ["@a/looped-off", "registry", 0, "crashLoop"],
      ["@a/on", "registry", 1, "active"],
    ]);
    try {
      const got = Object.fromEntries((now.db.prepare("SELECT id, disabledBy FROM plugins ORDER BY id").all() as Array<{ id: string; disabledBy: string | null }>).map((r) => [r.id, r.disabledBy]));
      expect(got).toEqual({
        "@a/revoked": "advisory",
        "@a/bundled-revoked-off": "person",
        "@a/bundled-revoked-on": null,
        "@a/off": "person",
        "@a/looped-off": "person",
        "@a/on": null,
      });
      expect(() => now.db.prepare("UPDATE plugins SET disabledBy = 'agent'").run()).toThrow(/CHECK/);
      expect(now.db.prepare("SELECT value FROM meta WHERE key = 'formatVersion.plugins'").get()).toMatchObject({ value: String(PLUGINS_FORMAT_VERSION) });
    } finally {
      await now.close();
    }
  });

  test("legacy_disabled_rows_read_person: a disabled row with no record (an older server wrote it) reads person; an enabled row never shows one", async () => {
    const now = await migrated([["@a/off", "registry", 0, "disabled"], ["@a/on", "registry", 1, "active"]]);
    try {
      // An older reader's disable writes no record; one that enabled a row leaves the old one.
      now.db.prepare("UPDATE plugins SET disabledBy = NULL WHERE id = '@a/off'").run();
      now.db.prepare("UPDATE plugins SET disabledBy = 'advisory' WHERE id = '@a/on'").run();
      const t = new PluginTables(now);
      expect(t.installedOne("@a/off")).toMatchObject({ enabled: false, disabledBy: "person" });
      expect(t.installedOne("@a/on")).not.toHaveProperty("disabledBy");
      // A host write without its own reason keeps the record a person's.
      t.setState("@a/on", false, "revoked", 2);
      expect(t.installedOne("@a/on")).toMatchObject({ enabled: false, disabledBy: "person" });
    } finally {
      await now.close();
    }
  });

  test("older_server_revocation_reads_advisory: a registry row revoked and disabled with no record (an older server revoked it) reads advisory, also through a host write without a reason", async () => {
    const now = await migrated([["@a/revoked", "registry", 1, "active"], ["@a/bundled", "bundled", 1, "active"]]);
    try {
      // An older reader revoked and disabled both after the upgrade's migration: no record.
      now.db.prepare("UPDATE plugins SET enabled = 0, state = 'revoked', disabledBy = NULL").run();
      const t = new PluginTables(now);
      expect(t.installedOne("@a/revoked")).toMatchObject({ enabled: false, state: "revoked", disabledBy: "advisory" });
      expect(t.installedFull("@a/revoked")).toMatchObject({ disabledBy: "advisory" });
      // A bundled row is never revoked by a registry advisory: the switch stays its owner's.
      expect(t.installedOne("@a/bundled")).toMatchObject({ enabled: false, state: "revoked", disabledBy: "person" });
      // A host write without its own reason writes the mark it read; a person's disable ends it.
      t.setState("@a/revoked", false, "revoked", 2);
      expect(column("@a/revoked", now)).toBe("advisory");
      t.setState("@a/revoked", false, "revoked", 3, "person");
      expect(t.installedOne("@a/revoked")).toMatchObject({ disabledBy: "person" });
    } finally {
      await now.close();
    }
  });

  test("set_state_without_by_keeps_advisory: a host write that names no reason keeps an advisory's mark; enabling ends it", async () => {
    const now = await migrated([["@a/revoked", "registry", 0, "revoked"]]);
    try {
      const t = new PluginTables(now);
      t.setState("@a/revoked", false, "revoked", 2);
      expect(column("@a/revoked", now)).toBe("advisory");
      t.setState("@a/revoked", false, "disabled", 3);
      expect(t.installedOne("@a/revoked")).toMatchObject({ enabled: false, state: "disabled", disabledBy: "advisory" });
      t.setState("@a/revoked", true, "active", 4);
      expect(column("@a/revoked", now)).toBeNull();
    } finally {
      await now.close();
    }
  });
});

describe("who disabled it", () => {
  test("person_disable_of_revoked_row_records_person: an advisory's revocation records advisory; the person's disable keeps the state and records person", async () => {
    const s = await f.setup({ packages: [`${PACK}@1.0.0`] });
    await approve(s, PACK);
    expect(column(PACK)).toBeNull();
    f.publish(s.reg, { advisories: [advisory(PACK, "<1.1.0")] });
    await refresh(s);
    expect(s.tables.installedOne(PACK)).toMatchObject({ enabled: false, state: "revoked", disabledBy: "advisory" });
    const row = await run(s.life.disable(PACK));
    expect(row).toMatchObject({ enabled: false, state: "revoked", disabledBy: "person" });
    expect(column(PACK)).toBe("person");
  });

  test("advisory_on_a_person_disabled_row_stays_person: a revocation of a row a person had switched off holds nothing", async () => {
    const s = await f.setup({ packages: [`${PACK}@1.0.0`] });
    await approve(s, PACK);
    await run(s.life.disable(PACK));
    f.publish(s.reg, { advisories: [advisory(PACK, "<1.1.0")] });
    await refresh(s);
    expect(s.tables.installedOne(PACK)).toMatchObject({ enabled: false, state: "revoked", disabledBy: "person" });
  });

  test("reinstall_clears_disabled_by: an approved reinstall ends the mark: nothing when it ends on, person when it ends off, advisory when the version is itself revoked", async () => {
    // A content pack that ends on.
    const s = await f.setup({ packages: [`${PACK}@1.0.0`, code(TOOL, "1.0.0")] });
    await approve(s, PACK);
    f.publish(s.reg, { packages: [`${PACK}@1.1.0`], advisories: [advisory(PACK, "<1.1.0")] });
    await refresh(s);
    expect(column(PACK)).toBe("advisory");
    expect(await approve(s, PACK, { update: true })).toMatchObject({ plugin: { version: "1.1.0", enabled: true, state: "active" } });
    expect(column(PACK)).toBeNull();
    expect(s.tables.installedOne(PACK)).not.toHaveProperty("disabledBy");

    // A code plugin that was on (installed off, then on) ends off: the person's approval acknowledges the advisory.
    await approve(s, TOOL);
    expect(column(TOOL)).toBe("person");
    s.tables.setState(TOOL, true, "active", f.now);
    f.publish(s.reg, { packages: [code(TOOL, "1.1.0")], advisories: [advisory(TOOL, "<1.1.0")] });
    await refresh(s);
    expect(column(TOOL)).toBe("advisory");
    expect(await approve(s, TOOL, { update: true })).toMatchObject({ plugin: { version: "1.1.0", enabled: false, state: "disabled", disabledBy: "person" } });

    // A pack whose approved version is revoked by the time it is placed: advisory again.
    f.publish(s.reg, { packages: [`${PACK}@1.2.0`] });
    const { plan } = await run(s.life.plan({ id: PACK, update: true, version: "1.2.0" }, CONSOLE));
    f.publish(s.reg, { advisories: [advisory(PACK, "<2.0.0")] });
    await refresh(s);
    expect(column(PACK)).toBe("advisory");
    await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(s.tables.installedOne(PACK)).toMatchObject({ version: "1.2.0", enabled: false, state: "revoked", disabledBy: "advisory" });
  });

  test("refresh_revocation_holds_code_guards: an advisory applied by registry.refresh keeps an enabled code plugin's blocking handler failing closed; its observe handler lapses", async () => {
    const s = await f.setup({ packages: [gated("1.0.0")] });
    await approve(s, GATE);
    s.tables.setState(GATE, true, "active", f.now);
    f.publish(s.reg, { advisories: [advisory(GATE, "<1.1.0")] });
    await refresh(s);
    expect(s.tables.installedOne(GATE)).toMatchObject({ enabled: false, state: "revoked", disabledBy: "advisory" });
    const hooks = makePluginHooks({ serverData: f.serverData, tables: s.tables, rightsOf: () => ({ projects: "all" }) as never });
    expect(hooks.rows()).toEqual([{ plugin: GATE, event: "PreCommand", handler: "cmd", timeoutS: 7 }]);
    expect(await hooks.run(hookRow("PreCommand", "cmd"), hookReq("PreCommand"), SYSTEM)).toMatchObject({ kind: "unavailable", closed: "revoked", closedBy: "advisory" });
    expect(await hooks.run(hookRow("JobDone", "done"), hookReq("JobDone"), SYSTEM)).toMatchObject({ notRun: "notReceived" });
    // The person's disable lifts it.
    await run(s.life.disable(GATE));
    expect(hooks.rows()).toEqual([]);
  });

  test("code_reinstall_of_revoked_over_revoked_stays_advisory: an approved update of an advisory-held code plugin to a version that is itself revoked keeps the guard", async () => {
    const s = await f.setup({ packages: [gated("1.0.0")] });
    await approve(s, GATE);
    s.tables.setState(GATE, true, "active", f.now);
    f.publish(s.reg, { packages: [gated("1.1.0")], advisories: [advisory(GATE, "<1.1.0")] });
    await refresh(s);
    expect(column(GATE)).toBe("advisory");
    const { plan } = await run(s.life.plan({ id: GATE, update: true, version: "1.1.0" }, CONSOLE));
    f.publish(s.reg, { advisories: [advisory(GATE, "<2.0.0")] });
    await refresh(s);
    await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(s.tables.installedOne(GATE)).toMatchObject({ version: "1.1.0", enabled: false, state: "revoked", disabledBy: "advisory" });
    const hooks = makePluginHooks({ serverData: f.serverData, tables: s.tables, rightsOf: () => ({ projects: "all" }) as never });
    expect(await hooks.run(hookRow("PreCommand", "cmd"), hookReq("PreCommand"), SYSTEM)).toMatchObject({ kind: "unavailable", closed: "revoked", closedBy: "advisory" });
  });

  test("store_missing_disable_records_reason: a row disabled for its missing folder records storeMissing and holds no guard", async () => {
    const s = await f.setup({ packages: [code(TOOL, "1.0.0")] });
    await approve(s, TOOL);
    s.tables.setState(TOOL, true, "active", f.now);
    rmSync(join(f.serverData, "plugins", "store", "@acme", "tool"), { recursive: true, force: true });
    const r = await run(reconcileStore(s.native, s.tables, () => f.now));
    expect(r.problems).toEqual([{ id: TOOL, version: "1.0.0", reason: "storeMissing" }]);
    expect(s.tables.installedOne(TOOL)).toMatchObject({ enabled: false, state: "disabled", disabledBy: "storeMissing" });
    const hooks = makePluginHooks({ serverData: f.serverData, tables: s.tables, rightsOf: () => ({ projects: "all" }) as never });
    expect(hooks.rows()).toEqual([]);
    // The owner's enable clears it.
    s.tables.setState(TOOL, true, "active", f.now);
    expect(column(TOOL)).toBeNull();
  });

  test("plugin_list_shows_disabled_by: plugin.list and the console say who disabled each row", async () => {
    const s = await f.setup({ packages: [`${PACK}@1.0.0`, `@acme/other@1.0.0`, code(TOOL, "1.0.0"), gated("1.0.0")] });
    await approve(s, PACK);
    await approve(s, "@acme/other");
    await approve(s, TOOL);
    await approve(s, GATE);
    s.tables.setState(GATE, true, "active", f.now);
    // The fixture's advisory id is made of the lengths: a distinct range keeps the two apart.
    f.publish(s.reg, { advisories: [advisory(PACK, "<1.1.0"), advisory(GATE, "<=1.0.0")] });
    await refresh(s);
    const list = (await run(s.h["plugin.list"]())).plugins;
    const by = Object.fromEntries(list.map((p) => [p.id, p.disabledBy]));
    expect(by).toEqual({ [PACK]: "advisory", "@acme/other": undefined, [TOOL]: "person", [GATE]: "advisory" });
    const lines = Object.fromEntries(list.map((p) => [p.id, installedLine(p)]));
    // A content pack has no hooks: nothing of guards is said of it.
    expect(lines[PACK]).toContain("revoked, disabled by a signed advisory");
    expect(lines[PACK]).not.toContain("hooks");
    expect(lines[GATE]).toContain(`revoked, disabled by a signed advisory (its blocking hooks fail closed until you disable it or update it)`);
    expect(lines[TOOL]).toContain("disabled by a person");
    expect(lines["@acme/other"]).not.toContain("disabled by");
  });
});
