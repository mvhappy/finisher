// 8J Task 11 (#885; plugins-first-class §3.2, §4.4, 7G OD9 lifted): `fin guide` topics from
// packs. A pack's skill is a topic under its qualified id (`@pub/pack:slug`); a bare slug is a
// bundled topic only; a role's `prompt.skills` may name either; a reference to a pack topic that
// is gone is a problem at use (the topic is unavailable), never a failed start; a pack topic is
// path-scrubbed and held to the topic budget when served.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { Skill } from "@finisher/core-types";
import { inMemoryPackContent, NO_PACK_CONTENT, type PackContent, type PackDefinition, type PackSource } from "../src/agent/definitions/pack-content.ts";
import { checkBundleTopicNames, checkRoleTopics, guideTopics } from "../src/agent/definitions/skills.ts";
import { BLOCK_MAX_TOKENS, guide, rolePromptOf, tokensOf, TOPIC_MAX_TOKENS, type GuideAnswer } from "../src/agent/guide.ts";
import { type Role } from "../src/agent/roles.ts";
import { rootStripper } from "../src/plugins/scrub.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { ok } from "./support/ndjson-client.ts";
import { AGENTS_PACK, agentsPack, BUNDLED_ROLES, BUNDLED_TOPICS, ROLES_DIR } from "./support/agents-pack.ts";

/** The app's topics are `@finisher/agents`'s skills (P0 Task 10): each by its qualified id. */
const qid = (slug: string) => `${AGENTS_PACK}:${slug}`;
const APP_SKILLS = inMemoryPackContent([agentsPack()]).skills();
/** `content` beside the agents pack, as a server with the pack enabled serves them. */
const withApp = (content: PackContent): PackContent => ({ ...content, skills: () => [...APP_SKILLS, ...content.skills()] });
/** The topics a caller may ask for: the agents pack's and `content`'s. */
const topicsWith = (content: PackContent, viewer?: { agent?: boolean }, roots?: (t: string) => string) => guideTopics(withApp(content), viewer, roots);
/** `checkRoleTopics` over one role, as the bundle's check reads a bundled pack's role. */
const roleCheck = (role: Role, topics: ReturnType<typeof guideTopics>) => checkRoleTopics([{ pack: AGENTS_PACK, definition: role }], topics);

/** A registry pack's skill as the seam hands it (`shortName` false: only a bundled pack's takes a bare name). */
const skill = (pack: string, slug: string, over: Partial<Skill> = {}, source: PackSource = "registry"): PackDefinition<Skill> => ({
  id: `${pack}:${slug}`,
  pack,
  local: slug,
  source,
  shortName: false,
  sha256: "0".repeat(64),
  definition: { slug, title: `Title of ${slug}`, summary: `What ${slug} covers`, version: 1, text: `Steps for ${slug}.`, ...over },
});
/** A source whose skills are read afresh by each call (a test enables and disables packs). */
const contentOf = (skills: () => readonly PackDefinition<Skill>[]): PackContent => ({ ...NO_PACK_CONTENT, skills });
const ROUGH = skill("@acme/cuts", "rough-cut");
const NOTES = skill("@acme/cuts", "grade-notes");
const OTHER = skill("@other/tools", "loudness");
const DEV = skill("@dev/scratch", "wip-notes", {}, "dev");
const AGENT = { agent: true };

/** The colourist's file as a pack's role `noter`, naming `skills` (no spawn list). */
const noterFile = (...skills: string[]) => {
  const { spawn: _spawn, ...colourist } = JSON.parse(readFileSync(new URL("colourist.json", ROLES_DIR), "utf8")) as Record<string, unknown>;
  return { ...colourist, name: "noter", title: "Noter", prompt: { text: "Take notes.", skills } };
};
/** The bundled colourist, naming `skills` instead of its own. */
const roleNaming = (...skills: string[]): Role => ({ ...BUNDLED_ROLES.get("colourist")!, prompt: { text: "Do the colour work.", skills } });
const run = (topics: ReturnType<typeof guideTopics>, role: Role | undefined, topic?: string) => Effect.runPromise(Effect.result(guide(topics, role, topic)));
const listed = async (topics: ReturnType<typeof guideTopics>, role: Role | undefined) => {
  const r = await run(topics, role);
  if (r._tag !== "Success") throw new Error("list failed");
  return (r.success as Extract<GuideAnswer, { kind: "list" }>).topics.map((t) => t.slug);
};

