// The review of 8A Task 9b: a registry id is not a trust root (M1), what non-human principals
// may cost (M2), an advisory between plan and install (M3), who sees locations (L1, L2), a
// removal whose folder is gone (L3), store folders without rows and rows without folders (L4),
// the audit details (L5), and the lifecycle's lock and rollbacks (L6).
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, posix } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { Effect, Exit, Fiber } from "effect";
import { describe, expect, test, vi } from "vitest";
import { advisoriesHold, applyAdvisoriesAtStart } from "../src/plugins/advisories.ts";
import { jobRow } from "../src/plugins/host/program.ts";
import { reconcile } from "../src/plugins/registries.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { scrubParts } from "../src/plugins/scrub.ts";
import { MAX_OPEN_PLANS } from "../src/plugins/plans.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { MAX_SUGGESTIONS } from "../src/reviews/suggestions.ts";
import { advisory, AGENT, as, CONSOLE, code, codeOf, failure, LOCAL, MCP, MINUTE, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();

/** Plans `id` as the owner and installs it. */
async function install(s: Setup, id: string, o: { update?: boolean; registry?: string; autoUpdate?: boolean } = {}) {
  const plan = (await run(s.life.plan({ id, ...(o.update === true ? { update: true } : {}), ...(o.registry === undefined ? {} : { registry: o.registry }) }, CONSOLE))).plan;
  return run(s.life.install({ planId: plan.planId, digest: plan.digest, ...(o.autoUpdate === undefined ? {} : { autoUpdate: o.autoUpdate }) }, CONSOLE));
}

/** Removes registry `team` and adds `reg` under the same id, refreshed by the owner. */
async function swapRegistry(s: Setup, reg: { dir: string; rootSha256: string }) {
  await run(s.plugins.remove("team"));
  await run(s.plugins.add({ cfg: { id: "team", path: reg.dir }, root: { kind: "sha256", sha256: reg.rootSha256 } }, CONSOLE));
  await run(s.plugins.refresh("team", CONSOLE));
}

describe("M1: a registry id is not a trust root", () => {
  test("registry_id_reuse_takes_no_updates_from_the_new_root", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    const oldRoot = s.reg.rootSha256;
    expect(s.tables.installedFull("@acme/pack")?.rootSha256).toBe(oldRoot);
    // Another folder, another root, the same id; it lists a newer pack and an advisory.
    const other = f.registry({ packages: ["@acme/pack@2.0.0"], advisories: [advisory("@acme/pack", "1.0.0")] });
    await swapRegistry(s, other);
    // A person's refresh: no automatic update, no pending one (#877: a root that never signed
    // the installed package offers it nothing), and its advisory revokes nothing.
    const refreshed = await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    expect(refreshed.applied).toEqual({ revocations: [], updates: [], pending: [] });
    expect((await run(s.h["plugin.list"]())).plugins.find((p) => p.id === "@acme/pack")).not.toHaveProperty("pendingUpdate");
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ version: "1.0.0", state: "active", enabled: true });
    // A manual plan has to name the registry; naming it carries the warning.
    const e = await failure(s.life.plan({ id: "@acme/pack", update: true }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["REGISTRY_AMBIGUOUS", "rootChanged"]);
    const named = (await run(s.life.plan({ id: "@acme/pack", update: true, registry: "team" }, CONSOLE))).plan;
    expect(named.warnings?.map((w) => w.code)).toContain("registryChanged");
    const done = await run(s.life.install({ planId: named.planId, digest: named.digest }, CONSOLE));
    expect(done.plugin.version).toBe("2.0.0");
    expect(s.tables.installedFull("@acme/pack")?.rootSha256).toBe(other.rootSha256);
    // Now it comes from the new root: updates follow it again.
    f.publish(other, { packages: ["@acme/pack@2.1.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack", update: true }, CONSOLE))).plan;
    expect(plan.warnings?.map((w) => w.code) ?? []).not.toContain("registryChanged");
  });

  // Review (codex): registry add and remove ran outside the lifecycle's lock, so a registry could
  // go or change between an approval's root check and its commit: the package was placed, the
  // advisory lookup then failed, and its folder was left without a row. They take the lock now.
  const consistent = (s: Setup, id: string) => {
    const row = s.tables.installedFull(id);
    expect(f.storeDirs(id).map((d) => posix.join("store", ...id.split("/"), d))).toEqual(row === undefined ? [] : [row.dir]);
    return row;
  };

  test("registry_removal_while_an_approval_waits_leaves_no_orphan", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    const staged = s.native.stagedPlan.bind(s.native);
    let removal: Promise<unknown> | undefined;
    s.native.stagedPlan = (planId: string) => {
      removal ??= run(s.plugins.remove("team"));
      return staged(planId);
    };
    const exit = await Effect.runPromiseExit(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    await removal;
    // The approval held the lock: it finished against the root it checked, then the registry went.
    expect(Exit.isSuccess(exit)).toBe(true);
    expect(consistent(s, "@acme/pack")).toMatchObject({ version: "1.0.0", rootSha256: s.reg.rootSha256 });
    expect(s.tables.registry("team")).toBeUndefined();
  });

  test("registry_removed_before_an_approval_places_nothing", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    await run(s.plugins.remove("team"));
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "registry"]);
    expect(consistent(s, "@acme/pack")).toBeUndefined();
  });

  test("registry_replacement_while_an_approval_waits_uses_the_checked_root", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    // The new root disables the old root's version: its advisory must not reach this approval.
    const other = f.registry({ packages: ["@acme/pack@2.0.0"], advisories: [advisory("@acme/pack", "1.0.0")] });
    const staged = s.native.stagedPlan.bind(s.native);
    let swap: Promise<unknown> | undefined;
    s.native.stagedPlan = (planId: string) => {
      swap ??= swapRegistry(s, other);
      return staged(planId);
    };
    const exit = await Effect.runPromiseExit(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    await swap;
    expect(Exit.isSuccess(exit)).toBe(true);
    expect(consistent(s, "@acme/pack")).toMatchObject({ version: "1.0.0", rootSha256: s.reg.rootSha256, state: "active", enabled: true });
  });

  test("an_interrupted_registry_removal_leaves_no_stale_row", async () => {
    // Review (codex): the native removal and the row's delete are one step; an interruption
    // between them left the row, and an approval then passed its root checks and orphaned a folder.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const removal = Effect.runFork(Effect.andThen(Effect.promise(() => gate), s.plugins.remove("team")));
    const native = s.native.registryRemove.bind(s.native);
    // The interruption lands as the native removal resolves, before the row is deleted.
    s.native.registryRemove = async (id: string) => {
      await native(id);
      removal.interruptUnsafe();
    };
    open();
    await Effect.runPromiseExit(Fiber.join(removal));
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect([s.tables.registry("team"), e?.code]).toEqual([undefined, "PLAN_MISMATCH"]);
    expect(consistent(s, "@acme/pack")).toBeUndefined();
  });

  test("a_refresh_waits_for_an_approval_in_progress", async () => {
    // Review (codex): a trusted refresh committed its advisories outside the lifecycle's lock, so a
    // disable could land between an approval's advisory lookup and its write. A refresh and what it
    // applies are one critical section now: its native step runs only once the approval is done.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    const lookup = s.native.revocations.bind(s.native);
    const refreshNative = s.native.registryRefresh.bind(s.native);
    let refresh: Promise<unknown> | undefined;
    let approvalDoneAtRefresh: boolean | undefined;
    s.native.registryRefresh = (id: string, human: boolean) => {
      approvalDoneAtRefresh ??= s.tables.plan(plan.planId) === undefined;
      return refreshNative(id, human);
    };
    s.native.revocations = (id: string, json: string) => {
      if (refresh === undefined) {
        f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
        refresh = run(s.plugins.refresh("team", CONSOLE));
      }
      return lookup(id, json);
    };
    const done = await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    await refresh;
    expect(approvalDoneAtRefresh).toBe(true);
    // Installed before the advisory existed, then revoked by the refresh that brought it.
    expect(done.plugin.version).toBe("1.0.0");
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
  });

  test("another_registry_named_by_the_person_warns", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const second = f.registry({ packages: ["@acme/pack@1.1.0"] });
    await run(s.plugins.add({ cfg: { id: "second", path: second.dir }, root: { kind: "sha256", sha256: second.rootSha256 } }, CONSOLE));
    await run(s.plugins.refresh("second", CONSOLE));
    await install(s, "@acme/pack", { registry: "team" });
    expect(s.tables.installedFull("@acme/pack")?.registryId).toBe("team");
    f.publish(s.reg, { packages: ["@acme/pack@1.0.5"] });
    const same = (await run(s.life.plan({ id: "@acme/pack", update: true, registry: "team" }, CONSOLE))).plan;
    expect(same.warnings?.map((w) => w.code) ?? []).not.toContain("registryChanged");
    const other = (await run(s.life.plan({ id: "@acme/pack", update: true, registry: "second" }, CONSOLE))).plan;
    expect(other.warnings?.map((w) => w.code)).toContain("registryChanged");
    expect(s.tables.plan(other.planId)?.rootSha256).toBe(second.rootSha256);
  });

  test("plan_made_under_the_old_root_is_refused_after_the_swap", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    await swapRegistry(s, f.registry({ packages: ["@acme/pack@1.0.0"] }));
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLAN_MISMATCH", "registry"]);
    expect(s.tables.installed()).toEqual([]);
    expect(f.storeDirs("@acme/pack")).toEqual([]);
  });

  test("rows_made_before_the_root_column_take_their_registrys_root", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    // The migration's backfill, as it ran on a row without the column.
    f.control.db.exec("UPDATE plugins SET rootSha256 = NULL");
    f.control.db.exec("UPDATE plugins SET rootSha256 = (SELECT r.rootSha256 FROM registries r WHERE r.id = plugins.registryId) WHERE registryId IS NOT NULL");
    expect(s.tables.installedFull("@acme/pack")?.rootSha256).toBe(s.reg.rootSha256);
    expect(s.tables.installedRootMatches("@acme/pack")).toBe(true);
  });
});

