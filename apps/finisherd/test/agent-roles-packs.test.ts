// Roles consumable from packs, with the name steps (8J Task 9; plugins-first-class §3.2, §4.4
// steps 5 and 6). A pack's role is reached by its qualified id (`@pub/pack:name`); a short name
// is the kernel's or the one bundled definition's, else `NAME_UNQUALIFIED {kind: role, name,
// candidates}`; a pack role narrows its mode, never widens it, and its rules are the `role`
// layer, found by the id the session recorded. References between packs are checked at use.
// Pack content comes through the `PackContent` seam (`agent/definitions/pack-content.ts`), its
// in-memory form here until Task 8's manifest-backed one; a disabled pack is not listed. Against a real server on the `fake`
// harness, as `agent-critic-identity.test.ts`. A developer pack's role is a person's only (fc §2.3).
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Principal, type Rule, SCOPES, type Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { chainOf } from "../src/chain/chain.ts";
import type { AgentOrigin } from "../src/connections.ts";
import { agentHandlers } from "../src/agent/rpc.ts";
import { canonicalSha256, packRole } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import { type InMemoryPack, inMemoryPackContent, type PackContent, type PackSource } from "../src/agent/definitions/pack-content.ts";
import { RoleCatalogue } from "../src/agent/definitions/roles.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { LayeredRules } from "../src/agent/rule-layers.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { settingsPath } from "../src/config.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import { agentEntries } from "./support/agent-journal.ts";
import { AgentServer } from "./support/agent-server.ts";
import { type NdjsonClient, ok } from "./support/ndjson-client.ts";

const BUNDLED_DIR = new URL("../src/agent/roles/", import.meta.url);
const REGISTRY = "@test/pack";
const OTHER = "@other/pack";

let tmp: string;
let serverData: string;
let server: AgentServer | undefined;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-roles-packs-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

/** A bundled role file, parsed. */
const bundled = (name: string) => JSON.parse(readFileSync(new URL(`${name}.json`, BUNDLED_DIR), "utf8")) as Record<string, unknown>;
/** A role file: the bundled editor under `name`, with no spawn list, `more` over it. */
const role = (name: string, more: Record<string, unknown> = {}) => {
  const { spawn: _spawn, ...editor } = bundled("editor");
  return { ...editor, name, title: name, ...more };
};
const pack = (id: string, roles: readonly unknown[], source: PackSource = "registry"): InMemoryPack => ({ pack: id, source, roles });

/** `packs`' content, less the packs `off` holds (a disabled pack is not listed): `off` may change between calls. */
function content(packs: readonly InMemoryPack[], off: ReadonlySet<string> = new Set()): PackContent {
  const all = inMemoryPackContent(packs);
  return { prompts: () => all.prompts(), roles: () => all.roles().filter((r) => !off.has(r.pack)), skills: () => all.skills() };
}

async function boot(packContent: PackContent, o: { diagnostics?: boolean } = {}) {
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: o.diagnostics === true ? "on" : "off" } }));
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING], packContent });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  return { local, projectId };
}

const row = (sessionId: string) => {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    return db.prepare("SELECT role, roleId, roleSha256, mode FROM sessions WHERE id = ?").get(sessionId) as { role: string; roleId: string | null; roleSha256: string | null; mode: string };
  } finally {
    db.close();
  }
};

type Exit = { ok: true; value: unknown } | { ok: false; error: { code: string; details?: unknown; fix?: string } };
const failure = (e: unknown) => {
  const x = e as Exit;
  return x.ok ? undefined : { code: x.error.code, details: x.error.details, fix: x.error.fix };
};

const startRaw = (by: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) => by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more });

async function start(by: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await startRaw(by, projectId, more));
  await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
  return { session, client: await server!.agent(credentialPath(server!.core.store.root, session.id)) };
}

