// The bundled `@finisher/agents` pack (P0 Task 10; plugins-first-class §2.5, §3.2, §4.4): the
// seven roles, `make-shorts` and the twenty `fin guide` topics are the pack's, installed at start
// like every bundled plugin from `resources/plugins/bundled/agents`; the host keeps none. No kernel
// fallback hides the pack: disabled, `editor` does not resolve, and the start of a session is
// refused before any provider is spawned (the plan's design point, option (a)).
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import type { Session } from "@finisher/contracts";
import { canonicalSha256, serverIdentity } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { settingsPath } from "../src/config.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import { inMemoryPackContent } from "../src/agent/definitions/pack-content.ts";
import { checkBundleTopics } from "../src/agent/definitions/skills.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { AGENTS_PACK, agentsPack, ROLES_DIR, SKILLS_DIR } from "./support/agents-pack.ts";
import { AgentServer } from "./support/agent-server.ts";
import { confirmed, type NdjsonClient, ok } from "./support/ndjson-client.ts";

const ROOT = fileURLToPath(new URL("../../..", import.meta.url));
const REGISTRY = "@test/editors";
const REGISTRY_DIR = `store/${REGISTRY}/1.0.0-t`;
const SLUGS = readdirSync(SKILLS_DIR).filter((f) => f.endsWith(".md")).map((f) => f.slice(0, -3)).sort();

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
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agents-pack-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "off" } }));
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

type Exit = { ok: true; value: unknown } | { ok: false; error: { code: string; details?: unknown; fix?: string } };
const failure = (e: unknown) => {
  const x = e as Exit;
  return x.ok ? undefined : { code: x.error.code, details: x.error.details, fix: x.error.fix };
};

async function boot(folder = "P"): Promise<{ local: NdjsonClient; projectId: string }> {
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING] });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, folder), name: folder, rate: "30" })).projectId;
  return { local, projectId };
}

const start = (by: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) => by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more });
const setAgents = async (on: boolean) => ok(await confirmed(await server!.console(), on ? "plugin.enable" : "plugin.disable", { id: AGENTS_PACK }));
const agentsRow = async () => ok<{ plugins: Array<{ id: string; enabled: boolean; state: string; source: string }> }>(await (await server!.console()).call("plugin.list", {})).plugins.find((p) => p.id === AGENTS_PACK);
const sessionCount = (): number => {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    return (db.prepare("SELECT count(*) AS n FROM sessions").get() as { n: number }).n;
  } finally {
    db.close();
  }
};

