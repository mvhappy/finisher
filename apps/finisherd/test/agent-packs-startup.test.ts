// A pack's agent content reaches a normal server's sessions (8J Tasks 9 to 11; plugins-first-class
// §3.2, §4.4): no test hands the server its `PackContent`. The pack is installed in the server's
// own plugin store and `control.db`, disabled, then enabled through `plugin.enable`, and its role
// saved prompt and skill are reached by their qualified ids as `wiring.ts`'s manifest-backed reader lists them.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { canonicalSha256, packAgentContent, serverIdentity } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { settingsPath } from "../src/config.ts";
import { openControlStore } from "../src/control/db.ts";
import { type InstalledFull, PluginTables } from "../src/plugins/tables.ts";
import { manifestPackContent } from "../src/agent/definitions/pack-content.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { AgentServer } from "./support/agent-server.ts";
import { confirmed, type NdjsonClient, ok } from "./support/ndjson-client.ts";

const PACK = "@test/pack";
const DIR = `store/${PACK}/1.0.0-t`;
const ROLES_DIR = new URL("../src/agent/roles/", import.meta.url);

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
  tmp = mkdtempSync(join(tmpdir(), "finisherd-packs-start-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

/** The bundled editor role under `name`, with no spawn list. */
function role(name: string): string {
  const { spawn: _spawn, ...editor } = JSON.parse(readFileSync(new URL("editor.json", ROLES_DIR), "utf8")) as Record<string, unknown>;
  return JSON.stringify({ ...editor, name, title: name });
}

/** The pack's files in the server's plugin store: a content pack of `files`, listed under `contributes`. */
function writePack(contributes: Record<string, string[]>, files: Record<string, string>): void {
  const dir = join(serverData, "plugins", ...DIR.split("/"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(dir, path, ".."), { recursive: true });
    writeFileSync(join(dir, path), text);
  }
  const requires = Object.keys(contributes).map((k) => `kind:${k}`);
  const manifest = { manifestVersion: 1, id: PACK, version: "1.0.0", kind: "content", hostApi: "^1.6", requires, license: "MIT", publisher: { name: "Test" }, contributes };
  writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify(manifest));
}

/** The pack's `control.db` row: installed from a registry, disabled. */
function installDisabled(): void {
  const control = openControlStore(serverData, { serverId: serverIdentity(serverData).id, checkpoint: false });
  try {
    new PluginTables(control).addPlugin({ id: PACK, version: "1.0.0", source: "registry", treeHash: "t", dir: DIR, kind: "content", enabled: false, state: "disabled", installedBy: "console:console", installedAt: 0 });
  } finally {
    void control.close();
  }
}

type Exit = { ok: true; value: unknown } | { ok: false; error: { code: string; details?: unknown; fix?: string } };
const failure = (e: unknown) => {
  const x = e as Exit;
  return x.ok ? undefined : { code: x.error.code, details: x.error.details, fix: x.error.fix };
};

async function boot(): Promise<{ local: NdjsonClient; projectId: string }> {
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "off" } }));
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING] });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  return { local, projectId };
}

const startRaw = (by: NdjsonClient, projectId: string, more: Record<string, unknown>) => by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more });