describe("starting a session of a pack's role", () => {
  test("start_with_qualified_pack_role: by its qualified id; the session records the id and the definition's hash", async () => {
    const text = JSON.stringify(role("scout"));
    // fin-node's `packRole`: the file checked as install validation does, with its qualified id.
    expect(packRole(REGISTRY, text)).toMatchObject({ ok: true, id: "@test/pack:scout", sha256: canonicalSha256(text) });
    expect(packRole("test", text)).toMatchObject({ ok: false, field: "pack", reason: "notPack" });
    expect(packRole(REGISTRY, "{")).toMatchObject({ ok: false, reason: "notJson" });
    const b = await boot(content([pack(REGISTRY, [role("scout")])]));
    const { session } = await start(b.local, b.projectId, { role: "@test/pack:scout", mode: "draft" });
    // The branch and the session author keep the local name (§3.2); the record holds the id.
    expect(session.role).toBe("scout");
    expect(row(session.id)).toMatchObject({ role: "scout", roleId: "@test/pack:scout", roleSha256: canonicalSha256(text) });
  });

  test("short_name_resolves_bundled_only: a registry pack's editor changes nothing", async () => {
    const b = await boot(content([pack(REGISTRY, [role("editor", { modeCeiling: "plan", defaultMode: "plan" })])]));
    const named = await start(b.local, b.projectId, { role: "editor", mode: "draft" });
    expect(row(named.session.id)).toMatchObject({ roleId: "@finisher/agents:editor", roleSha256: BUNDLED_ROLES.get("editor")!.sha256 });
    // No role named: the bundled default, as before.
    const unnamed = await start(b.local, b.projectId, { mode: "draft" });
    expect(row(unnamed.session.id)).toMatchObject({ roleId: "@finisher/agents:editor" });
    // The pack's is reached by its id only.
    const qualified = await start(b.local, b.projectId, { role: "@test/pack:editor" });
    expect(row(qualified.session.id)).toMatchObject({ role: "editor", roleId: "@test/pack:editor", mode: "plan" });
  });

  test("unknown_short_name_unqualified_with_candidates: NAME_UNQUALIFIED names every installed pack's qualified spelling", async () => {
    // A disabled pack's roles are not listed, so they are no candidates.
    const b = await boot(content([pack(REGISTRY, [role("scout"), role("lookout")]), pack(OTHER, [role("scout")]), pack("@off/pack", [role("scout")])], new Set(["@off/pack"])));
    const e = failure(await startRaw(b.local, b.projectId, { role: "scout" }));
    expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "role", name: "scout", candidates: ["@other/pack:scout", "@test/pack:scout"] } });
    expect(e?.fix).toContain("@test/pack:scout");
    // A name nothing defines: no candidates, still unqualified (step 6).
    expect(failure(await startRaw(b.local, b.projectId, { role: "nobody" }))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "role", name: "nobody", candidates: [] } });
  });

  test("pack_role_narrows_mode_never_widens: its ceiling caps the start; a default above it is refused at parse", async () => {
    const b = await boot(content([pack(REGISTRY, [role("watcher", { modeCeiling: "plan", defaultMode: "plan" })])]));
    expect(failure(await startRaw(b.local, b.projectId, { role: "@test/pack:watcher", mode: "draft" }))).toMatchObject({ code: "MODE_INVALID", details: { mode: "draft", ceiling: "plan" } });
    const { session } = await start(b.local, b.projectId, { role: "@test/pack:watcher" });
    expect(row(session.id).mode).toBe("plan");
    // A pack role that would widen its own default past its ceiling never parses.
    expect(packRole(REGISTRY, JSON.stringify(role("wide", { modeCeiling: "draft", defaultMode: "auto" })))).toMatchObject({ ok: false, field: "defaultMode", reason: "aboveCeiling" });
    // Nor may it allow a scope no session may hold, as a host file may not.
    expect(packRole(REGISTRY, JSON.stringify(role("wider", { rules: [{ id: "x", effect: "allow", command: "plugin.install" }] })))).toMatchObject({ ok: false, reason: "neverSessionScope" });
  });

  test("disabled_pack_role_unavailable_with_problem: refused at start, the fix naming its pack; a prompt naming it has no role", async () => {
    const off = new Set<string>();
    const packs = content([pack(REGISTRY, [role("scout")])], off);
    const b = await boot(packs);
    off.add(REGISTRY);
    const e = failure(await startRaw(b.local, b.projectId, { role: "@test/pack:scout" }));
    expect(e).toMatchObject({ code: "ROLE_UNKNOWN", details: { role: "@test/pack:scout" } });
    expect(e?.fix).toContain("fin plugin enable @test/pack");
    // Task 10's prompt check: a pack prompt naming the role finds none, so it is unavailable with `unknownRole`.
    const catalogue = new RoleCatalogue({ host: BUNDLED_ROLES, packs });
    expect(catalogue.ids()).not.toContain("@test/pack:scout");
    expect(catalogue.promptRoleOf(REGISTRY, "scout")).toBeUndefined();
    // Enabled again, it starts, and a prompt of its pack finds it by its local name.
    off.delete(REGISTRY);
    expect(catalogue.promptRoleOf(REGISTRY, "scout")?.id).toBe("@test/pack:scout");
    expect(catalogue.promptRoleOf(REGISTRY, "fixer")?.id).toBe("@finisher/agents:fixer");
    await start(b.local, b.projectId, { role: "@test/pack:scout", mode: "draft" });
  });

  test("spawn_reference_checked_at_use: a missing target makes that child unavailable, and nothing else", async () => {
    const lead = role("lead", { spawn: { roles: ["helper", "ghost", "@finisher/agents:fixer", "@gone/pack:fixer"] } });
    const b = await boot(content([pack(REGISTRY, [lead, role("helper")])]));
    // The parent starts though two of its references resolve to nothing.
    const parent = await start(b.local, b.projectId, { role: "@test/pack:lead", mode: "draft" });
    const spawn = (role: string) => parent.client.call("agent.session.start", { projectId: b.projectId, role, prompt: `a ${role}`, harness: "fake" });
    // A local name is the parent pack's; a qualified one another pack's.
    const helper = ok<{ sessionInfo: Session }>(await spawn("helper")).sessionInfo;
    expect(row(helper.id)).toMatchObject({ role: "helper", roleId: "@test/pack:helper" });
    const fixer = ok<{ sessionInfo: Session }>(await spawn("@finisher/agents:fixer")).sessionInfo;
    expect(row(fixer.id)).toMatchObject({ roleId: "@finisher/agents:fixer" });
    for (const missing of ["ghost", "@gone/pack:fixer"]) {
      const e = failure(await spawn(missing));
      expect(e, missing).toMatchObject({ code: "ROLE_UNKNOWN", details: { parentRole: "lead" } });
      // An agent is offered only the children that resolve: no unresolved id, in `details` or `fix`.
      expect(e!.details, missing).toMatchObject({ roles: ["helper", "@finisher/agents:fixer"] });
      expect(e!.fix, missing).not.toMatch(/ghost|@gone\/pack/);
    }
    // A role not in its list stays refused.
    expect(failure(await spawn("@finisher/agents:critic"))).toMatchObject({ code: "ROLE_UNKNOWN" });
  });

  test("two_bundled_same_local_name_build_error: two bundled definitions of one local name fail the catalogue's build", () => {
    const a = (roles: readonly unknown[]) => pack("@finisher/extra", roles, "bundled");
    const c = (roles: readonly unknown[]) => pack("@finisher/more", roles, "bundled");
    const clash = (packs: readonly InMemoryPack[]) => () => new RoleCatalogue({ host: BUNDLED_ROLES, packs: content(packs) });
    expect(clash([a([role("scout")]), c([role("scout")])])).toThrow(expect.objectContaining({ code: "ROLE_INVALID", details: expect.objectContaining({ field: "name", reason: "bundledClash" }) }));
    // With the host's own bundled roles too.
    expect(clash([a([role("editor")])])).toThrow(expect.objectContaining({ code: "ROLE_INVALID", details: expect.objectContaining({ reason: "bundledClash" }) }));
    // A registry or developer pack's same name is no clash: it never gets the short name.
    const fine = new RoleCatalogue({ host: BUNDLED_ROLES, packs: content([a([role("scout")]), pack(REGISTRY, [role("scout")]), pack("@dev/pack", [role("scout")], "dev")]) });
    expect(fine.resolve("scout").id).toBe("@finisher/extra:scout");
  });
});