describe("topics from packs", () => {
  test("guide_lists_pack_topics_for_role_naming_them", async () => {
    const content = contentOf(() => [ROUGH, NOTES, OTHER]);
    const topics = topicsWith(content);
    const role = roleNaming("@acme/cuts:grade-notes", "colour-matching", "@acme/cuts:rough-cut");
    // In the role's order, a pack topic under its qualified id; the pack's other topics are not the role's.
    expect(await listed(topics, role)).toEqual(["@acme/cuts:grade-notes", qid("colour-matching"), "@acme/cuts:rough-cut"]);
    // A person lists every topic: the bundled ones, then each enabled pack's, by qualified id.
    const all = await listed(topics, undefined);
    expect(all.slice(0, BUNDLED_TOPICS.size)).toEqual([...BUNDLED_TOPICS.keys()].map(qid));
    expect(all.slice(BUNDLED_TOPICS.size)).toEqual(["@acme/cuts:rough-cut", "@acme/cuts:grade-notes", "@other/tools:loudness"]);
    // A topic's text, whoever asks, the role's or not.
    const one = await run(topics, role, "@other/tools:loudness");
    expect(one._tag === "Success" ? one.success : one).toMatchObject({ kind: "topic", topic: { slug: "@other/tools:loudness", title: "Title of loudness", revision: 1, text: "Steps for loudness." } });
    // The role's prompt names the topics (id and summary), never their texts.
    const prompt = rolePromptOf(role, topics);
    expect(prompt).toContain("- @acme/cuts:rough-cut: What rough-cut covers");
    expect(prompt).toContain("- @acme/cuts:grade-notes: What grade-notes covers");
    expect(prompt).not.toContain("Steps for rough-cut.");
    expect(prompt).not.toContain("loudness");
    // The start accepts a role that names a pack topic (a pack's are checked at use).
    expect(() => roleCheck(role, topics)).not.toThrow();
  });

  test("bare_slug_is_bundled_only", async () => {
    // A pack's `timeline-basics` neither shadows the bundled one nor answers to a bare name; a pack's own slug is reached by its id only.
    const clash = skill("@acme/cuts", "timeline-basics", { text: "A pack's own take." });
    const custom = skill("@acme/cuts", "custom-notes");
    const topics = topicsWith(contentOf(() => [clash, custom]));
    const bundled = await run(topics, undefined, "timeline-basics");
    expect(bundled._tag === "Success" ? bundled.success : bundled).toMatchObject({ topic: { text: BUNDLED_TOPICS.get("timeline-basics")!.text } });
    const bare = await run(topics, undefined, "custom-notes");
    // §4.4 step 6: a bare slug only a registry pack defines is unqualified, its candidates the qualified ids.
    expect(bare._tag === "Failure" ? bare.failure : bare).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "skill", name: "custom-notes", candidates: ["@acme/cuts:custom-notes"] } });
    expect(bare._tag === "Failure" ? bare.failure.fix : "").toContain("@acme/cuts:custom-notes");
    // A slug nothing defines is still unknown.
    const none = await run(topics, undefined, "no-such-topic");
    expect(none._tag === "Failure" ? none.failure.code : none._tag).toBe("GUIDE_TOPIC_UNKNOWN");
    const qualified = await run(topics, undefined, "@acme/cuts:custom-notes");
    expect(qualified._tag).toBe("Success");
    expect(topics.get("custom-notes")).toBeUndefined();
    // A role naming the bare slug gets nothing from the pack, and a bare name no bundled file has still fails the start.
    expect(await listed(topics, roleNaming("custom-notes"))).toEqual([]);
    expect(() => roleCheck(roleNaming("custom-notes"), topics)).toThrow(/no fin guide topic named custom-notes/);
    // What comes with the app is reachable by its bare slug: a bundled pack's skill (`shortName`), and also by its id, listed once.
    const appNotes = topicsWith(inMemoryPackContent([{ pack: "@finisher/agents", source: "bundled", skills: [{ slug: "app-notes", title: "App notes", summary: "From the app", version: 1, text: "Text." }] }]));
    expect((await run(appNotes, undefined, "app-notes"))._tag).toBe("Success");
    expect((await run(appNotes, undefined, "@finisher/agents:app-notes"))._tag).toBe("Success");
    expect((await listed(appNotes, undefined)).filter((s) => s.endsWith("app-notes"))).toEqual(["@finisher/agents:app-notes"]);
  });

  test("an agent neither sees nor opens a developer pack's topic", async () => {
    // fc §2.3 "Visible to agent and mcp principals": every source but developer plugins (`provenance.ts` `agentVisible`).
    const content = contentOf(() => [ROUGH, DEV]);
    const role = roleNaming("colour-matching", "@dev/scratch:wip-notes", "@acme/cuts:rough-cut");
    const forAgent = topicsWith(content, AGENT);
    expect(await listed(forAgent, undefined)).not.toContain("@dev/scratch:wip-notes");
    expect(await listed(forAgent, role)).toEqual([qid("colour-matching"), "@acme/cuts:rough-cut"]);
    const hidden = await run(forAgent, role, "@dev/scratch:wip-notes");
    expect(hidden._tag === "Failure" ? hidden.failure.code : hidden._tag).toBe("GUIDE_TOPIC_UNKNOWN");
    // Its bare slug, where the developer pack is the only definer: still unknown to an agent, no candidate named.
    const bareHidden = await run(forAgent, role, "wip-notes");
    expect(bareHidden._tag === "Failure" ? bareHidden.failure.code : bareHidden._tag).toBe("GUIDE_TOPIC_UNKNOWN");
    expect(JSON.stringify(bareHidden)).not.toContain("@dev/scratch");
    // A person is told of the developer pack's id.
    const barePerson = await run(topicsWith(content), undefined, "wip-notes");
    expect(barePerson._tag === "Failure" ? barePerson.failure : barePerson).toMatchObject({ code: "NAME_UNQUALIFIED", details: { candidates: ["@dev/scratch:wip-notes"] } });
    expect(rolePromptOf(role, forAgent)).not.toContain("wip-notes");
    // A person sees it and opens it.
    const forPerson = topicsWith(content);
    expect(await listed(forPerson, undefined)).toContain("@dev/scratch:wip-notes");
    expect((await run(forPerson, undefined, "@dev/scratch:wip-notes"))._tag).toBe("Success");
    expect(rolePromptOf(role, forPerson)).toContain("- @dev/scratch:wip-notes:");
  });

  test("two bundled sources with one topic slug fail the bundle's build", () => {
    // fc §4.4 step 5: the host's files and the bundled packs' skills share one short-name space; a registry pack's do not.
    const bundled = (pack: string, slug: string) => inMemoryPackContent([{ pack, source: "bundled", skills: [{ slug, title: "T", summary: "S", version: 1, text: "x" }] }]).skills();
    const two = contentOf(() => [...bundled("@finisher/agents", "shared-topic"), ...bundled("@finisher/more", "shared-topic")]);
    expect(() => checkBundleTopicNames(withApp(two))).toThrow(/shared-topic is defined more than once.*@finisher\/agents:shared-topic, @finisher\/more:shared-topic/);
    // A bundled pack redefining a host file's topic.
    expect(() => checkBundleTopicNames(withApp(contentOf(() => bundled("@finisher/agents", "timeline-basics"))))).toThrow(/timeline-basics is defined more than once/);
    // Distinct slugs, and a registry pack's clash (reached by its id only), are fine.
    expect(() => checkBundleTopicNames(withApp(contentOf(() => [...bundled("@finisher/agents", "own-topic"), skill("@acme/cuts", "timeline-basics")])))).not.toThrow();
    expect(() => checkBundleTopicNames(withApp(NO_PACK_CONTENT))).not.toThrow();
  });

  test("missing_topic_problem_at_use", async () => {
    // The pack is enabled when the role is read, and gone (disabled, removed) at use.
    let enabled: readonly PackDefinition<Skill>[] = [ROUGH, NOTES];
    const content = contentOf(() => enabled);
    const role = roleNaming("colour-matching", "@acme/cuts:rough-cut", "@acme/cuts:grade-notes");
    expect(await listed(topicsWith(content), role)).toEqual([qid("colour-matching"), "@acme/cuts:rough-cut", "@acme/cuts:grade-notes"]);
    enabled = [NOTES];
    const topics = topicsWith(content);
    // The start is unharmed; the unavailable topic is out of the list and the prompt, and asking for it is the problem.
    expect(() => roleCheck(role, topics)).not.toThrow();
    expect(await listed(topics, role)).toEqual([qid("colour-matching"), "@acme/cuts:grade-notes"]);
    expect(rolePromptOf(role, topics)).not.toContain("@acme/cuts:rough-cut");
    const missing = await run(topics, role, "@acme/cuts:rough-cut");
    expect(missing._tag === "Failure" ? missing.failure : missing).toMatchObject({
      code: "GUIDE_TOPIC_UNKNOWN",
      details: { topic: "@acme/cuts:rough-cut", topics: [qid("colour-matching"), "@acme/cuts:grade-notes"] },
    });
    // Everything else still answers.
    expect((await run(topics, role, "@acme/cuts:grade-notes"))._tag).toBe("Success");
    expect((await run(topics, role, "colour-matching"))._tag).toBe("Success");
  });

  test("pack_topic_text_scrubbed_of_paths", async () => {
    const dirty = skill("@acme/cuts", "dirty", {
      title: "Cuts in /srv/My Data/p1",
      summary: "See C:\\Users\\me\\cut.mov",
      text: "Open /opt/example/proj/cut.mov, then /srv/My Data/p1/render.mov and C:\\Users\\me\\a.mov.\nKeep ./rel/path and https://example.com/a/b, and `fin edit trim`.",
    });
    const topics = topicsWith(contentOf(() => [dirty]), undefined, rootStripper(["/srv/My Data"]));
    const t = topics.get("@acme/cuts:dirty")!;
    for (const s of [t.title, t.summary, t.text]) {
      expect(s).not.toMatch(/\/opt\/|\/srv\/|My Data|C:\\|Users/);
    }
    expect(t.title).toBe("Cuts in <path>");
    expect(t.summary).toBe("See <path>");
    expect(t.text).toMatch(/^Open <path>, then <path> and <path>\.?\n/);
    // What is not a location stays: a relative path, a URL, a command.
    expect(t.text).toContain("./rel/path and https://example.com/a/b, and `fin edit trim`");
    // Bundled topics are served as they are.
    for (const [slug, b] of BUNDLED_TOPICS) expect(topics.get(slug)?.text).toBe(b.text);
  });

  test("a scrubbed topic stays within the budget: one the scrub would grow past it is left out", async () => {
    const raw = (t: { slug: string; title: string; summary: string; version: number; text: string }) => `---\nslug: ${t.slug}\ntitle: ${t.title}\nsummary: ${t.summary}\nversion: ${t.version}\n---\n${t.text}`;
    // Short locations (`/a`) scrub to a longer `<path>`: a file at the budget grows past it.
    const base = skill("@acme/cuts", "paths", { text: "" });
    const room = TOPIC_MAX_TOKENS * 4 - raw(base.definition).length;
    const grows = skill("@acme/cuts", "paths", { text: "/a, ".repeat(Math.floor(room / 4)) });
    expect(tokensOf(raw(grows.definition))).toBeLessThanOrEqual(TOPIC_MAX_TOKENS);
    const shrinks = skill("@acme/cuts", "shrinks", { text: "/srv/My Data/p1/a.mov ".repeat(40) });
    const topics = topicsWith(contentOf(() => [grows, shrinks]), undefined, rootStripper(["/srv/My Data"]));
    expect(topics.has("@acme/cuts:paths")).toBe(false);
    const kept = topics.get("@acme/cuts:shrinks")!;
    expect(kept.text).toContain("<path>");
    // What is served is the scrubbed topic, counted as its file would be.
    for (const [id, t] of topics) if (id.startsWith("@")) expect(tokensOf(raw({ ...t, slug: id.slice(id.indexOf(":") + 1), version: t.version }))).toBeLessThanOrEqual(TOPIC_MAX_TOKENS);
  });

  test("topic_budget_enforced", async () => {
    const raw = (s: Skill) => `---\nslug: ${s.slug}\ntitle: ${s.title}\nsummary: ${s.summary}\nversion: ${s.version}\n---\n${s.text}`;
    // The budget is the whole file's (front matter included), as `parseTopic` counts a bundled topic.
    const fit = skill("@acme/cuts", "fits", { text: "w".repeat(10) });
    const pad = TOPIC_MAX_TOKENS * 4 - raw(fit.definition).length;
    const exact = skill("@acme/cuts", "fits", { text: "w".repeat(10 + pad) });
    expect(tokensOf(raw(exact.definition))).toBe(TOPIC_MAX_TOKENS);
    const over = skill("@acme/cuts", "too-long", { text: "w".repeat(10 + pad + 4) });
    expect(tokensOf(raw(over.definition))).toBeGreaterThan(TOPIC_MAX_TOKENS);
    const longSummary = skill("@acme/cuts", "wordy", { summary: "s".repeat(121) });
    const badSlug = skill("@acme/cuts", "Not_A_Slug");
    const wrongId = { ...skill("@acme/cuts", "mismatch"), id: "@acme/cuts:other" };
    const topics = topicsWith(contentOf(() => [exact, over, longSummary, badSlug, wrongId]));
    expect([...topics.keys()].filter((k) => k.startsWith("@"))).toEqual(["@acme/cuts:fits"]);
    for (const id of ["too-long", "wordy", "Not_A_Slug", "mismatch"]) {
      const r = await run(topics, undefined, `@acme/cuts:${id}`);
      expect(r._tag === "Failure" ? r.failure.code : r._tag, id).toBe("GUIDE_TOPIC_UNKNOWN");
    }
    // The role's prompt block keeps its budget however many pack topics the role names; the guide's list still has them all.
    const many = Array.from({ length: 40 }, (_, i) => skill("@acme/cuts", `topic-${i}`, { summary: "x".repeat(110) }));
    const big = topicsWith(contentOf(() => many));
    const role = roleNaming(...many.map((s) => s.id));
    const block = rolePromptOf(role, big).slice(role.prompt.text.length);
    expect(tokensOf(block)).toBeLessThanOrEqual(BLOCK_MAX_TOKENS);
    // The topics that do not fit are counted in the block's last line.
    const shown = block.split("\n").filter((l) => l.startsWith("- @acme/cuts:topic-")).length;
    expect(shown).toBeGreaterThan(0);
    expect(shown).toBeLessThan(40);
    expect(block.trimEnd().split("\n").at(-1)).toBe(`- … and ${40 - shown} more: \`fin guide\` lists them`);
    expect(await listed(big, role)).toHaveLength(40);
  });
});