describe("M2: what non-human principals may cost", () => {
  test("agent_plan_leaves_nothing_staged", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const staging = join(f.serverData, "plugins", "staging");
    for (const maker of [AGENT, LOCAL, MCP]) {
      const { plan } = await run(s.life.plan({ id: "@acme/pack" }, maker));
      expect(plan.plugin.id).toBe("@acme/pack");
      expect(existsSync(join(staging, plan.planId))).toBe(false);
      expect(s.tables.plan(plan.planId)).toMatchObject({ unusable: true, human: false });
    }
    expect(readdirOrEmpty(staging)).toEqual([]);
  });

  test("open_plans_are_capped_per_principal", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    for (let i = 0; i < MAX_OPEN_PLANS; i++) await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    expect(await codeOf(s.life.plan({ id: "@acme/pack" }, CONSOLE))).toBe("TOO_MANY_PLANS");
    // Nobody else's plans count against it, and a refused one leaves no staging behind.
    await run(s.life.plan({ id: "@acme/pack" }, { kind: "device", id: "01device00000000000000000a", human: true, present: true }));
    expect(readdirOrEmpty(join(f.serverData, "plugins", "staging")).length).toBe(MAX_OPEN_PLANS + 1);
    // An agent is capped too, though its plans hold no files.
    for (let i = 0; i < MAX_OPEN_PLANS; i++) await run(s.life.plan({ id: "@acme/pack" }, AGENT));
    expect(await codeOf(s.life.plan({ id: "@acme/pack" }, AGENT))).toBe("TOO_MANY_PLANS");
    // Plans expire after ten minutes.
    f.now += 11 * MINUTE;
    await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    await run(s.life.plan({ id: "@acme/pack" }, AGENT));
  });

  /** Review M3 of Tasks 10 and 12: the maker gives a plan up, and only the maker. */
  test("plan_discard_is_the_makers_and_frees_the_slot", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const staging = join(f.serverData, "plugins", "staging");
    const plans: string[] = [];
    for (let i = 0; i < MAX_OPEN_PLANS; i++) plans.push((await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan.planId);
    expect(await codeOf(s.life.plan({ id: "@acme/pack" }, CONSOLE))).toBe("TOO_MANY_PLANS");
    // Anyone else, however privileged, gets the answer a missing plan gets (a plan id is not probed).
    const other = { kind: "device", id: "01device00000000000000000a", human: true, present: true };
    for (const stranger of [other, AGENT, LOCAL]) {
      expect(await codeOf(s.h["plugin.discard"]({ planId: plans[0]! }, as(stranger)))).toBe("PLAN_EXPIRED");
    }
    expect(s.tables.plan(plans[0]!)).toBeDefined();
    // The maker's discard deletes the row and the staged files, and a new plan fits.
    expect(await run(s.h["plugin.discard"]({ planId: plans[0]! }, as(CONSOLE)))).toEqual({ discarded: true });
    expect(s.tables.plan(plans[0]!)).toBeUndefined();
    expect(existsSync(join(staging, plans[0]!))).toBe(false);
    expect(readdirOrEmpty(staging).length).toBe(MAX_OPEN_PLANS - 1);
    expect(await codeOf(s.h["plugin.discard"]({ planId: plans[0]! }, as(CONSOLE)))).toBe("PLAN_EXPIRED");
    const again = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    // A discarded plan installs nothing; the digest of a live one still does.
    expect(await codeOf(s.life.install({ planId: plans[0]!, digest: again.digest }, CONSOLE))).toBe("PLAN_EXPIRED");
    // An agent gives up its own plans as well.
    const mine = (await run(s.life.plan({ id: "@acme/pack" }, AGENT))).plan.planId;
    expect(await run(s.h["plugin.discard"]({ planId: mine }, as(AGENT)))).toEqual({ discarded: true });
    expect(s.tables.plan(mine)).toBeUndefined();
  });

  /** #579: the owner's key from an agent's process is not the person, for the cap or a discard. */
  test("plans_from_an_agents_process_neither_fill_the_persons_cap_nor_discard_the_persons_plans", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const fromAgent = { ...CONSOLE, present: false };
    const viaAgent = { ...as(CONSOLE), origin: () => ({ session: "01agent000000000000000000a" }) };
    const person = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan.planId;
    // The agent's process fills a cap of its own, stored unusable; the person's stays open.
    const theirs: string[] = [];
    for (let i = 0; i < MAX_OPEN_PLANS; i++) theirs.push((await run(s.life.plan({ id: "@acme/pack" }, fromAgent))).plan.planId);
    expect(await codeOf(s.life.plan({ id: "@acme/pack" }, fromAgent))).toBe("TOO_MANY_PLANS");
    for (const id of theirs) expect(s.tables.plan(id)).toMatchObject({ byKind: "console", human: false, unusable: true });
    for (let i = 1; i < MAX_OPEN_PLANS; i++) await run(s.life.plan({ id: "@acme/pack" }, CONSOLE));
    expect(await codeOf(s.life.plan({ id: "@acme/pack" }, CONSOLE))).toBe("TOO_MANY_PLANS");
    // Through the handler: the same key from an agent's process cannot discard the person's plan,
    // and gets the answer a missing plan gets; it gives up its own.
    expect(await codeOf(s.h["plugin.discard"]({ planId: person }, viaAgent))).toBe("PLAN_EXPIRED");
    expect(s.tables.plan(person)).toBeDefined();
    expect(await run(s.h["plugin.discard"]({ planId: theirs[0]! }, viaAgent))).toEqual({ discarded: true });
    // The person may discard either.
    expect(await run(s.h["plugin.discard"]({ planId: theirs[1]! }, as(CONSOLE)))).toEqual({ discarded: true });
    expect(await run(s.h["plugin.discard"]({ planId: person }, as(CONSOLE)))).toEqual({ discarded: true });
  });

  test("suggestions_are_deduplicated_and_capped", async () => {
    const s = f.service();
    const items = new ReviewStore(f.control);
    const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
    const Q = "01bbbbbbbbbbbbbbbbbbbbbbbb";
    const first = await run(s.life.suggest({ id: "@acme/pack", reason: "once", projectId: P }, AGENT));
    const again = await run(s.life.suggest({ id: "@acme/pack", reason: "twice", projectId: P }, AGENT));
    expect(again).toEqual(first);
    expect(items.list(P, { kind: "pluginSuggestion" }).length).toBe(1);
    // The same plugin for another project, or from another principal, is another suggestion.
    await run(s.life.suggest({ id: "@acme/pack", reason: "x", projectId: Q }, AGENT));
    await run(s.life.suggest({ id: "@acme/pack", reason: "x", projectId: P }, MCP));
    expect(items.list(P, { kind: "pluginSuggestion" }).length + items.list(Q, { kind: "pluginSuggestion" }).length).toBe(3);
    for (let i = 1; i < MAX_SUGGESTIONS; i++) await run(s.life.suggest({ id: `@acme/pack-${i + 10}`, reason: "x", projectId: P }, AGENT));
    expect(await codeOf(s.life.suggest({ id: "@acme/one-more", reason: "x", projectId: P }, AGENT))).toBe("TOO_MANY_SUGGESTIONS");
    await run(s.life.suggest({ id: "@acme/one-more", reason: "x", projectId: Q }, AGENT));
  });
});

