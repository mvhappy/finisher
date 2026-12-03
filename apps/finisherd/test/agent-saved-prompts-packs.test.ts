// Saved prompts from packs (8J Task 10; plugins-first-class §4.4 steps 2, 4, 5 and 6, §14.0
// answer 4): a pack's prompt has a qualified id (`@pub/pack:name`); a bundled pack's prompt may
// also be named short, after the owner's and a trusted project's; a registry or developer pack's
// is reached by its id alone. The packs' content is handed over through the `PackContent` seam.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ListedSavedPrompt, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { inMemoryPackContent, type InMemoryPack } from "../src/agent/definitions/pack-content.ts";
import { checkBundleNames } from "../src/agent/definitions/prompts.ts";
import { loadBundled } from "../src/agent/saved-prompts.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import type { AgentStore } from "../src/agent/store.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const SCRIPT: FakeScript = { name: "main", turns: [[{ emit: [msg("on it"), { type: "turnCompleted", stopReason: "endTurn" }] }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});
afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

const prompt = (name: string, more: Record<string, unknown> = {}) => ({
  name,
  title: `Prompt ${name}`,
  role: "editor",
  mode: "draft",
  template: "Tighten the {{scope}} pass",
  params: [{ name: "scope", type: "enum", values: ["intro", "outro"], default: "intro" }],
  ...more,
});

/** A server (not started) whose enabled packs are `packs`. */
function makeServer(packs: readonly InMemoryPack[]) {
  tmp = mkdtempSync(join(tmpdir(), "fin-sp-packs-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData, { timers: false, fakeScripts: [SCRIPT], packContent: inMemoryPackContent(packs) });
}

/** A server whose enabled packs are `packs`. */
async function setUp(packs: readonly InMemoryPack[]) {
  makeServer(packs);
  await server.start();
  const local = await server.local();
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaa0", 0, [addAsset()])));
  return { local, owner: await server.console(), dir, projectId };
}

type Listed = { prompts: ListedSavedPrompt[]; invalid?: Array<{ source: string; name?: string; reason: string }>; promptsHash?: string };
const run = (c: NdjsonClient, projectId: string, name: string, params?: Record<string, unknown>) =>
  c.call("agent.savedPrompt.run", { projectId, name, harness: "fake", ...(params === undefined ? {} : { params }) });
const list = async (c: NdjsonClient, projectId: string) => ok<Listed>(await c.call("agent.savedPrompt.list", { projectId }));
const settings = (savedPrompts: unknown) => writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ agents: { savedPrompts } }));
const firstPrompt = (sessionId: string) => {
  const n = (server.agents.runtime as unknown as { store: AgentStore }).store.nodes(sessionId, 1, 50).find((x) => x.kind === "userMessage");
  return (n?.payload as { text?: string } | undefined)?.text;
};
const errOf = (e: Exit) => (e.ok ? undefined : e.error);
const started = async (c: NdjsonClient, projectId: string, name: string, params?: Record<string, unknown>) => ok<{ sessionInfo: Session }>(await run(c, projectId, name, params)).sessionInfo;

const BUNDLED: InMemoryPack = { pack: "@acme/agents", source: "bundled", prompts: [prompt("trim"), prompt("outro", { template: "Pack outro {{scope}}" })] };
const REGISTRY: InMemoryPack = { pack: "@third/clips", source: "registry", prompts: [prompt("cut", { template: "Registry cut {{scope}}" }), prompt("outro", { template: "Registry outro {{scope}}" })] };