describe("a role naming a bundled pack's topic", () => {
  let tmp: string;
  let server: AgentServer | undefined;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-guide-bundled-")));
  });
  afterEach(async () => {
    await server?.stop();
    server = undefined;
    rmSync(tmp, { recursive: true, force: true });
  });

  test("role_naming_bundled_pack_skill_starts: the start checks a bare slug against the host's topics and the bundled packs' skills", async () => {
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    const notes = { slug: "app-notes", title: "App notes", summary: "Notes from the app", version: 1, text: "Read the notes." };
    // A bundled pack's role (the start checks the bundled packs' roles, P0 Task 10).
    server = new AgentServer(serverData, { packContent: withApp(inMemoryPackContent([agentsPack(), { pack: "@finisher/more", source: "bundled", roles: [noterFile("colour-matching", "app-notes")], skills: [notes] }])) });
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    const agent = await server.agent((await open(server.core, local, projectId, { role: "noter" })).credentialPath);
    const list = ok<{ topics: Array<{ slug: string }> }>(await agent.call("agent.guide", { projectId }));
    expect(list.topics.map((t) => t.slug)).toEqual([qid("colour-matching"), "@finisher/more:app-notes"]);
    expect(ok<{ topic: { text: string } }>(await agent.call("agent.guide", { projectId, topic: "app-notes" })).topic.text).toBe("Read the notes.");
  });

  test("a bare slug nothing that comes with the app defines still stops the start", async () => {
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    // A registry pack's `app-notes` is reached by its id only: it does not satisfy a bundled role's bare name.
    server = new AgentServer(serverData, { packContent: withApp(inMemoryPackContent([agentsPack(), { pack: "@finisher/more", source: "bundled", roles: [noterFile("app-notes")] }, { pack: "@acme/more", source: "registry", skills: [{ slug: "app-notes", title: "T", summary: "S", version: 1, text: "x" }] }])) });
    await expect(server.start()).rejects.toThrow(/no fin guide topic named app-notes/);
    server = undefined;
  });
});