describe("who sees a developer pack's role", () => {
  test("disabled_dev_spawn_target_unadvertised: an agent is offered only children that resolve for it; a person sees every one", () => {
    const off = new Set(["@dev/pack"]);
    const lead = role("lead", { spawn: { roles: ["@dev/pack:scout", "helper"] } });
    const orphan = role("orphan", { spawn: { roles: ["@dev/pack:scout", "@gone/pack:fixer"] } });
    const catalogue = new RoleCatalogue({ host: BUNDLED_ROLES, packs: content([pack("@dev/pack", [role("scout")], "dev"), pack(REGISTRY, [lead, orphan, role("helper")])], off) });
    const refusal = (parent: string, ref: string, v: { agent?: boolean }) => {
      try {
        catalogue.child(catalogue.resolve(`@test/pack:${parent}`), ref, v);
      } catch (e) {
        return e as { code: string; details: { roles: readonly string[] }; fix: string };
      }
      throw new Error("the spawn was not refused");
    };
    // The disabled developer role is no option of an agent's, named or not.
    for (const ref of ["missing", "@dev/pack:scout"]) {
      const e = refusal("lead", ref, { agent: true });
      expect(e, ref).toMatchObject({ code: "ROLE_UNKNOWN", details: { roles: ["helper"] } });
      expect(e.fix, ref).not.toContain("@dev/pack");
    }
    // A person is told of it, and how to bring it back.
    expect(refusal("lead", "missing", {}).details.roles).toEqual(["@dev/pack:scout", "helper"]);
    expect(refusal("lead", "@dev/pack:scout", {}).fix).toContain("fin plugin enable @dev/pack");
    // Every option unresolved: an agent gets an empty list and a fix that names no id.
    const none = refusal("orphan", "missing", { agent: true });
    expect(none.details.roles).toEqual([]);
    expect(none.fix).toBe("ask a person to install or enable the roles this role spawns");
    expect(JSON.stringify(none)).not.toMatch(/@dev\/pack|@gone\/pack/);
    expect(refusal("orphan", "@gone/pack:fixer", {}).fix).toContain("fin plugin enable @gone/pack");
  });

  test("dev_pack_role_hidden_from_agents: an agent cannot list, start or spawn one; a person can", async () => {
    const dev = pack("@dev/pack", [role("scout")], "dev");
    const lead = pack(REGISTRY, [role("lead", { spawn: { roles: ["@dev/pack:scout", "helper"] } }), role("helper")]);
    const packs = content([dev, lead]);
    const catalogue = new RoleCatalogue({ host: BUNDLED_ROLES, packs });
    // The listing (fc §2.3 "Visible to agent and mcp principals").
    expect(catalogue.ids()).toContain("@dev/pack:scout");
    expect(catalogue.ids({ agent: true })).not.toContain("@dev/pack:scout");
    expect(catalogue.ids({ agent: true })).toContain("@test/pack:lead");
    expect(() => catalogue.resolve("@dev/pack:scout", { agent: true })).toThrow(expect.objectContaining({ code: "ROLE_UNKNOWN" }));
    expect(catalogue.promptRoleOf("@dev/pack", "scout", { agent: true })).toBeUndefined();
    // Nor is it a candidate an agent is told of.
    expect(() => catalogue.resolve("scout", { agent: true })).toThrow(expect.objectContaining({ code: "NAME_UNQUALIFIED", details: expect.objectContaining({ candidates: [] }) }));
    // An unknown role's refusal lists the roles its caller may see: no developer pack's to an agent.
    const unknown = (v: { agent?: boolean }) => {
      try {
        catalogue.resolve("@nowhere/pack:x", v);
      } catch (e) {
        return JSON.stringify(e);
      }
      throw new Error("the role resolved");
    };
    expect(unknown({})).toContain("@dev/pack:scout");
    expect(unknown({ agent: true })).not.toContain("@dev/pack");
    // A refused spawn lists the parent's children as its caller may see them: a person every one.
    const leadRole = catalogue.resolve("@test/pack:lead");
    const refusal = (v: { agent?: boolean }) => {
      try {
        catalogue.child(leadRole, "missing", v);
      } catch (e) {
        return e as { details: { roles: readonly string[] }; fix: string };
      }
      throw new Error("the spawn was not refused");
    };
    expect(refusal({}).details.roles).toEqual(["@dev/pack:scout", "helper"]);
    expect(refusal({}).fix).toContain("@dev/pack:scout");
    expect(refusal({ agent: true }).details.roles).toEqual(["helper"]);
    expect(refusal({ agent: true }).fix).not.toContain("@dev/pack");
    const b = await boot(packs);
    // A person starts it.
    const person = await start(b.local, b.projectId, { role: "@dev/pack:scout", mode: "draft" });
    expect(row(person.session.id)).toMatchObject({ roleId: "@dev/pack:scout" });
    // An agent's spawn of it is refused, though its role lists it; its other child starts.
    const parent = await start(b.local, b.projectId, { role: "@test/pack:lead", mode: "draft" });
    const spawn = (r: string) => parent.client.call("agent.session.start", { projectId: b.projectId, role: r, prompt: `a ${r}`, harness: "fake" });
    expect(failure(await spawn("@dev/pack:scout"))).toMatchObject({ code: "ROLE_UNKNOWN", details: { role: "@dev/pack:scout" } });
    ok(await spawn("helper"));
    // A refused spawn names no developer pack's role the agent did not name itself.
    for (const r of ["missing", "@dev/pack:scout"]) {
      const e = failure(await spawn(r));
      expect(e, r).toMatchObject({ code: "ROLE_UNKNOWN", details: { role: r, parentRole: "lead", roles: ["helper"] } });
      expect(e!.fix, r).not.toContain("@dev/pack:scout");
    }
    expect(JSON.stringify(failure(await spawn("missing")))).not.toContain("@dev/pack");
  });
});