describe("M3: an advisory between plan and install", () => {
  test("disable_advisory_after_the_plan_revokes_the_install", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    expect(plan.warnings ?? []).toEqual([]);
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    // Anyone's refresh brings the advisory in; nothing is installed yet to revoke.
    await run(s.h["registry.refresh"]({ id: "team" }, as(AGENT, ["plugin.read"])));
    const done = await run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(done.plugin).toMatchObject({ id: "@acme/pack", version: "1.0.0", enabled: false, state: "revoked" });
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false, state: "revoked" });
    expect(await codeOf(s.life.enable("@acme/pack"))).toBe("PLUGIN_REVOKED");
  });
});

describe("L2: no server paths for anyone but a person", () => {
  // A path inside JSON text has its backslashes escaped (Windows), so each path is also looked
  // for in its JSON form and with forward slashes.
  const forms = (p: string) => [p, JSON.stringify(p).slice(1, -1), p.replaceAll("\\", "/")];
  const leaks = (text: string, s: Setup) => [s.reg.dir, f.serverData, f.tmp].filter((p) => forms(p).some((x) => text.includes(x)));

  /** A registry whose config is corrupt: fin-registry's errors name its file, under the server data. */
  const corrupt = async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    writeFileSync(join(f.serverData, "plugins", "registries", "team", "registry.json"), "{ not json");
    return s;
  };

  test("errors_name_no_location_for_non_humans", async () => {
    const s = await corrupt();
    const calls = (by: Parameters<typeof as>[0]) => ({
      refresh: s.h["registry.refresh"]({ id: "team" }, as(by, ["plugin.read"])),
      status: s.h["registry.status"]({ id: "team" }, as(by, ["plugin.read"])),
      plan: s.h["plugin.plan"]({ id: "@acme/pack", registry: "team" }, as(by, ["plugin.read"])),
    });
    // The person gets the error as it is: the file.
    for (const [name, call] of Object.entries(calls(CONSOLE))) {
      const e = await failure(call);
      expect(e?.code, name).toBe("REGISTRY_INVALID");
      expect(leaks(JSON.stringify(e), s), name).not.toEqual([]);
    }
    for (const who of [LOCAL, AGENT, MCP]) {
      for (const [name, call] of Object.entries(calls(who))) {
        const e = await failure(call);
        expect(e?.code, `${who.kind} ${name}`).toBe("REGISTRY_INVALID");
        expect(leaks(JSON.stringify(e), s), `${who.kind} ${name}`).toEqual([]);
        expect(e?.message).toMatch(/shown only to the server's owner/);
      }
      const all = await run(s.h["registry.refresh"]({}, as(who, ["plugin.read"])));
      expect(leaks(JSON.stringify(all), s), `${who.kind}: all`).toEqual([]);
    }
  });

  test("scrub_keeps_what_names_no_location", () => {
    const e = scrubParts({ code: "IO_ERROR", message: "open /srv/finisher/plugins/store/x: denied", details: { path: "/srv/x", reason: "denied", nested: { dir: "C:\\data\\x", n: 3 }, id: "@acme/pack" }, fix: "see C:\\data\\x" });
    expect(e.details).toEqual({ reason: "denied", nested: { n: 3 }, id: "@acme/pack" });
    expect(e.fix).toBeUndefined();
    expect(e.message).toMatch(/^IO_ERROR: /);
    const plain = scrubParts({ code: "PLUGIN_NOT_FOUND", message: "no registry lists @acme/pack", details: { id: "@acme/pack" }, fix: "Check the id" });
    expect(plain).toEqual({ code: "PLUGIN_NOT_FOUND", message: "no registry lists @acme/pack", details: { id: "@acme/pack" }, fix: "Check the id" });
  });

  test("scrub_keeps_a_nested_errors_message_with_the_scrubbed_words", () => {
    const at = "alias x of command y is already a name at /contributes/commands/0/name";
    const e = scrubParts({ code: "PLUGIN_MANIFEST_INVALID", message: "2 problems", details: { errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: at, details: { reason: "aliasTaken" } }, { code: "PACKAGE_UNSAFE", message: "a link", details: {} }] } });
    expect(e.details).toEqual({ errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: expect.stringMatching(/^PLUGIN_MANIFEST_INVALID: /), details: { reason: "aliasTaken" } }, { code: "PACKAGE_UNSAFE", message: "a link", details: {} }] });
  });

  test("a_corrupt_registry_is_listed_without_its_location", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const file = join(f.serverData, "plugins", "registries", "team", "registry.json");
    expect(existsSync(file)).toBe(true);
    writeFileSync(file, "{ not json");
    const person = await run(s.h["registry.list"]({}, as(CONSOLE)));
    expect(person.problems.map((p) => p.id)).toEqual(["team"]);
    for (const who of [LOCAL, AGENT, MCP]) {
      const list = await run(s.h["registry.list"]({}, as(who, ["plugin.read"])));
      expect(list.problems.map((p) => [p.id, p.code]), who.kind).toEqual(person.problems.map((p) => [p.id, p.code]));
      expect(leaks(JSON.stringify(list), s), who.kind).toEqual([]);
    }
    expect(leaks(JSON.stringify(person), s).length).toBeGreaterThan(0);
  });
});