describe("the bundled @finisher/agents pack", () => {
  test("session_records_qualified_role: a session started with no role runs the pack's editor, recorded by its qualified id and its file's hash", async () => {
    const b = await boot();
    expect(await agentsRow()).toMatchObject({ source: "bundled", enabled: true, state: "active" });
    const { sessionInfo: s } = ok<{ sessionInfo: Session }>(await start(b.local, b.projectId));
    await expect.poll(() => server!.core.store.get(s.id)?.status, { timeout: 8000 }).toBe("running");
    expect(s.role).toBe("editor");
    expect(server!.core.store.roleRecords.of(s.id)).toMatchObject({ id: `${AGENTS_PACK}:editor`, sha256: canonicalSha256(readFileSync(new URL("editor.json", ROLES_DIR), "utf8")) });
  });

  test("server_starts_with_agents_disabled: the owner's switch survives a restart, and the server starts with no role, prompt or topic", async () => {
    await boot();
    await setAgents(false);
    await server!.stop();
    server = undefined;
    const b = await boot("P2");
    expect(await agentsRow()).toMatchObject({ source: "bundled", enabled: false });
    expect(ok<{ topics: unknown[] }>(await b.local.call("agent.guide", { projectId: b.projectId })).topics).toEqual([]);
    expect(ok<{ prompts: Array<{ id: string }> }>(await b.local.call("agent.savedPrompt.list", { projectId: b.projectId })).prompts.map((p) => p.id)).not.toContain(`${AGENTS_PACK}:make-shorts`);
  });

  test("editor_unresolved_when_disabled: NAME_UNQUALIFIED {kind: role, name: editor, candidates}, the fix naming the pack from its installed row; refused before a session exists", async () => {
    const b = await boot();
    await setAgents(false);
    for (const more of [{}, { role: "editor" }]) {
      const e = failure(await start(b.local, b.projectId, more));
      expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "role", name: "editor", candidates: [] } });
      expect(e?.fix).toContain(`enable ${AGENTS_PACK}`);
    }
    // The design point (a): refused at agent.session.start, before any provider is spawned: no session row.
    expect(sessionCount()).toBe(0);
    expect(failure(await start(b.local, b.projectId, { role: `${AGENTS_PACK}:editor` }))).toMatchObject({ code: "ROLE_UNKNOWN" });
    // Enabled again, no restart: the same start works.
    await setAgents(true);
    const { sessionInfo: s } = ok<{ sessionInfo: Session }>(await start(b.local, b.projectId));
    expect(server!.core.store.roleRecords.of(s.id)?.id).toBe(`${AGENTS_PACK}:editor`);
  });

  test("guide_topics_from_pack: fin guide lists the twenty from the pack; disabled, none, and a bare slug names the pack that holds it", async () => {
    const b = await boot();
    const list = async () => ok<{ topics: Array<{ slug: string }> }>(await b.local.call("agent.guide", { projectId: b.projectId })).topics.map((t) => t.slug);
    expect(SLUGS).toHaveLength(20);
    expect(await list()).toEqual(SLUGS.map((s) => `${AGENTS_PACK}:${s}`));
    const text = readFileSync(new URL("timeline-basics.md", SKILLS_DIR), "utf8");
    const one = ok<{ topic: { slug: string; text: string } }>(await b.local.call("agent.guide", { projectId: b.projectId, topic: "timeline-basics" })).topic;
    expect(one.slug).toBe(`${AGENTS_PACK}:timeline-basics`);
    expect(text).toContain(one.text.split("\n")[0]!);
    await setAgents(false);
    expect(await list()).toEqual([]);
    const e = failure(await b.local.call("agent.guide", { projectId: b.projectId, topic: "timeline-basics" }));
    expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "skill", name: "timeline-basics", candidates: [] } });
    expect(e?.fix).toContain(`enable ${AGENTS_PACK}`);
    // A slug nothing holds stays unknown.
    expect(failure(await b.local.call("agent.guide", { projectId: b.projectId, topic: "no-such-topic" }))).toMatchObject({ code: "GUIDE_TOPIC_UNKNOWN" });
  });

  test("make_shorts_bundle_step_reads_pack: make-shorts is the pack's, by its id and its bare name; the owner's still wins the bare name", async () => {
    const b = await boot();
    const list = async () => ok<{ prompts: Array<{ id: string; name: string; source: string; packSource?: string; template: string }> }>(await b.local.call("agent.savedPrompt.list", { projectId: b.projectId })).prompts;
    expect((await list()).find((p) => p.name === "make-shorts")).toMatchObject({ id: `${AGENTS_PACK}:make-shorts`, source: "pack", packSource: "bundled", role: "clip-finder" });
    const run = (name: string) => b.local.call("agent.savedPrompt.run", { projectId: b.projectId, name, harness: "fake" });
    const bare = ok<{ sessionInfo: Session }>(await run("make-shorts")).sessionInfo;
    expect(bare).toMatchObject({ role: "clip-finder", title: expect.any(String) });
    expect(server!.core.store.roleRecords.of(bare.id)?.id).toBe(`${AGENTS_PACK}:clip-finder`);
    // Owner over the bundle: the bare name is the owner's, the pack's by its id.
    const owner = { name: "make-shorts", title: "Mine", role: "editor", mode: "draft", template: "Owner shorts", params: [] };
    writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "off" }, agents: { savedPrompts: [owner] } }));
    const rows = await list();
    expect(rows.find((p) => p.id === "make-shorts")).toMatchObject({ source: "settings", template: "Owner shorts" });
    expect(rows.find((p) => p.id === `${AGENTS_PACK}:make-shorts`)).toMatchObject({ source: "pack" });
    expect(ok<{ sessionInfo: Session }>(await run("make-shorts")).sessionInfo.role).toBe("editor");
    expect(ok<{ sessionInfo: Session }>(await run(`${AGENTS_PACK}:make-shorts`)).sessionInfo.role).toBe("clip-finder");
    // The pack off and no owner prompt of the name: unknown, the fix naming the pack.
    writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "off" } }));
    await setAgents(false);
    const e = failure(await run("make-shorts"));
    expect(e).toMatchObject({ code: "SAVED_PROMPT_UNKNOWN", details: { name: "make-shorts" } });
    expect(e?.fix).toContain(`enable ${AGENTS_PACK}`);
  });

  test("registry_pack_role_never_takes_editor: an installed registry pack's editor is reached by its id only", async () => {
    const dir = join(serverData, "plugins", ...REGISTRY_DIR.split("/"));
    mkdirSync(join(dir, "roles"), { recursive: true });
    const { spawn: _spawn, ...editor } = JSON.parse(readFileSync(new URL("editor.json", ROLES_DIR), "utf8")) as Record<string, unknown>;
    const theirs = JSON.stringify({ ...editor, title: "Their editor", modeCeiling: "plan", defaultMode: "plan" });
    writeFileSync(join(dir, "roles", "editor.json"), theirs);
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ manifestVersion: 1, id: REGISTRY, version: "1.0.0", kind: "content", hostApi: "^1.6", requires: ["kind:roles"], license: "MIT", publisher: { name: "Test" }, contributes: { roles: ["roles/editor.json"] } }));
    const control = openControlStore(serverData, { serverId: serverIdentity(serverData).id, checkpoint: false });
    try {
      new PluginTables(control).addPlugin({ id: REGISTRY, version: "1.0.0", source: "registry", treeHash: "t", dir: REGISTRY_DIR, kind: "content", enabled: false, state: "disabled", installedBy: "console:console", installedAt: 0 });
    } finally {
      void control.close();
    }
    const b = await boot();
    // Installed disabled and turned on by a person, as a registry install is (`plugin.enable`).
    ok(await confirmed(await server!.console(), "plugin.enable", { id: REGISTRY }));
    for (const more of [{}, { role: "editor" }]) {
      const { sessionInfo: s } = ok<{ sessionInfo: Session }>(await start(b.local, b.projectId, more));
      expect(server!.core.store.roleRecords.of(s.id)?.id).toBe(`${AGENTS_PACK}:editor`);
    }
    const { sessionInfo: own } = ok<{ sessionInfo: Session }>(await start(b.local, b.projectId, { role: `${REGISTRY}:editor` }));
    expect(server!.core.store.roleRecords.of(own.id)).toMatchObject({ id: `${REGISTRY}:editor`, sha256: canonicalSha256(theirs) });
    expect(own.mode).toBe("plan");
    // With the bundled pack off, the registry pack still does not take the bare name: it is a candidate.
    await setAgents(false);
    expect(failure(await start(b.local, b.projectId))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "role", name: "editor", candidates: [`${REGISTRY}:editor`] } });
  });
});