describe("a pack's agent content on a normal server", () => {
  test("pack_role_reached_after_enable: an installed pack's role starts by its qualified id once the pack is enabled", async () => {
    const scout = role("scout");
    writePack({ roles: ["roles/scout.json"] }, { "roles/scout.json": scout });
    installDisabled();
    const b = await boot();
    // Disabled: its role does not exist, and the fix names the pack to enable.
    const off = failure(await startRaw(b.local, b.projectId, { role: `${PACK}:scout`, mode: "draft" }));
    expect(off).toMatchObject({ code: "ROLE_UNKNOWN", details: { role: `${PACK}:scout` } });
    expect(off?.fix).toContain(PACK);
    // A person turns it on (`plugin.enable` is human-only).
    ok(await confirmed(await server!.console(), "plugin.enable", { id: PACK }));
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await startRaw(b.local, b.projectId, { role: `${PACK}:scout`, mode: "draft" }));
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    expect(session.role).toBe("scout");
    expect(server!.core.store.roleRecords.of(session.id)).toMatchObject({ id: `${PACK}:scout`, sha256: canonicalSha256(scout) });
  });

  test("pack_prompt_runs_after_enable: an installed pack's prompt runs by its qualified id, with its own pack's role", async () => {
    const cut = JSON.stringify({ name: "cut", title: "Cut", role: "scout", mode: "draft", template: "Cut the {{part}}.", params: [{ name: "part", type: "string", default: "intro" }] });
    writePack({ roles: ["roles/scout.json"], prompts: ["prompts/cut.json"] }, { "roles/scout.json": role("scout"), "prompts/cut.json": cut });
    installDisabled();
    const b = await boot();
    const run = () => b.local.call("agent.savedPrompt.run", { projectId: b.projectId, name: `${PACK}:cut`, harness: "fake", params: { part: "outro" } });
    expect(failure(await run())).toMatchObject({ code: "SAVED_PROMPT_UNKNOWN", details: { name: `${PACK}:cut` } });
    ok(await confirmed(await server!.console(), "plugin.enable", { id: PACK }));
    const listed = ok<{ prompts: Array<{ id: string; source: string; packSource?: string }> }>(await b.local.call("agent.savedPrompt.list", { projectId: b.projectId })).prompts;
    expect(listed.find((p) => p.id === `${PACK}:cut`)).toMatchObject({ source: "pack", packSource: "registry" });
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await run());
    await expect.poll(() => server!.core.store.get(session.id)?.status, { timeout: 8000 }).toBe("running");
    // The prompt's local role is its own pack's (`@test/pack:scout`), never a short name's.
    expect(session).toMatchObject({ role: "scout", mode: "draft", title: "Cut" });
    expect(server!.core.store.roleRecords.of(session.id)?.id).toBe(`${PACK}:scout`);
  });

  test("pack_skill_fetched_after_enable: an installed pack's skill is a fin guide topic by its qualified id", async () => {
    const skill = "---\nslug: rough-cut\ntitle: Rough cut\nsummary: How to make a rough cut\nversion: 2\n---\n\nKeep the takes in order.\n";
    writePack({ skills: ["skills/rough-cut.md"] }, { "skills/rough-cut.md": skill });
    installDisabled();
    const b = await boot();
    const fetch = () => b.local.call("agent.guide", { projectId: b.projectId, topic: `${PACK}:rough-cut` });
    expect(failure(await fetch())).toMatchObject({ code: "GUIDE_TOPIC_UNKNOWN", details: { topic: `${PACK}:rough-cut` } });
    ok(await confirmed(await server!.console(), "plugin.enable", { id: PACK }));
    expect(ok<{ topic: unknown }>(await fetch()).topic).toMatchObject({ slug: `${PACK}:rough-cut`, title: "Rough cut", revision: 2, text: "Keep the takes in order." });
    // A registry pack's topic never answers to its bare slug: the bare slug is unqualified, its candidate the pack's id (§4.4 step 6).
    expect(failure(await b.local.call("agent.guide", { projectId: b.projectId, topic: "rough-cut" }))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "skill", name: "rough-cut", candidates: [`${PACK}:rough-cut`] } });
  });
});