describe("L3 and L4: the store and the rows agree", () => {
  const dataDir = (id: string) => join(f.serverData, "plugins", "data", id.slice(0, id.indexOf("/")), id.slice(id.indexOf("/") + 1), "_");

  test("purge_removes_data_when_the_store_folder_is_gone", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    mkdirSync(dataDir("@acme/pack"), { recursive: true });
    writeFileSync(join(dataDir("@acme/pack"), "state.json"), "{}");
    rmSync(join(f.serverData, "plugins", "store", "@acme"), { recursive: true });
    await run(s.life.remove("@acme/pack", true));
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
    expect(existsSync(dataDir("@acme/pack"))).toBe(false);
  });

  test("an_orphan_folder_goes_at_start_and_stops_taking_font_ids", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/fonts", version: "1.0.0", fonts: ["shared-sans"] }, { id: "@beta/fonts", version: "1.0.0", fonts: ["shared-sans"] }] });
    await install(s, "@acme/fonts");
    // A crash between placing the version and writing its row.
    f.control.db.exec("DELETE FROM plugins; DELETE FROM plugin_grants");
    expect(f.storeDirs("@acme/fonts").length).toBe(1);
    expect((await failure(s.life.plan({ id: "@beta/fonts" }, CONSOLE)))?.details).toMatchObject({ reason: "catalogIdTaken" });
    await run(s.plugins.reconcileStore());
    expect(f.storeDirs("@acme/fonts")).toEqual([]);
    await run(s.life.plan({ id: "@beta/fonts" }, CONSOLE));
  });

  test("a_row_without_its_folder_is_disabled_and_listed", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0", "@acme/other@1.0.0"] });
    await install(s, "@acme/pack");
    await install(s, "@acme/other");
    rmSync(join(f.serverData, "plugins", "store", "@acme", "pack"), { recursive: true });
    await run(s.plugins.reconcileStore());
    expect(s.plugins.problems()).toEqual([{ id: "@acme/pack", version: "1.0.0", reason: "storeMissing" }]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false, state: "disabled" });
    expect(s.tables.installedOne("@acme/other")).toMatchObject({ enabled: true, state: "active" });
    expect((await run(s.h["plugin.list"]())).problems).toEqual(s.plugins.problems());
    // It can still be removed.
    await run(s.life.remove("@acme/pack", false));
    expect(s.tables.installedOne("@acme/pack")).toBeUndefined();
  });

  // Owner decision OD2 (2026-11-17): deleting a store folder must not be a way to lift a guard.
  const GUARD = code("@acme/guard", "1.0.0", [{ perm: "project:read" }, { perm: "hooks:observe", hooks: ["SessionEnd", "PreMerge"] }]);
  const WATCH = code("@acme/watch", "1.0.0", [{ perm: "project:read" }, { perm: "hooks:observe", hooks: ["SessionEnd", "PostCommand"] }]);
  const enable = (s: Setup, id: string) => s.tables.setState(id, true, "active", f.now);
  const storeOf = (id: string) => join(f.serverData, "plugins", "store", ...id.split("/"));
  /** Plans `id` (at `version`) as the owner and installs it, its third-party code accepted. */
  const installCode = async (s: Setup, id: string, version?: string) => {
    const plan = (await run(s.life.plan({ id, ...(version === undefined ? {} : { version }) }, CONSOLE))).plan;
    return run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
  };

  test("store_missing_guard_plugin_stays_enabled_and_listed (#192): a plugin granted a blocking event stays enabled; one without is disabled; each is listed and noticed", async () => {
    const s = await f.setup({ packages: [GUARD, WATCH] });
    for (const id of ["@acme/guard", "@acme/watch"]) {
      await installCode(s, id);
      enable(s, id);
      rmSync(storeOf(id), { recursive: true });
    }
    const notices = await run(s.plugins.reconcileStore());
    expect(s.plugins.problems()).toEqual([
      { id: "@acme/guard", version: "1.0.0", reason: "storeMissing" },
      { id: "@acme/watch", version: "1.0.0", reason: "storeMissing" },
    ]);
    // Never silently disabled: its blocking hooks keep failing closed (`plugins/host/hooks.ts`).
    expect(s.tables.installedOne("@acme/guard")).toMatchObject({ enabled: true, state: "active" });
    expect(s.tables.installedOne("@acme/watch")).toMatchObject({ enabled: false, state: "disabled" });
    expect(notices).toHaveLength(2);
    expect(notices[0]).toContain("@acme/guard 1.0.0: plugin files missing: reinstall");
    expect(notices[0]).toContain("stays enabled");
    expect(notices[0]).toContain("finisherd plugin install @acme/guard@1.0.0");
    expect(notices[1]).toContain("@acme/watch 1.0.0: plugin files missing: reinstall");
    expect(notices[1]).toContain("disabled");
    // A disabled guard is not kept on: a person's disable stands.
    s.tables.setState("@acme/guard", false, "disabled", f.now);
    await run(s.plugins.reconcileStore());
    expect(s.tables.installedOne("@acme/guard")).toMatchObject({ enabled: false, state: "disabled" });
  });

  test("reinstall_restores_a_missing_store_folder (#192): the same version installs again, kept enabled, and the problem goes", async () => {
    const stops: Array<[string, unknown]> = [];
    const host = { stop: (id: string, o?: unknown) => Effect.sync(() => void stops.push([id, o])), enabled: () => {}, confined: () => false };
    const s = await f.setup({ packages: [GUARD] }, { host });
    await installCode(s, "@acme/guard");
    enable(s, "@acme/guard");
    // With its folder in place, the same version is installed already.
    expect(await codeOf(s.life.plan({ id: "@acme/guard", version: "1.0.0" }, CONSOLE))).toBe("PLUGIN_ALREADY_INSTALLED");
    rmSync(storeOf("@acme/guard"), { recursive: true });
    await run(s.plugins.reconcileStore());
    // Without a version named, nothing changes: the fix names the exact one.
    expect(await codeOf(s.life.plan({ id: "@acme/guard" }, CONSOLE))).toBe("PLUGIN_ALREADY_INSTALLED");
    await installCode(s, "@acme/guard", "1.0.0");
    // Processes started from the folder that went are stopped, not drained.
    expect(stops).toEqual([["@acme/guard", { version: "1.0.0", drain: false }]]);
    expect(f.storeDirs("@acme/guard")).toHaveLength(1);
    expect(s.tables.installedOne("@acme/guard")).toMatchObject({ version: "1.0.0", enabled: true, state: "active" });
    expect(s.tables.grants("@acme/guard")).toHaveLength(2);
    await run(s.plugins.reconcileStore());
    expect(s.plugins.problems()).toEqual([]);
  });

  test("refill_with_other_bytes_is_refused (#192 review): the same version with another tree does not replace the approved package", async () => {
    const s = await f.setup({ packages: [GUARD] });
    await installCode(s, "@acme/guard");
    enable(s, "@acme/guard");
    rmSync(storeOf("@acme/guard"), { recursive: true });
    // Another registry under the same id lists 1.0.0 with other bytes (one more permission).
    await swapRegistry(s, f.registry({ packages: [code("@acme/guard", "1.0.0", [{ perm: "project:read" }, { perm: "hooks:observe", hooks: ["SessionEnd", "PreMerge", "PreCommand"] }])] }));
    const e = await failure(s.life.plan({ id: "@acme/guard", version: "1.0.0", registry: "team" }, CONSOLE));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["PLUGIN_ALREADY_INSTALLED", "treeChanged"]);
    expect(e?.fix).toContain("finisherd plugin remove @acme/guard");
    // Nothing changed: no folder, the row as it was, no plan left.
    expect(f.storeDirs("@acme/guard")).toEqual([]);
    expect(s.tables.installedOne("@acme/guard")).toMatchObject({ version: "1.0.0", enabled: true, state: "active" });
    expect(f.control.db.prepare("SELECT COUNT(*) AS n FROM plugin_plans").get()).toEqual({ n: 0 });
  });

  test("corrupt_grant_fails_closed_at_start (#192 review): a grant row that does not parse counts as guarding and does not stop the check", async () => {
    const s = await f.setup({ packages: [WATCH] });
    await installCode(s, "@acme/watch");
    enable(s, "@acme/watch");
    f.control.db.prepare("UPDATE plugin_grants SET permission = '{not json' WHERE pluginId = ?").run("@acme/watch");
    rmSync(storeOf("@acme/watch"), { recursive: true });
    await run(s.plugins.reconcileStore());
    expect(s.tables.installedOne("@acme/watch")).toMatchObject({ enabled: true, state: "active" });
  });
});

