// Updates that ask for more wait for a person (owner decision 2026-11-30, Gitea #877): an update
// that adds or widens `net` or `secrets` is never installed by a refresh, of one registry or of
// all of them (the sync). The installed version keeps running with its grants and its "agents may
// call this plugin unasked"; the refresh's answer, `plugin.list` and `plugin.info` show a pending
// update with the permission diff; only a person's plan and approval installs it, never an agent.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { InstallPlan } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { autoUpdatable } from "../src/plugins/plans.ts";
import { asksMoreText, bundledAsksMoreText, pendingLines, renderPlan } from "../src/console/plugin-render.ts";
import { AGENT, as, CONSOLE, code, failure, NET, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const ID = "@acme/tool";
const ORIGIN_B = "https://b.example.org";
const secrets = (names: string[], mode = "brokered") => ({ perm: "secrets", names, mode });
const net = (...origins: string[]) => ({ perm: "net", origins });

const column = (id: string) => (f.control.db.prepare("SELECT agentsUnasked FROM plugins WHERE id = ?").get(id) as { agentsUnasked: number | null } | undefined)?.agentsUnasked;

/** Plans `id` (an update with `update`) as the owner and installs it, third-party code accepted. */
async function approve(s: Setup, id: string, accept: object = {}, update = false): Promise<InstallPlan> {
  const plan = await run(s.h["plugin.plan"]({ id, ...(update ? { update: true } : {}) }, as(CONSOLE)));
  await run(s.h["plugin.install"]({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true, ...accept } }, as(CONSOLE)));
  return plan;
}

/** The plan with only its permission diff standing between it and an automatic update. */
const onlyTheDiff = (plan: InstallPlan): InstallPlan => ({ ...plan, plugin: { ...plan.plugin, kind: "content" }, warnings: [], agentFacing: false });