describe("a person's credential from an agent's process", () => {
  test("agent_origin_local_start_sees_no_dev_role: agent.session.start by the owner's local key, from an agent session's process, cannot start a developer pack's role", async () => {
    const b = await boot(content([pack("@dev/pack", [role("scout")], "dev")]));
    const parent = (await start(b.local, b.projectId, { mode: "draft" })).session;
    const handlers = agentHandlers({ guard: (_tag, e) => e, store: server!.core.store, reach: {} as never, agents: server!.agents, principalOf: (o) => chainOf(o)!.principal, projects: {} as never, now: () => Date.now() });
    const LOCAL: Principal = { kind: "local", id: "local", scopes: [...SCOPES], projects: "*", branches: "*", human: true };
    const call = (origin?: AgentOrigin) =>
      Effect.runPromiseExit(handlers["agent.session.start"]({ projectId: b.projectId, harness: "fake", prompt: "go", role: "@dev/pack:scout", mode: "draft" } as never, { client: { id: 1 }, headers: {}, guard: {}, principal: LOCAL, ...(origin === undefined ? {} : { origin: () => origin }) } as never));
    // From an agent session's process: the agent's view, where a developer pack's role is not.
    const refused = await call({ session: parent.id });
    expect(Exit.isFailure(refused) ? (Exit.findErrorOption(refused) as { value: { code: string; details: { roles: string[] } } }).value : refused).toMatchObject({ code: "ROLE_UNKNOWN" });
    expect(Exit.isFailure(refused) && (Exit.findErrorOption(refused) as { value: { details: { roles: string[] } } }).value.details.roles).not.toContain("@dev/pack:scout");
    // A process the server cannot place is an agent's too (`unverified`).
    expect(Exit.isFailure(await call({ unverified: "noPeer" }))).toBe(true);
    // The same key with no agent origin is a person's: it starts.
    expect(Exit.isSuccess(await call())).toBe(true);
  });
});