describe("L5: audit details", () => {
  test("automatic_updates_say_so_and_failed_installs_name_their_plan", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack", { autoUpdate: true });
    f.publish(s.reg, { packages: ["@acme/pack@1.1.0"] });
    await run(s.h["registry.refresh"]({}, as(CONSOLE)));
    const update = s.rows().find((r) => r.kind === "plugin.update");
    expect(update?.details).toMatchObject({ pluginId: "@acme/pack", version: "1.1.0", auto: true });
    f.publish(s.reg, { packages: ["@acme/tool@1.0.0"] });
    await run(s.plugins.refresh("team", CONSOLE));
    const plan = (await run(s.life.plan({ id: "@acme/tool" }, CONSOLE))).plan;
    await failure(s.h["plugin.install"]({ planId: plan.planId, digest: "0".repeat(64) }, as(CONSOLE)));
    const failed = s.rows().filter((r) => r.kind === "plugin.install" && r.outcome !== "ok");
    expect(failed.at(-1)?.details).toEqual({ code: "PLAN_MISMATCH", planId: plan.planId, pluginId: "@acme/tool" });
    expect(s.audit.failures()).toBe(0);
  });
});

describe("L6: the lifecycle lock and its rollbacks", () => {
  test("a_failed_row_transaction_takes_the_placed_version_back", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const plan = (await run(s.life.plan({ id: "@acme/pack" }, CONSOLE))).plan;
    const before = f.snapshot();
    const tx = vi.spyOn(s.tables.store, "tx").mockImplementationOnce(() => {
      throw new Error("disk full");
    });
    const e = await failure(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
    expect(tx).toHaveBeenCalledTimes(1);
    expect(e?.code).toBe("INTERNAL");
    expect(f.snapshot()).toEqual(before);
    expect(f.storeDirs("@acme/pack")).toEqual([]);
    // Nothing is stuck: a new plan installs.
    await install(s, "@acme/pack");
    expect(f.storeDirs("@acme/pack").length).toBe(1);
    tx.mockRestore();
  });

  test("install_remove_and_refresh_interleave_under_the_lock", async () => {
    const s = await f.setup({ packages: ["@acme/alpha@1.0.0", "@acme/beta@1.0.0", "@acme/gamma@1.0.0"] });
    await install(s, "@acme/alpha");
    const pb = (await run(s.life.plan({ id: "@acme/beta" }, CONSOLE))).plan;
    const pc = (await run(s.life.plan({ id: "@acme/gamma" }, CONSOLE))).plan;
    f.publish(s.reg, { advisories: [advisory("@acme/gamma", "1.0.0")] });
    const act: Array<Effect.Effect<unknown, FinError>> = [
      s.life.install({ planId: pb.planId, digest: pb.digest }, CONSOLE),
      s.life.install({ planId: pb.planId, digest: pb.digest }, CONSOLE),
      s.life.remove("@acme/alpha", false),
      s.life.install({ planId: pc.planId, digest: pc.digest }, CONSOLE),
      s.plugins.refresh("team", CONSOLE),
      // What a refresh applies, without the registry step (once `afterRefresh`).
      s.life.refreshApplying("team", CONSOLE, Effect.succeed({ kind: "refreshed" })),
    ];
    const exits = await Promise.all(act.map((e) => Effect.runPromiseExit(e)));
    const codes = exits.map((x) => (Exit.isSuccess(x) ? "ok" : ((Exit.findErrorOption(x) as { value?: { code?: string } }).value?.code ?? "failed")));
    expect(codes.filter((c) => c === "ok").length).toBeGreaterThanOrEqual(4);
    // Exactly one of the two installs of the same plan won; the other found it used up.
    const dup = [codes[0], codes[1]].sort();
    expect(dup).toEqual(["PLAN_EXPIRED", "ok"]);
    expect(s.tables.installed().map((p) => p.id)).toEqual(["@acme/beta", "@acme/gamma"]);
    expect(f.storeDirs("@acme/alpha")).toEqual([]);
    expect(f.storeDirs("@acme/beta").length).toBe(1);
    expect(f.storeDirs("@acme/gamma").length).toBe(1);
    // The advisory for c landed before or after its install: either way c ends up revoked.
    expect(s.tables.installedOne("@acme/gamma")).toMatchObject({ enabled: false, state: "revoked" });
    // Rows and folders agree.
    await run(s.plugins.reconcileStore());
    expect(s.plugins.problems()).toEqual([]);
    expect(f.storeDirs("@acme/alpha")).toEqual([]);
    expect(f.snapshot().grants).toEqual([]);
  });
});