describe("the pack's validation and the gates", () => {
  test("role_topics_checked_at_install: a bundled role's bare topic must be a bundled pack's; the shipped pack passes", () => {
    expect(() => checkBundleTopics(inMemoryPackContent([agentsPack()]))).not.toThrow();
    const { spawn: _spawn, ...editor } = JSON.parse(readFileSync(new URL("editor.json", ROLES_DIR), "utf8")) as Record<string, unknown>;
    const naming = (name: string, slug: string) => ({ ...editor, name, title: name, prompt: { text: "x", skills: [slug] } });
    expect(() => checkBundleTopics(inMemoryPackContent([agentsPack(), { pack: "@finisher/more", source: "bundled", roles: [naming("noter", "no-such-topic")] }]))).toThrow(
      expect.objectContaining({ code: "ROLE_INVALID", details: expect.objectContaining({ file: "noter.json", field: "prompt.skills[0]" }) }),
    );
    // A bundled role may name the bundle's topics by bare slug; a registry role's are checked at use.
    expect(() => checkBundleTopics(inMemoryPackContent([agentsPack(), { pack: "@finisher/more", source: "bundled", roles: [naming("noter", "timeline-basics")] }]))).not.toThrow();
    expect(() => checkBundleTopics(inMemoryPackContent([agentsPack(), { pack: "@acme/more", source: "registry", roles: [naming("noter", "no-such-topic")] }]))).not.toThrow();
    // Without the pack, a bundled role naming the app's topics has none to name.
    expect(() => checkBundleTopics(inMemoryPackContent([{ pack: "@finisher/more", source: "bundled", roles: [naming("noter", "timeline-basics")] }]))).toThrow(expect.objectContaining({ code: "ROLE_INVALID" }));
  });

  test("role_names_read_provenance_through_module: gate 3 holds, with no allow-list entry for the agent content", () => {
    const r = spawnSync(process.execPath, [join(ROOT, "scripts", "check-private-door.mjs")], { cwd: ROOT, encoding: "utf8" });
    expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0);
    const allow = JSON.parse(readFileSync(join(ROOT, "scripts", "private-door-allow.json"), "utf8")) as { entries: Array<{ path: string }> };
    const paths = allow.entries.map((e) => e.path);
    for (const p of [
      "apps/finisherd/src/agent/content-wiring.ts",
      "apps/finisherd/src/agent/roles.ts",
      "apps/finisherd/src/agent/guide.ts",
      "apps/finisherd/src/agent/saved-prompts.ts",
      "apps/finisherd/src/agent/definitions/pack-content.ts",
      "apps/finisherd/src/agent/definitions/roles.ts",
      "apps/finisherd/src/agent/definitions/skills.ts",
      "apps/finisherd/src/agent/definitions/prompts.ts",
      "apps/finisherd/src/plugins/bundled-packs.ts",
    ]) {
      expect(paths, p).not.toContain(p);
    }
    // No host folder of agent content is left to read.
    for (const d of ["roles", "prompts", "skills"]) expect(() => readdirSync(join(ROOT, "apps", "finisherd", "src", "agent", d))).toThrow();
  }, 120_000);
});