describe("a refresh never installs an update that asks for more", () => {
  // [name, the installed version's permissions, the update's, what the diff says]
  const cases: ReadonlyArray<[string, object[], object[], { added: object[]; widened: object[] }]> = [
    ["adds_net", [secrets(["api-key"])], [secrets(["api-key"]), NET], { added: [NET], widened: [] }],
    ["adds_net_origin", [NET], [net(...NET.origins, ORIGIN_B)], { added: [], widened: [{ granted: NET, asked: net(...NET.origins, ORIGIN_B) }] }],
    ["adds_secrets", [NET], [NET, secrets(["api-key"])], { added: [secrets(["api-key"])], widened: [] }],
    ["adds_secret_name", [secrets(["api-key"])], [secrets(["api-key", "other-key"])], { added: [], widened: [{ granted: secrets(["api-key"]), asked: secrets(["api-key", "other-key"]) }] }],
    ["brokered_to_raw", [secrets(["api-key"])], [secrets(["api-key"], "raw")], { added: [], widened: [{ granted: secrets(["api-key"]), asked: secrets(["api-key"], "raw") }] }],
  ];
  for (const [name, from, to, diff] of cases) {
    test(name, async () => {
      const s = await f.setup({ packages: [code(ID, "1.0.0", from)] });
      await approve(s, ID, { agentsUnasked: true });
      const before = f.snapshot();
      f.publish(s.reg, { packages: [code(ID, "1.1.0", to)] });
      // One registry's refresh, then every registry's (the sync): neither installs it.
      for (const payload of [{ id: "team" }, {}]) {
        const r = await run(s.h["registry.refresh"](payload, as(CONSOLE)));
        expect(r.applied.updates).toEqual([]);
        expect(r.applied.pending).toEqual([{ id: ID, from: "1.0.0", version: "1.1.0", registryId: "team", ...diff, riskUp: expect.any(Boolean), foundAt: f.now }]);
      }
      expect(f.snapshot()).toEqual(before);
      expect([s.tables.installedOne(ID)?.version, column(ID)]).toEqual(["1.0.0", 1]);
      expect(f.storeDirs(ID).map((d) => d.split("-")[0])).toEqual(["1.0.0"]);
      // Nothing of the plans the refreshes made is left behind.
      expect(f.control.db.prepare("SELECT COUNT(*) AS n FROM plugin_plans").get()).toEqual({ n: 0 });
      // `plugin.list` and `plugin.info` show the pending update with its diff.
      const pending = { version: "1.1.0", registryId: "team", ...diff, riskUp: expect.any(Boolean), foundAt: f.now };
      expect((await run(s.h["plugin.list"]())).plugins.find((p) => p.id === ID)?.pendingUpdate).toEqual(pending);
      expect((await run(s.h["plugin.info"]({ id: ID }))).installed?.pendingUpdate).toEqual(pending);
      // The widening alone keeps it from installing by itself: the same plan as a content pack
      // with no warnings is refused, and with its diff emptied would not be.
      const plan = await run(s.h["plugin.plan"]({ id: ID, update: true }, as(CONSOLE)));
      expect(autoUpdatable(onlyTheDiff(plan))).toBe(false);
      expect(autoUpdatable({ ...onlyTheDiff(plan), diff: { added: [], widened: [], removed: [], riskUp: false } })).toBe(true);
      await run(s.h["plugin.discard"]({ planId: plan.planId }, as(CONSOLE)));
    });
  }

  test("content_pack_turning_into_code_with_net_or_secrets", async () => {
    // The automatic-update path proper: content packs with updates on.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0", "@acme/keys@1.0.0"] });
    await run(s.life.install(await planOf(s, "@acme/pack"), CONSOLE));
    await run(s.life.install(await planOf(s, "@acme/keys"), CONSOLE));
    f.publish(s.reg, { packages: [code("@acme/pack", "1.1.0", [NET]), code("@acme/keys", "1.1.0", [secrets(["api-key"])])] });
    const r = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(r.applied.updates).toEqual([]);
    expect(r.applied.pending.map((p) => [p.id, p.version, p.added])).toEqual([
      ["@acme/keys", "1.1.0", [secrets(["api-key"])]],
      ["@acme/pack", "1.1.0", [NET]],
    ]);
    for (const id of ["@acme/pack", "@acme/keys"]) expect(s.tables.installedOne(id)).toMatchObject({ version: "1.0.0", kind: "content", autoUpdate: true, state: "active" });
  });

  test("a_person_accepts_it_and_the_pending_update_goes", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET])] });
    await approve(s, ID, { agentsUnasked: true });
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [net(...NET.origins, ORIGIN_B)])] });
    await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    // A refresh made later finds the same pending update, without fetching it again.
    expect((await run(s.h["registry.refresh"]({}, as(CONSOLE)))).applied.pending.map((p) => p.version)).toEqual(["1.1.0"]);
    const plan = await approve(s, ID, {}, true);
    expect(plan.agentAccess).toEqual({ offered: true, current: true, reset: true });
    expect([s.tables.installedOne(ID)?.version, column(ID)]).toEqual(["1.1.0", 0]);
    expect((await run(s.h["plugin.list"]())).plugins.find((p) => p.id === ID)).not.toHaveProperty("pendingUpdate");
    expect((await run(s.h["registry.refresh"]({}, as(CONSOLE)))).applied.pending).toEqual([]);
  });

  test("an_update_that_asks_for_nothing_more_is_not_pending", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET, secrets(["api-key"])])] });
    await approve(s, ID);
    // Narrower: one secret fewer. Not installed either (code never updates by itself), not pending.
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [NET])] });
    expect((await run(s.h["registry.refresh"]({}, as(CONSOLE)))).applied).toEqual({ revocations: [], updates: [], pending: [] });
    expect(s.tables.installedOne(ID)?.version).toBe("1.0.0");
  });

  test("a_stale_record_is_not_shown", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET])] });
    await approve(s, ID);
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [net(...NET.origins, ORIGIN_B)])] });
    await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    // The grants change under the record (another install path, a restored backup): it no longer
    // describes what the update adds, so it is not shown.
    f.control.db.prepare("UPDATE plugin_grants SET permission = ? WHERE pluginId = ?").run('{"perm":"project:read"}', ID);
    expect((await run(s.h["plugin.list"]())).plugins.find((p) => p.id === ID)).not.toHaveProperty("pendingUpdate");
  });
});