// Review (codex): a refresh commits the registry's trusted metadata natively, then the host
// applies its disable advisories. A disconnect between the two, or a failure after the commit,
// left a signed disable unapplied and the plugin active. The advisories in the trusted metadata
// are applied by one idempotent step: with the refresh, uninterruptibly; at start; and before
// every approval and enable.
describe("a signed disable is applied whatever interrupts its refresh", () => {
  const revokedRows = (s: Setup) => s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => r.details.pluginId);

  test("a_refresh_interrupted_after_its_native_commit_still_revokes", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const refresh = Effect.runFork(Effect.andThen(Effect.promise(() => gate), s.h["registry.refresh"]({ id: "team" }, as(CONSOLE))));
    const native = s.native.registryRefresh.bind(s.native);
    // The client goes as the native refresh returns: the metadata is committed, nothing after it ran.
    s.native.registryRefresh = async (id: string, human: boolean) => {
      const r = await native(id, human);
      refresh.interruptUnsafe();
      return r;
    };
    open();
    await Effect.runPromiseExit(Fiber.join(refresh));
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
    // Its audit row is written in the same step, as the person's who refreshed (review, codex).
    expect(s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => [r.principalKind, r.details.pluginId])).toEqual([["console", "@acme/pack"]]);
  });

  test("a_failure_after_the_native_commit_still_revokes", async () => {
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    const native = s.native.registryRefresh.bind(s.native);
    // The trusted metadata is committed; writing the trust state after it fails.
    s.native.registryRefresh = async (id: string, human: boolean) => {
      await native(id, human);
      throw new Error("the trust state could not be written");
    };
    expect(Exit.isFailure(await Effect.runPromiseExit(s.plugins.refresh("team", CONSOLE)))).toBe(true);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
    // The lock was given back: the next lifecycle step runs.
    s.native.registryRefresh = native;
    expect((await run(s.life.disable("@acme/pack"))).enabled).toBe(false);
  });

  test("a_refresh_revokes_the_rows_of_every_registry_on_its_root", async () => {
    // Review (codex): two registry ids may share one root's trusted metadata; refreshing one
    // applies its advisories to the other's rows too.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await run(s.plugins.add({ cfg: { id: "mirror", path: s.reg.dir }, root: { kind: "sha256", sha256: s.reg.rootSha256 } }, CONSOLE));
    await run(s.plugins.refresh("mirror", CONSOLE));
    await install(s, "@acme/pack", { registry: "mirror" });
    expect(s.tables.installedOne("@acme/pack")?.registryId).toBe("mirror");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    await run(s.plugins.refresh("team", CONSOLE));
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
  });

  test("an_enable_is_refused_when_its_registrys_advisories_cannot_be_read", async () => {
    // Review (codex): another registry's unreadable metadata is left to the next run, but the
    // plugin's own registry must be read before it is switched on.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.life.disable("@acme/pack"));
    const lookup = s.native.revocations.bind(s.native);
    // Its trust store's lock is held elsewhere past the wait (`STORE_LOCK_WAIT`, fin-registry's own test).
    s.native.revocations = async () => {
      throw Object.assign(new Error("lock: another refresh of this registry has held it for 30 s"), { code: "IO_ERROR", details: { op: "lock", reason: "timedOut" }, finNode: true });
    };
    const e = await failure(s.life.enable("@acme/pack"));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["IO_ERROR", "timedOut"]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false });
    s.native.revocations = lookup;
    expect((await run(s.life.enable("@acme/pack"))).enabled).toBe(true);
  });

  test("a_queued_job_of_a_plugin_revoked_while_down_is_refused_at_start", async () => {
    // Review (codex): the engine recovers and dispatches queued jobs at start; the advisories a
    // previous process left unapplied are applied before it (`applyAdvisoriesAtStart`, run by
    // `pluginWiring`, which `server.ts` builds before the job engine).
    const s = await f.setup({ packages: [code("@acme/tool", "1.0.0")] });
    const plan = (await run(s.life.plan({ id: "@acme/tool" }, CONSOLE))).plan;
    await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    f.publish(s.reg, { advisories: [advisory("@acme/tool", "1.0.0")] });
    await s.native.registryRefresh("team", true);
    const job = { id: "j", via: { plugin: "@acme/tool@1.0.0" }, owner: { kind: "local", id: "local" } } as unknown as JobView;
    const tables = new PluginTables(f.control);
    // (This fixture runs no code plugins, so the job is refused anyway; not as revoked yet.)
    expect(jobRow((id) => tables.installedFull(id), job)).not.toMatchObject({ error: { code: "PLUGIN_REVOKED" } });
    await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
    expect(jobRow((id) => tables.installedFull(id), job)).toMatchObject({ error: { code: "PLUGIN_REVOKED" } });
    expect(f.control.db.prepare("SELECT principalKind, principalId FROM audit WHERE kind = 'plugin.revoke'").all()).toEqual([{ principalKind: "system", principalId: "advisories" }]);
  });

  test("an_enable_is_refused_when_its_trusted_generation_is_incomplete", async () => {
    // Review (codex): a committed generation without its targets file read as "no advisories".
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.life.disable("@acme/pack"));
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    const gen = readdirOrEmpty(trust).find((n) => n.startsWith("gen-"))!;
    rmSync(join(trust, gen, "targets.json"));
    const e = await failure(s.life.enable("@acme/pack"));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["REGISTRY_INVALID", "trustStore"]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false });
  });

  test("a_registry_unread_at_start_holds_its_plugins_jobs_until_a_sweep_reads_it", async () => {
    // Review (codex): a registry whose metadata could not be read at start may hold a disable
    // nobody applied; its plugins' jobs wait (a retryable refusal), other registries' run.
    const host = { stop: () => Effect.void, enabled: () => undefined, confined: () => false };
    const s = await f.setup({ packages: [code("@acme/tool", "1.0.0")] }, { host });
    const other = f.registry({ packages: [code("@acme/spare", "1.0.0")] });
    await run(s.plugins.add({ cfg: { id: "other", path: other.dir }, root: { kind: "sha256", sha256: other.rootSha256 } }, CONSOLE));
    await run(s.plugins.refresh("other", CONSOLE));
    for (const [id, registry] of [["@acme/tool", "team"], ["@acme/spare", "other"]] as const) {
      const plan = (await run(s.life.plan({ id, registry }, CONSOLE))).plan;
      await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
      await run(s.life.enable(id));
    }
    const lookup = s.native.revocations.bind(s.native);
    // At start, `team`'s trust store is held past the wait.
    s.native.revocations = async (id: string, json: string) => {
      if (id === "team") throw Object.assign(new Error("lock: held for 30 s"), { code: "IO_ERROR", details: { op: "lock", reason: "timedOut" }, finNode: true });
      return lookup(id, json);
    };
    const tables = new PluginTables(f.control);
    await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
    const held = advisoriesHold(tables);
    // Every job has an owner (here a person's): the stage hold reads it (8J Task 4).
    const job = (plugin: string) => ({ id: "j", via: { plugin: `${plugin}@1.0.0` }, owner: { kind: "local", id: "local" } }) as unknown as JobView;
    expect(held(tables.installedFull("@acme/tool")!)).toMatchObject({ code: "PLUGIN_RUNTIME_UNAVAILABLE", details: { plugin: "@acme/tool", reason: "advisoriesUnread" } });
    expect(held(tables.installedFull("@acme/spare")!)).toBeUndefined();
    expect(jobRow((id) => tables.installedFull(id), job("@acme/tool"), undefined, undefined, undefined, held)).toMatchObject({ error: { code: "PLUGIN_RUNTIME_UNAVAILABLE" } });
    expect("row" in jobRow((id) => tables.installedFull(id), job("@acme/spare"), undefined, undefined, undefined, held)).toBe(true);
    // A later sweep that reads it lets them run again.
    s.native.revocations = lookup;
    await run(s.plugins.applyAdvisories());
    expect(held(tables.installedFull("@acme/tool")!)).toBeUndefined();
  });

  /**
   * A start whose sweep cannot read `unreadable` (their trust stores held past the wait); after it
   * only `still` stay unreadable, until `readable()`.
   */
  async function startWithout(s: Setup, unreadable: ReadonlyArray<string>, still: ReadonlyArray<string> = []) {
    const lookup = s.native.revocations.bind(s.native);
    let failing = unreadable;
    s.native.revocations = async (id: string, json: string) => {
      if (failing.includes(id)) throw Object.assign(new Error("lock: held for 30 s"), { code: "IO_ERROR", details: { op: "lock", reason: "timedOut" }, finNode: true });
      return lookup(id, json);
    };
    const tables = new PluginTables(f.control);
    await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
    failing = still;
    return { tables, held: advisoriesHold(tables), readable: () => (s.native.revocations = lookup) };
  }

  test("a_generation_missing_a_delegated_role_refuses_and_holds", async () => {
    // Fable ruling on #877: a role file missing from the generation `current` names read as a
    // publisher with no targets, so no advisories. It is an error: an enable is refused, and at
    // start the root's jobs are held.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.life.disable("@acme/pack"));
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    const gen = readdirOrEmpty(trust).find((n) => n.startsWith("gen-"))!;
    const roles = readdirOrEmpty(join(trust, gen, "roles"));
    expect(roles.length).toBeGreaterThan(0);
    for (const r of roles) rmSync(join(trust, gen, "roles", r));
    const e = await failure(s.life.enable("@acme/pack"));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["REGISTRY_INVALID", "trustStore"]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false });
    const tables = new PluginTables(f.control);
    await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
    expect(advisoriesHold(tables)(tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
  });

  // Review (codex): a fast-forward recovery's generation (no timestamp or snapshot) skipped the
  // completeness check. Every committed generation has `targets.json` and every role it delegates:
  // missing either, an enable is refused and, at start, the root's jobs are held.
  for (const missing of ["roles", "targets.json"]) {
    test(`a_recovery_generation_missing_${missing === "roles" ? "a_role" : "its_targets"}_refuses_and_holds`, async () => {
      const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
      await install(s, "@acme/pack");
      await run(s.life.disable("@acme/pack"));
      const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
      const gen = join(trust, `gen-${readFileSync(join(trust, "current"), "utf8").trim()}`);
      for (const name of ["timestamp.json", "snapshot.json", missing]) rmSync(join(gen, name), { recursive: true });
      const e = await failure(s.life.enable("@acme/pack"));
      expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["REGISTRY_INVALID", "trustStore"]);
      expect(s.tables.installedOne("@acme/pack")).toMatchObject({ enabled: false });
      const tables = new PluginTables(f.control);
      await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
      expect(advisoriesHold(tables)(tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    });
  }

  test("an_empty_recovery_generation_is_refused_until_a_refresh_repairs_it", async () => {
    // An older build's recovery committed an empty generation on a first refresh: an enable is
    // refused until a refresh, which reads it as a fresh store, repairs it (approved scope).
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.life.disable("@acme/pack"));
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    mkdirSync(join(trust, "gen-99", "roles"), { recursive: true });
    writeFileSync(join(trust, "current"), "99");
    const e = await failure(s.life.enable("@acme/pack"));
    expect([e?.code, (e?.details as { reason?: string }).reason]).toEqual(["REGISTRY_INVALID", "trustStore"]);
    await run(s.plugins.refresh("team", CONSOLE));
    expect((await run(s.life.enable("@acme/pack"))).enabled).toBe(true);
  });

  test("a_refresh_of_every_registry_repairs_an_empty_recovery_generation", async () => {
    // Review (codex): the repair was reachable only by naming the registry; refresh-all built
    // its list from the readable registries, and an empty generation is a listing problem.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await run(s.life.disable("@acme/pack"));
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    mkdirSync(join(trust, "gen-99", "roles"), { recursive: true });
    writeFileSync(join(trust, "current"), "99");
    expect((await run(s.plugins.registries())).problems.map((p) => p.id)).toEqual(["team"]);
    const r = await run(s.plugins.refresh(undefined, CONSOLE));
    expect(r.results.map((x) => [x.id, x.kind])).toEqual([["team", "refreshed"]]);
    expect((await run(s.plugins.registries())).problems).toEqual([]);
    expect((await run(s.life.enable("@acme/pack"))).enabled).toBe(true);
  });

  test("a_repair_that_fails_after_its_commit_reports_both_the_failure_and_the_revocation", async () => {
    // Review (codex): refresh-all dropped a repair candidate's failed refresh, and with it the
    // revocations its sweep applied. A legacy empty generation whose refresh commits a disable and
    // then fails writing its state reports both.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    mkdirSync(join(trust, "gen-99", "roles"), { recursive: true });
    writeFileSync(join(trust, "current"), "99");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    const native = s.native.registryRefresh.bind(s.native);
    s.native.registryRefresh = async (id: string, human: boolean) => {
      await native(id, human);
      throw new Error("the trust state could not be written");
    };
    const r = await run(s.plugins.refresh(undefined, CONSOLE));
    expect(r.results.map((x) => [x.id, x.kind])).toEqual([["team", "failed"]]);
    expect(r.applied.revocations.map((v) => v.id)).toEqual(["@acme/pack"]);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
  });

  test("a_refresh_of_every_registry_tries_only_an_empty_generation", async () => {
    // Only the empty-generation condition makes a listing problem a repair candidate: a store
    // with a partial generation (or any other invalid one) is left alone, as before.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    const trust = join(f.serverData, "plugins", "trust", s.reg.rootSha256);
    const gen = join(trust, `gen-${readFileSync(join(trust, "current"), "utf8").trim()}`);
    rmSync(join(gen, "targets.json"));
    const tried: string[] = [];
    const native = s.native.registryRefresh.bind(s.native);
    s.native.registryRefresh = (id: string, human: boolean) => {
      tried.push(id);
      return native(id, human);
    };
    const r = await run(s.plugins.refresh(undefined, CONSOLE));
    expect([tried, r.results]).toEqual([[], []]);
  });

  test("removing_a_held_registry_ends_its_hold", async () => {
    // Review (codex): a hold outlived its registry and blocked its plugins' jobs for ever. It goes
    // with the registry; the plugins installed from it then follow the removal rules: they stay
    // installed and run, no registry's advisories apply to them (none trusts their root), and an
    // update needs a person's plan naming a registry.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const { tables, held } = await startWithout(s, ["team"]);
    expect(held(tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    await run(s.plugins.remove("team"));
    expect(held(tables.installedFull("@acme/pack")!)).toBeUndefined();
  });

  test("a_reused_id_on_another_root_never_clears_the_old_roots_hold", async () => {
    // Holds are the root's, not the id's: re-adding `team` on another root and reading it says
    // nothing of the old root's advisories, so the rows verified under it stay held while a
    // registry still trusts that root (`mirror`), until a sweep reads that root.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await run(s.plugins.add({ cfg: { id: "mirror", path: s.reg.dir }, root: { kind: "sha256", sha256: s.reg.rootSha256 } }, CONSOLE));
    await install(s, "@acme/pack", { registry: "team" });
    const { tables, held, readable } = await startWithout(s, ["team", "mirror"], ["mirror"]);
    await swapRegistry(s, f.registry({ packages: ["@acme/pack@2.0.0"] }));
    await run(s.plugins.applyAdvisories());
    expect(held(tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    // The rule that ends it: a sweep that reads the old root (through `mirror`).
    readable();
    await run(s.plugins.refresh("mirror", CONSOLE));
    expect(held(tables.installedFull("@acme/pack")!)).toBeUndefined();
  });

  test("a_failing_audit_insert_leaves_the_revocation_for_the_next_sweep", async () => {
    // Review (codex): the audit swallowed a failed insert, so a revocation committed unaudited.
    // The state change and its audit row commit together or not at all.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    const strict = s.audit.appendStrict.bind(s.audit);
    s.audit.appendStrict = () => {
      throw new Error("database or disk is full");
    };
    // The refresh does not report success, and the root's jobs are held until a sweep applies it
    // (review, codex): the revocation is known and unrecorded.
    const exit = await Effect.runPromiseExit(s.plugins.refresh("team", CONSOLE));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "active", enabled: true });
    expect(s.rows().filter((r) => r.kind === "plugin.revoke")).toEqual([]);
    expect(advisoriesHold(s.tables)(s.tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    // The next sweep applies it, audited.
    s.audit.appendStrict = strict;
    await run(s.plugins.applyAdvisories());
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
    expect(s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => r.details.pluginId)).toEqual(["@acme/pack"]);
    expect(advisoriesHold(s.tables)(s.tables.installedFull("@acme/pack")!)).toBeUndefined();
  });

  test("a_failed_write_for_one_root_does_not_stop_the_others", async () => {
    // Review (codex): the sweep returned at the first root whose revocations could not be
    // recorded, so a later root's signed disable stayed unapplied. Every root is swept; each
    // failed one is held; the first write error is the step's, at the end.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    const other = f.registry({ packages: ["@acme/spare@1.0.0"] });
    await run(s.plugins.add({ cfg: { id: "other", path: other.dir }, root: { kind: "sha256", sha256: other.rootSha256 } }, CONSOLE));
    await run(s.plugins.refresh("other", CONSOLE));
    await install(s, "@acme/spare", { registry: "other" });
    // `other` comes first in the sweep, and its revocation cannot be recorded.
    // Its trusted metadata carries a disable that is not applied yet (the native step alone).
    f.publish(other, { advisories: [advisory("@acme/spare", "1.0.0")] });
    await s.native.registryRefresh("other", true);
    const strict = s.audit.appendStrict.bind(s.audit);
    s.audit.appendStrict = (e) => {
      if ((e.details as { registryId?: string } | undefined)?.registryId === "other") throw new Error("database or disk is full");
      strict(e);
    };
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    expect(Exit.isFailure(await Effect.runPromiseExit(s.plugins.refresh("team", CONSOLE)))).toBe(true);
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "revoked", enabled: false });
    expect(s.tables.installedOne("@acme/spare")).toMatchObject({ state: "active" });
    const held = advisoriesHold(s.tables);
    expect(held(s.tables.installedFull("@acme/spare")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    expect(held(s.tables.installedFull("@acme/pack")!)).toBeUndefined();
  });

  test("a_database_refusing_both_writes_still_holds_the_root_in_this_process", async () => {
    // Fable ruling on #877: the revocation's write and the hold's row both fail. The root is held
    // in memory for this process (the start sweep derives it again), and the step fails with the
    // revocation's own error, not a defect from the hold's write.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    s.audit.appendStrict = () => {
      throw Object.assign(new Error("database or disk is full"), { code: "IO_ERROR", details: { op: "write" }, finNode: true });
    };
    const db = s.tables.store.db;
    const prepare = db.prepare.bind(db);
    db.prepare = ((sql: string) => {
      if (sql.startsWith("INSERT INTO meta") && sql.includes("'1'")) throw new Error("database or disk is full");
      return prepare(sql);
    }) as typeof db.prepare;
    const e = await failure(s.plugins.refresh("team", CONSOLE));
    db.prepare = prepare;
    expect(e?.code).toBe("IO_ERROR");
    expect(s.tables.installedOne("@acme/pack")).toMatchObject({ state: "active" });
    expect(advisoriesHold(s.tables)(s.tables.installedFull("@acme/pack")!)?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
  });

  test("a_crash_between_a_removal_and_its_hold_cleanup_is_repaired_at_start", async () => {
    // Review (codex): the native removal ran and nothing after it; the start sweep cannot read the
    // registry (its configuration is gone), so its root is held, and the start's reconciliation,
    // which drops the registry's row, drops holds no registry's root names with it.
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] });
    await install(s, "@acme/pack");
    await s.native.registryRemove("team");
    const tables = new PluginTables(f.control);
    await run(applyAdvisoriesAtStart({ native: s.native, tables, clock: () => f.now, audit: s.audit }));
    const row = () => tables.installedFull("@acme/pack")!;
    expect(advisoriesHold(tables)(row())?.code).toBe("PLUGIN_RUNTIME_UNAVAILABLE");
    await run(reconcile(s.native, tables, () => f.now));
    expect(tables.registry("team")).toBeUndefined();
    expect(advisoriesHold(tables)(row())).toBeUndefined();
    // The removal rules: still installed, and it runs.
    expect(tables.installedOne("@acme/pack")).toMatchObject({ state: "active", enabled: true });
  });

  test("a_revocations_audit_row_is_written_with_it_before_its_processes_stop", async () => {
    // Review (codex): the state change and its audit row are one transaction, written before
    // the wait for the plugin's processes to stop.
    let stopping!: () => void;
    let release!: () => void;
    const stopped = new Promise<void>((r) => (stopping = r));
    const released = new Promise<void>((r) => (release = r));
    // The stop waits until the test has looked.
    const host = { stop: () => Effect.andThen(Effect.sync(() => stopping()), Effect.promise(() => released)), enabled: () => undefined, confined: () => false };
    const s = await f.setup({ packages: ["@acme/pack@1.0.0"] }, { host });
    await install(s, "@acme/pack");
    f.publish(s.reg, { advisories: [advisory("@acme/pack", "1.0.0")] });
    const refresh = Effect.runFork(s.plugins.refresh("team", CONSOLE));
    await stopped;
    expect(s.tables.installedOne("@acme/pack")?.state).toBe("revoked");
    expect(s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => [r.principalKind, r.details.pluginId])).toEqual([["console", "@acme/pack"]]);
    release();
    await Effect.runPromiseExit(Fiber.join(refresh));
  });

  test("an_enables_sweep_is_audited_as_its_caller", async () => {
    const s = await f.setup({ packages: ["@acme/alpha@1.0.0", "@acme/beta@1.0.0"] });
    await install(s, "@acme/alpha");
    await install(s, "@acme/beta");
    f.publish(s.reg, { advisories: [advisory("@acme/alpha", "1.0.0")] });
    await s.native.registryRefresh("team", true);
    await run(s.h["plugin.enable"]({ id: "@acme/beta" }, as(CONSOLE)));
    expect(s.rows().filter((r) => r.kind === "plugin.revoke").map((r) => [r.principalKind, r.details.pluginId])).toEqual([["console", "@acme/alpha"]]);
  });

  test("a_missed_apply_is_repaired_before_the_next_lifecycle_step_and_at_start", async () => {
    const s = await f.setup({ packages: ["@acme/alpha@1.0.0", "@acme/beta@1.0.0"] });
    await install(s, "@acme/alpha");
    await install(s, "@acme/beta");
    // The metadata of a refresh whose apply never ran (a process that died in between).
    f.publish(s.reg, { advisories: [advisory("@acme/alpha", "1.0.0")] });
    await s.native.registryRefresh("team", true);
    expect(s.tables.installedOne("@acme/alpha")?.state).toBe("active");
    // The next lifecycle step applies it first, whatever it is for.
    await run(s.life.enable("@acme/beta"));
    expect(s.tables.installedOne("@acme/alpha")).toMatchObject({ state: "revoked", enabled: false });
    expect(revokedRows(s)).toEqual(["@acme/alpha"]);
    // At start: the same step runs before anything is served.
    f.publish(s.reg, { advisories: [advisory("@acme/alpha", "1.0.0"), advisory("@acme/beta", "1.0.0")] });
    await s.native.registryRefresh("team", true);
    const restarted = f.service();
    await run(restarted.plugins.applyAdvisories());
    expect(restarted.tables.installedOne("@acme/beta")).toMatchObject({ state: "revoked", enabled: false });
  });
});

function readdirOrEmpty(dir: string): string[] {
  return existsSync(dir) ? readdirSync(dir) : [];
}