describe("the manifest-backed reader", () => {
  test("manifest_reader_lists_enabled_rows_once_ready: nothing before the start's refresh, a damaged folder logged once", () => {
    writePack({ roles: ["roles/scout.json"] }, { "roles/scout.json": role("scout") });
    const dir = join(serverData, "plugins", ...DIR.split("/"));
    const full = { id: PACK, version: "1.0.0", source: "registry", registryId: "r", kind: "content", enabled: true, state: "active", treeHash: "t", dir: DIR } as unknown as InstalledFull;
    let rows: InstalledFull[] = [full];
    let changed = () => {};
    const logs: string[] = [];
    const live = manifestPackContent({ rows: () => rows, key: () => JSON.stringify(rows.map((r) => [r.id, r.enabled])), onChange: (f) => (changed = f), dirOf: () => dir, log: (m) => logs.push(m) });
    // Before the start's refresh: the server before its manifests are read.
    expect(live.roles()).toEqual([]);
    live.refresh();
    expect(live.roles().map((r) => [r.id, r.source, r.shortName])).toEqual([[`${PACK}:scout`, "registry", false]]);
    // Disabled: listed no more (the key changed).
    rows = [{ ...full, enabled: false } as InstalledFull];
    expect(live.roles()).toEqual([]);
    // A folder that no longer holds what was validated: left out, logged once, without the registry pack's id.
    rows = [full];
    writeFileSync(join(dir, "roles", "scout.json"), "{");
    changed();
    expect(live.roles()).toEqual([]);
    changed();
    expect(live.roles()).toEqual([]);
    expect(logs).toHaveLength(1);
    expect(logs[0]).toContain("roles/scout.json: role:");
    expect(logs[0]).not.toContain(PACK);
  });

  test("manifest_reader_fails_closed: a listed file deleted or changed after a warm read is seen at the next lookup, rows unchanged", () => {
    writePack({ roles: ["roles/scout.json"] }, { "roles/scout.json": role("scout") });
    const dir = join(serverData, "plugins", ...DIR.split("/"));
    const full = { id: PACK, version: "1.0.0", source: "registry", registryId: "r", kind: "content", enabled: true, state: "active", treeHash: "t", dir: DIR } as unknown as InstalledFull;
    const live = manifestPackContent({ rows: () => [full], key: () => "same", onChange: () => {}, dirOf: () => dir, log: () => {} });
    live.refresh();
    expect(live.roles().map((r) => r.id)).toEqual([`${PACK}:scout`]);
    // Deleted: gone at the next lookup, with no row change and no refresh.
    rmSync(join(dir, "roles", "scout.json"));
    expect(live.roles()).toEqual([]);
    // Back, then edited in place: the edit is what is served.
    writeFileSync(join(dir, "roles", "scout.json"), role("scout"));
    expect(live.roles().map((r) => r.definition.title)).toEqual(["scout"]);
    writeFileSync(join(dir, "roles", "scout.json"), JSON.stringify({ ...JSON.parse(role("scout")), title: "Scout two" }));
    expect(live.roles().map((r) => r.definition.title)).toEqual(["Scout two"]);
  });

  test("manifest_reader_baseline_is_never_a_changed_folder: a file deleted or replaced between the read and its fingerprint is never cached with the old definitions", () => {
    writePack({ roles: ["roles/scout.json"] }, { "roles/scout.json": role("scout") });
    const dir = join(serverData, "plugins", ...DIR.split("/"));
    const file = join(dir, "roles", "scout.json");
    const full = { id: PACK, version: "1.0.0", source: "registry", registryId: "r", kind: "content", enabled: true, state: "active", treeHash: "t", dir: DIR } as unknown as InstalledFull;
    // The read seam: `after` runs once, right after the `nth` native read returns (a gap before a fingerprint).
    let after: (() => void) | undefined;
    let nth = 1;
    let reads = 0;
    const read = (at: string) => {
      const got = packAgentContent(at);
      if (++reads === nth) {
        const f = after;
        after = undefined;
        f?.();
      }
      return got;
    };
    const fresh = (n: number) => {
      [nth, reads] = [n, 0];
      return manifestPackContent({ rows: () => [full], key: () => "same", onChange: () => {}, dirOf: () => dir, log: () => {}, read });
    };
    // Each gap: after the read that finds the files, and after the read whose definitions would be cached.
    for (const n of [1, 2]) {
      // Deleted in the gap: that lookup and the next serve nothing.
      writeFileSync(file, role("scout"));
      const deleted = fresh(n);
      after = () => rmSync(file);
      deleted.refresh();
      expect(deleted.roles(), `deleted after read ${n}`).toEqual([]);
      expect(deleted.roles(), `deleted after read ${n}`).toEqual([]);
      // Replaced in the gap: the next lookup serves the new file, never the old definition.
      writeFileSync(file, role("scout"));
      const replaced = fresh(n);
      after = () => writeFileSync(file, JSON.stringify({ ...JSON.parse(role("scout")), title: "Replaced" }));
      replaced.refresh();
      expect(replaced.roles().map((r) => r.definition.title), `replaced after read ${n}`).toEqual(["Replaced"]);
      // A folder on the path swapped (the pack's `roles` folder recreated, same file name).
      writeFileSync(file, role("scout"));
      const swapped = fresh(n);
      after = () => {
        rmSync(join(dir, "roles"), { recursive: true });
        mkdirSync(join(dir, "roles"));
        writeFileSync(file, JSON.stringify({ ...JSON.parse(role("scout")), title: "Swapped" }));
      };
      swapped.refresh();
      expect(swapped.roles().map((r) => r.definition.title), `swapped after read ${n}`).toEqual(["Swapped"]);
    }
  });

  test("manifest_reader_refuses_another_id: a folder whose manifest names another plugin than its row lists nothing", () => {
    writePack({ roles: ["roles/scout.json"] }, { "roles/scout.json": role("scout") });
    const dir = join(serverData, "plugins", ...DIR.split("/"));
    const full = { id: "@other/pack", version: "1.0.0", source: "registry", registryId: "r", kind: "content", enabled: true, state: "active", treeHash: "t", dir: DIR } as unknown as InstalledFull;
    const logs: string[] = [];
    const live = manifestPackContent({ rows: () => [full], key: () => "same", onChange: () => {}, dirOf: () => dir, log: (m) => logs.push(m) });
    live.refresh();
    expect(live.roles()).toEqual([]);
    expect(logs).toHaveLength(1);
    expect(logs[0]).toContain("finisher-plugin.json: idMismatch");
  });
});