describe("what a refresh compares against", () => {
  test("an_index_entry_that_is_not_the_installed_package_does_not_hide_a_widening", async () => {
    // Review (codex): the shortcut compared the index's entries for the installed version and
    // the update. When the installed package is not the one the index lists for its version
    // (another target, granted less), the update is planned against what was granted.
    const s = await f.setup({ packages: [code(ID, "1.0.0", [{ perm: "project:read" }, NET])] });
    await approve(s, ID);
    f.control.db.prepare("UPDATE plugins SET targetSha256 = ? WHERE id = ?").run("c".repeat(64), ID);
    f.control.db.prepare("DELETE FROM plugin_grants WHERE pluginId = ? AND permission <> ?").run(ID, '{"perm":"project:read"}');
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [{ perm: "project:read" }, NET])] });
    const r = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(r.applied.pending.map((p) => [p.id, p.version, p.added])).toEqual([[ID, "1.1.0", [NET]]]);
    expect(s.tables.installedOne(ID)?.version).toBe("1.0.0");
  });

  test("an_index_digest_is_checked_against_the_installed_grants", async () => {
    // Review (codex): an entry keeping the installed package's SHA may sign a digest that matches
    // a wider package; the shortcut compares the update with a digest of what was granted.
    const s = await f.setup({ packages: [code(ID, "1.0.0", [{ perm: "project:read" }, NET])] });
    await approve(s, ID);
    // Granted less than the index's entry says (same target): the update's digest equals the entry's.
    f.control.db.prepare("DELETE FROM plugin_grants WHERE pluginId = ? AND permission <> ?").run(ID, '{"perm":"project:read"}');
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [{ perm: "project:read" }, NET])] });
    const r = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(r.applied.pending.map((p) => [p.id, p.version, p.added])).toEqual([[ID, "1.1.0", [NET]]]);
  });

  test("a_plan_is_bound_to_the_root_it_was_staged_under", async () => {
    // Review (codex): registry add and remove run outside the lifecycle lock, so the root can
    // change while a plan is staged; the plan row must not carry the new root.
    const s = await f.setup({ packages: [code(ID, "1.0.0")] });
    const plan = s.native.plan.bind(s.native);
    s.native.plan = (body: string) => {
      const staged = plan(body);
      f.control.db.prepare("UPDATE registries SET rootSha256 = ? WHERE id = ?").run("b".repeat(64), "team");
      return staged;
    };
    const e = await failure(s.h["plugin.plan"]({ id: ID }, as(CONSOLE)));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "registry"]);
    expect(f.control.db.prepare("SELECT COUNT(*) AS n FROM plugin_plans").get()).toEqual({ n: 0 });
  });
});