describe("saved prompts from packs", () => {
  test("run_pack_prompt_by_qualified_id: a pack's prompt runs by `@pub/pack:name`, as a person's start", async () => {
    const { local, projectId } = await setUp([BUNDLED, REGISTRY]);
    const s = await started(local, projectId, "@third/clips:cut", { scope: "outro" });
    expect(s).toMatchObject({ role: "editor", mode: "draft", trigger: "savedPrompt", title: "Prompt cut" });
    expect(firstPrompt(s.id)).toBe("Registry cut outro");
    // A bundled pack's prompt runs by its id too, and the parameters are checked as any prompt's.
    expect(firstPrompt((await started(local, projectId, "@acme/agents:trim")).id)).toBe("Tighten the intro pass");
    expect(errOf(await run(local, projectId, "@acme/agents:trim", { scope: "middle" }))).toMatchObject({ code: "AGENT_ARGS", details: { field: "scope", reason: "notInValues" } });
    // A qualified id that names no prompt is unknown, with the prompts there are.
    expect(errOf(await run(local, projectId, "@third/clips:nope"))).toMatchObject({ code: "SAVED_PROMPT_UNKNOWN", details: { name: "@third/clips:nope" } });
  });

  test("clash_order_settings_project_bundle_kept: a bare name is the owner's, else a trusted project's, else the bundle's; the pack's stays by its id", async () => {
    const { local, owner, dir, projectId } = await setUp([BUNDLED]);
    // The bundled pack's `outro` is what `outro` means until a person or a trusted project defines one.
    expect(firstPrompt((await started(local, projectId, "outro")).id)).toBe("Pack outro intro");
    mkdirSync(join(dir, "prompts"), { recursive: true });
    writeFileSync(join(dir, "prompts", "outro.json"), JSON.stringify(prompt("outro", { template: "Project outro {{scope}}" })));
    // An untrusted project file changes nothing.
    expect(firstPrompt((await started(local, projectId, "outro")).id)).toBe("Pack outro intro");
    const rules = ok<{ rulesHash: string }>(await owner.call("agent.rules.list", { projectId })).rulesHash;
    ok(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: rules, expectedPromptsHash: (await list(local, projectId)).promptsHash }));
    // Trusted: the project's over the bundle's.
    expect(firstPrompt((await started(local, projectId, "outro")).id)).toBe("Project outro intro");
    // The owner's over both.
    settings([prompt("outro", { template: "Owner outro {{scope}}" })]);
    expect(firstPrompt((await started(local, projectId, "outro")).id)).toBe("Owner outro intro");
    const l = await list(local, projectId);
    expect(l.prompts.filter((p) => p.name === "outro").map((p) => [p.source, p.id])).toEqual([["pack", "@acme/agents:outro"], ["settings", "outro"]]);
    // Nothing shadowed a pack's definition away: its id still runs it.
    expect(firstPrompt((await started(local, projectId, "@acme/agents:outro")).id)).toBe("Pack outro intro");
  });

  test("registry_pack_prompt_never_short_named: a registry or developer pack's prompt needs its id; installing one changes no bare name", async () => {
    const dev: InMemoryPack = { pack: "@me/scratch", source: "dev", prompts: [prompt("sketch")] };
    const { local, projectId } = await setUp([BUNDLED, REGISTRY, dev]);
    // `cut` is defined only by a registry pack: a bare `cut` is NAME_UNQUALIFIED with the qualified spelling, not that prompt.
    const e = errOf(await run(local, projectId, "cut"));
    expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "savedPrompt", name: "cut", candidates: ["@third/clips:cut"] } });
    expect(e?.fix).toContain("@third/clips:cut");
    expect(errOf(await run(local, projectId, "sketch"))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { candidates: ["@me/scratch:sketch"] } });
    // `outro` means the bundled pack's, whether or not a registry pack ships one.
    expect(firstPrompt((await started(local, projectId, "outro")).id)).toBe("Pack outro intro");
    expect(firstPrompt((await started(local, projectId, "@third/clips:outro")).id)).toBe("Registry outro intro");
    // A name nobody defines stays unknown.
    expect(errOf(await run(local, projectId, "nobody"))?.code).toBe("SAVED_PROMPT_UNKNOWN");
  });

  test("prompt_naming_missing_role_unavailable: that prompt is unavailable with a problem, nothing else changes", async () => {
    const pack: InMemoryPack = {
      pack: "@acme/agents",
      source: "bundled",
      prompts: [prompt("trim"), prompt("ghosted", { role: "ghost" }), prompt("too-high", { role: "critic", mode: "auto" })],
    };
    const { local, projectId } = await setUp([pack]);
    const l = await list(local, projectId);
    expect(l.prompts.filter((p) => p.source === "pack").map((p) => p.id)).toEqual(["@acme/agents:trim"]);
    expect(l.invalid).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ source: "@acme/agents:ghosted", name: "ghosted", reason: expect.stringContaining("no agent role named ghost") }),
        expect.objectContaining({ source: "@acme/agents:too-high", reason: expect.stringContaining("critic") }),
      ]),
    );
    for (const [name, problem] of [["@acme/agents:ghosted", "unknownRole"], ["@acme/agents:too-high", "aboveCeiling"]] as const) {
      expect(errOf(await run(local, projectId, name)), name).toMatchObject({ code: "INVALID_REQUEST", details: { source: name, problem } });
    }
    expect(errOf(await run(local, projectId, "ghosted"))?.code).toBe("INVALID_REQUEST");
    // The prompt beside them still runs.
    expect((await started(local, projectId, "trim")).trigger).toBe("savedPrompt");
  });

  test("people_only_agent_refused: an agent principal cannot run or start a pack's prompt", async () => {
    const { local, projectId } = await setUp([BUNDLED, REGISTRY]);
    const opened = await open(server.core, local, projectId, { harness: "fake" });
    const a = await server.agent(opened.credentialPath);
    for (const name of ["@third/clips:cut", "@acme/agents:trim", "trim"]) expect(code(await run(a, projectId, name)), name).toBe("SCOPE_DENIED");
  });

  test("list_marks_source_and_id: each prompt says where it comes from and its id", async () => {
    const dev: InMemoryPack = { pack: "@me/scratch", source: "dev", prompts: [prompt("sketch")] };
    const { local, projectId } = await setUp([BUNDLED, REGISTRY, dev]);
    settings([prompt("mine")]);
    const l = await list(local, projectId);
    const row = (id: string) => l.prompts.find((p) => p.id === id);
    expect(row("@acme/agents:trim")).toMatchObject({ name: "trim", source: "pack", packSource: "bundled" });
    expect(row("@third/clips:cut")).toMatchObject({ name: "cut", source: "pack", packSource: "registry" });
    expect(row("@me/scratch:sketch")).toMatchObject({ source: "pack", packSource: "dev" });
    expect(row("mine")).toMatchObject({ source: "settings" });
    expect(row("mine")).not.toHaveProperty("packSource");
    // The host's own bundle takes its pack-qualified id (Decision 7), so its id is the one a record keeps.
    expect(l.prompts.find((p) => p.name === "make-shorts")).toMatchObject({ source: "bundle", id: expect.stringMatching(/^@[^:]+\/[^:]+:make-shorts$/) });
    // Every prompt has an id, and ids are unique.
    expect(l.prompts.every((p) => typeof p.id === "string")).toBe(true);
    expect(new Set(l.prompts.map((p) => p.id)).size).toBe(l.prompts.length);
  });

  test("agent_list_hides_dev_pack_prompts: an agent's list holds no developer pack's prompt, valid or not; a person's does (fc §2.3)", async () => {
    const dev: InMemoryPack = { pack: "@me/scratch", source: "dev", prompts: [prompt("sketch", { template: "SECRET {{scope}}" }), prompt("lost", { role: "ghost" })] };
    const { local, projectId } = await setUp([BUNDLED, REGISTRY, dev]);
    const mine = await list(local, projectId);
    expect(mine.prompts.map((p) => p.id)).toContain("@me/scratch:sketch");
    expect(mine.invalid?.map((b) => b.source)).toContain("@me/scratch:lost");
    const opened = await open(server.core, local, projectId, { harness: "fake" });
    const a = await server.agent(opened.credentialPath);
    const theirs = await list(a, projectId);
    expect(JSON.stringify(theirs)).not.toMatch(/scratch|sketch|SECRET|lost/);
    // The other sources stay visible to it.
    expect(theirs.prompts.map((p) => p.id)).toEqual(expect.arrayContaining(["@acme/agents:trim", "@third/clips:cut"]));
  });

  test("two_bundled_same_local_name_build_error: the bundle fails the build, host files and bundled packs together; registry packs may repeat", async () => {
    const host = loadBundled(BUNDLED_ROLES);
    const twin = (pack: string, source: InMemoryPack["source"], name: string): InMemoryPack => ({ pack, source, prompts: [prompt(name)] });
    const names = (packs: readonly InMemoryPack[]) => () => checkBundleNames(host.keys(), inMemoryPackContent(packs));
    expect(names([twin("@a/one", "bundled", "outro"), twin("@a/two", "bundled", "outro")])).toThrow(/outro.*@a\/one:outro.*@a\/two:outro/s);
    expect(names([twin("@a/one", "bundled", "make-shorts")])).toThrow(/make-shorts/);
    expect(names([twin("@a/one", "bundled", "outro"), twin("@b/two", "registry", "outro"), twin("@c/three", "dev", "outro"), twin("@b/four", "registry", "outro")])).not.toThrow();
    // At the server's start, not only when the list is read.
    makeServer([twin("@a/one", "bundled", "outro"), twin("@a/two", "bundled", "outro")]);
    await expect(server.start()).rejects.toThrow(/outro/);
  });
});