describe("what a pack role brings", () => {
  test("pack_role_diagnostics_other: a pack's role is `other` in diagnostics, whatever its local name", async () => {
    const b = await boot(content([pack(REGISTRY, [role("critic")])]), { diagnostics: true });
    await start(b.local, b.projectId, { role: "@test/pack:critic", mode: "draft" });
    ok(await b.local.call("diagnostics.status", {}));
    const sessions = agentEntries(serverData, "events").filter((e) => e.kind === "agent.session");
    expect(sessions.map((e) => e.payload.role)).toEqual(["other"]);
  });

  test("role_layer_rules_from_pack_role: the layer is the recorded id's role, never the bundled role of its local name", async () => {
    const deny = { id: "pack.checkpoint", effect: "deny", command: "checkpoint" };
    const packs = content([pack(REGISTRY, [role("editor", { rules: [deny] })])]);
    const controlDir = join(tmp, "control");
    mkdirSync(controlDir, { mode: 0o700 });
    const control = openControlStore(controlDir, { serverId: "sid-1", checkpoint: false });
    try {
      const recorded = new Map([["S-pack", "@test/pack:editor"], ["S-bundled", "@finisher/agents:editor"], ["S-gone", "@gone/pack:editor"]]);
      const catalogue = new RoleCatalogue({ host: BUNDLED_ROLES, packs, recordOf: (id) => recorded.get(id) });
      const layered = new LayeredRules({ serverData: tmp, store: new RuleStore(control.db), roles: catalogue, dirOf: () => undefined });
      const roleRules = (id: string) => layered.layers({ session: { id, role: "editor", projectId: "01P" } as Session }).rules.filter((r: Rule) => r.layer === "role");
      expect(roleRules("S-pack")).toEqual([{ ...deny, layer: "role", source: "role:@test/pack:editor", createdAt: 0 }]);
      expect(roleRules("S-bundled")).toEqual(BUNDLED_ROLES.get("editor")!.rules);
      // A session from before agent 0022 (no record): the bundled role of its name.
      expect(roleRules("S-old")).toEqual(BUNDLED_ROLES.get("editor")!.rules);
      // A recorded role that is no longer there (its pack removed or disabled): denied, never the layer dropped.
      expect(roleRules("S-gone")).toEqual([{ id: "role.unreadable", effect: "deny", command: "**", layer: "role", source: "role:@gone/pack:editor", createdAt: 0 }]);
    } finally {
      await control.close();
    }
    // End to end: the pack editor's session is denied by its role's rule.
    const b = await boot(packs);
    const { session, client } = await start(b.local, b.projectId, { role: "@test/pack:editor", mode: "draft" });
    const e = failure(await client.call("history.checkpoint", { projectId: b.projectId, branch: session.rootBranch!, name: "c1", txId: `01T${"1".padStart(23, "0")}`, author: "someone" }));
    expect(e).toMatchObject({ code: "RULE_DENIED", details: { rule: "pack.checkpoint", layer: "role" } });
  });
});