describe("only a person accepts it", () => {
  test("agent_refresh_neither_installs_nor_finds", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET])] });
    await approve(s, ID, { agentsUnasked: true });
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [net(...NET.origins, ORIGIN_B)])] });
    const r = await run(s.h["registry.refresh"]({}, as(AGENT, ["plugin.read"])));
    expect(r.applied).toEqual({ revocations: [], updates: [], pending: [] });
    expect([s.tables.installedOne(ID)?.version, column(ID)]).toEqual(["1.0.0", 1]);
  });

  test("agent_cannot_plan_or_commit_it", async () => {
    const s = await f.setup({ packages: [code(ID, "1.0.0", [NET])] });
    await approve(s, ID, { agentsUnasked: true });
    f.publish(s.reg, { packages: [code(ID, "1.1.0", [net(...NET.origins, ORIGIN_B)])] });
    await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    // An agent's plan is for information only: nothing installs it, an agent's approval or a person's.
    const mine = await run(s.h["plugin.plan"]({ id: ID, update: true }, as(AGENT, ["plugin.read"])));
    for (const who of [AGENT, CONSOLE]) {
      const e = await failure(s.h["plugin.install"]({ planId: mine.planId, digest: mine.digest, accept: { thirdPartyCode: true } }, as(who, ["plugin.install"])));
      expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["HUMAN_ONLY", "planMaker"]);
    }
    // A person's plan, approved by an agent: refused.
    const person = await run(s.h["plugin.plan"]({ id: ID, update: true }, as(CONSOLE)));
    const e = await failure(s.h["plugin.install"]({ planId: person.planId, digest: person.digest, accept: { thirdPartyCode: true, agentsUnasked: true } }, as(AGENT, ["plugin.install"])));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["HUMAN_ONLY", "approver"]);
    expect([s.tables.installedOne(ID)?.version, column(ID)]).toEqual(["1.0.0", 1]);
    expect((await run(s.h["plugin.list"]())).plugins.find((p) => p.id === ID)?.pendingUpdate?.version).toBe("1.1.0");
  });
});

