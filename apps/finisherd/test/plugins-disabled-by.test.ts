// Who disabled a plugin (8I Task 9, Decision 7; first-class spec §4.6 part 3): `plugins.disabledBy`
// is `person`, `advisory` or `storeMissing`, absent while the row is enabled. Only `advisory` is a
// host-made disable that keeps the plugin's guards failing closed (`plugins-hooks.test.ts`); a
// person's disable or an approved reinstall acknowledges it; `storeMissing` is a plain record.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { installedLine } from "../src/console/plugin-render.ts";
import { openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { reconcileStore } from "../src/plugins/store-sync.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { advisory, as, CONSOLE, code, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const PACK = "@acme/pack";
const TOOL = "@acme/tool";

/** The stored column, as SQLite has it. */
const column = (id: string) => (f.control.db.prepare("SELECT disabledBy FROM plugins WHERE id = ?").get(id) as { disabledBy: string | null } | undefined)?.disabledBy;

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
      expect(now.db.prepare("SELECT value FROM meta WHERE key = 'formatVersion.plugins'").get()).toMatchObject({ value: "12" });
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
    const s = await f.setup({ packages: [`${PACK}@1.0.0`, `@acme/other@1.0.0`, code(TOOL, "1.0.0")] });
    await approve(s, PACK);
    await approve(s, "@acme/other");
    await approve(s, TOOL);
    f.publish(s.reg, { advisories: [advisory(PACK, "<1.1.0")] });
    await refresh(s);
    const list = (await run(s.h["plugin.list"]())).plugins;
    const by = Object.fromEntries(list.map((p) => [p.id, p.disabledBy]));
    expect(by).toEqual({ [PACK]: "advisory", "@acme/other": undefined, [TOOL]: "person" });
    const lines = Object.fromEntries(list.map((p) => [p.id, installedLine(p)]));
    expect(lines[PACK]).toContain("revoked, disabled by a signed advisory");
    expect(lines[TOOL]).toContain("disabled by a person");
    expect(lines["@acme/other"]).not.toContain("disabled by");
  });
});