describe("agent.guide with packs", () => {
  let tmp: string;
  let server: AgentServer;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-guide-packs-")));
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    const role = { ...roleNaming("colour-matching", "@acme/cuts:rough-cut", "@acme/cuts:gone", "@dev/scratch:wip-notes"), id: "@acme/roles:grader", name: "grader" } as Role;
    server = new AgentServer(serverData, { roles: new Map([...BUNDLED_ROLES, ["grader", role]]), packContent: withApp(contentOf(() => [ROUGH, DEV])) });
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  test("a session's list and fetch go through its role's pack topics", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    const agent = await server.agent((await open(server.core, local, projectId, { role: "grader" })).credentialPath);
    const list = ok<{ topics: Array<{ slug: string }> }>(await agent.call("agent.guide", { projectId }));
    expect(list.topics.map((t) => t.slug)).toEqual([qid("colour-matching"), "@acme/cuts:rough-cut"]);
    const one = ok<{ topic: { text: string } }>(await agent.call("agent.guide", { projectId, topic: "@acme/cuts:rough-cut" }));
    expect(one.topic.text).toBe("Steps for rough-cut.");
    expect(code(await agent.call("agent.guide", { projectId, topic: "@acme/cuts:gone" }))).toBe("GUIDE_TOPIC_UNKNOWN");
    // The developer pack's topic is not the agent's, though its role names it.
    expect(code(await agent.call("agent.guide", { projectId, topic: "@dev/scratch:wip-notes" }))).toBe("GUIDE_TOPIC_UNKNOWN");
    // A person lists every topic, the packs' by qualified id, and opens the developer pack's.
    const all = ok<{ topics: Array<{ slug: string }> }>(await local.call("agent.guide", { projectId }));
    expect(all.topics.map((t) => t.slug)).toEqual(expect.arrayContaining(["@acme/cuts:rough-cut", "@dev/scratch:wip-notes"]));
    expect(ok<{ topic: { text: string } }>(await local.call("agent.guide", { projectId, topic: "@dev/scratch:wip-notes" })).topic.text).toBe("Steps for wip-notes.");
  });
});