describe("the console", () => {
  test("pending_update_lines", () => {
    const row = { id: ID, version: "1.0.0", pendingUpdate: { version: "1.1.0", registryId: "team", added: [NET], widened: [{ granted: secrets(["k"]), asked: secrets(["k"], "raw") }], riskUp: true, foundAt: 0 } };
    expect(asksMoreText(row.pendingUpdate as never)).toBe("adds net (origins: https://api.example.org); widens secrets (names: k; mode: brokered) → secrets (names: k; mode: raw); its risk goes up");
    expect(pendingLines(row as never)).toEqual([
      `  !! ${ID} 1.1.0 is available and asks for more: adds net (origins: https://api.example.org); widens secrets (names: k; mode: brokered) → secrets (names: k; mode: raw); its risk goes up — run \`finisherd plugin update ${ID}@1.1.0\` to review`,
    ]);
    expect(pendingLines({ id: ID, version: "1.0.0" } as never)).toEqual([]);
  });

  test("bundled_notice_names_the_origins_and_secrets", () => {
    // Owner decision 2026-11-30, option (a), confirmed 2026-12-02: the notice of a bundled update
    // that asks for more names exactly what it adds: the new secret names and the new origin.
    const wider = net(...NET.origins, ORIGIN_B);
    const text = bundledAsksMoreText({ id: "@finisher/probe-net", version: "1.1.0", asksMore: { from: "1.0.0", added: [secrets(["api-key"])], widened: [{ granted: NET, asked: wider }], riskUp: true } as never });
    expect(text).toMatch(/^!! the Finisher update replaced @finisher\/probe-net 1\.0\.0 with 1\.1\.0, which asks for more: /);
    expect(text).toContain("adds secrets (names: api-key; mode: brokered)");
    expect(text).toContain(`widens net (origins: ${NET.origins[0]}) → net (origins: ${NET.origins[0]}, ${ORIGIN_B})`);
  });

  test("behaviour_changing_and_workflow_diff_never_auto_update_and_render", () => {
    const base: InstallPlan = {
      planId: "p000000000000000000000001",
      digest: "0".repeat(64),
      plugin: { id: "@acme/wf-pack", version: "1.1.0", kind: "content", displayName: "wf-pack", publisher: "Acme" },
      source: { kind: "registry", registryId: "team" },
      action: "update",
      from: "1.0.0",
      permissions: [],
      diff: { added: [], widened: [], removed: [], riskUp: false },
      risk: "low",
      licence: { spdx: "MIT", class: "permissive" },
      bytes: 512,
      treeHash: "1".repeat(64),
      expiresAt: 1_700_000_000_000,
    };
    // Baseline content-pack update with no behaviour-changing content or workflow diff auto-updates.
    expect(autoUpdatable(base)).toBe(true);
    // Any behaviour-changing contribution (workflows, profiles, suggestions, ui.keymaps, qaProfiles)
    // must never auto-update even with zero permission diff.
    expect(autoUpdatable({ ...base, behaviourChanging: true })).toBe(false);
    // Even if the new version removes all workflows (behaviourChanging: false), a workflow diff
    // must hold auto-update and be shown in the rendered plan.
    for (const workflowDiff of [
      { added: ["new-wf"] },
      { changed: ["auto-cut"] },
      { removed: ["old-wf"] },
      { installedUnknown: true },
    ]) {
      expect(autoUpdatable({ ...base, workflowDiff })).toBe(false);
    }
    const rendered = renderPlan({
      ...base,
      behaviourChanging: true,
      workflowDiff: { added: ["new-wf"], changed: ["auto-cut"], removed: ["old-wf"] },
    });
    expect(rendered.lines).toContain("  + adds workflow new-wf");
    expect(rendered.lines).toContain("  ~ changes workflow auto-cut");
    expect(rendered.lines).toContain("  - removes workflow old-wf");
  });

  /** Installed files are read-only: a new file in the old one's place. */
  const replace = (path: string, text: string) => {
    rmSync(path);
    writeFileSync(path, text);
  };
  // A missing installed manifest, valid JSON that is not a full manifest of this plugin (`{}`, one
  // missing `version`), and one with a `contributes` key install refuses: none reads as "no
  // workflows".
  const unreadable: ReadonlyArray<[string, (path: string) => void]> = [
    ["missing", (path) => rmSync(path)],
    ["empty_object", (path) => replace(path, "{}")],
    ["missing_version", (path) => {
      const { version: _v, ...rest } = JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>;
      replace(path, JSON.stringify(rest));
    }],
    // A complete manifest whose workflows sit under a key install refuses (`workflow`).
    ["unsupported_contributes_key", (path) => {
      const m = JSON.parse(readFileSync(path, "utf8")) as { contributes?: Record<string, unknown> };
      const steps = [{ run: "project.status", args: {} }];
      const workflow = [{ name: "auto-cut", title: "wf.title", params: { type: "object", additionalProperties: false }, steps }];
      replace(path, JSON.stringify({ ...m, contributes: { ...m.contributes, workflow } }));
    }],
  ];
  for (const [name, spoil] of unreadable) {
    test(`unreadable_installed_manifest_holds_auto_update_and_renders_${name}`, async () => {
      const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
      await run(s.life.install(await planOf(s, "@acme/pack"), CONSOLE));
      const installed = s.tables.installedFull("@acme/pack");
      expect(installed).toBeDefined();
      spoil(join(f.serverData, "plugins", installed!.dir, "finisher-plugin.json"));
      f.publish(s.reg, { packages: ["@acme/pack@1.1.0"] });

      // Refresh must fail closed and NOT auto-update when prior workflows cannot be read.
      const r = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
      expect(r.applied.updates).toEqual([]);
      expect(s.tables.installedOne("@acme/pack")?.version).toBe("1.0.0");

      // Manual plan exposes the fail-closed marker, refuses autoUpdatable, and renders clearly.
      const plan = await run(s.h["plugin.plan"]({ id: "@acme/pack", update: true }, as(CONSOLE)));
      expect(plan.behaviourChanging).toBe(true);
      expect(plan.workflowDiff).toEqual({ installedUnknown: true });
      expect(autoUpdatable(plan)).toBe(false);
      const rendered = renderPlan(plan);
      expect(rendered.lines).toContain("  ? workflows unknown (could not read the installed manifest to compare)");
      await run(s.h["plugin.discard"]({ planId: plan.planId }, as(CONSOLE)));
    });
  }
});

/** A person's plan of `id`, as the install request that takes it with automatic updates on. */
async function planOf(s: Setup, id: string) {
  const plan = await run(s.h["plugin.plan"]({ id }, as(CONSOLE)));
  return { planId: plan.planId, digest: plan.digest, autoUpdate: true };
}
