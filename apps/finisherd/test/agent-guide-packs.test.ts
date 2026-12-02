// 8J Task 11 (#885; plugins-first-class §3.2, §4.4, 7G OD9 lifted): `fin guide` topics from
// packs. A pack's skill is a topic under its qualified id (`@pub/pack:slug`); a bare slug is a
// bundled topic only; a role's `prompt.skills` may name either; a reference to a pack topic that
// is gone is a problem at use (the topic is unavailable), never a failed start; a pack topic is
// path-scrubbed and held to the topic budget when served.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { memoryPackContent, type PackSkill } from "../src/agent/definitions/pack-content.ts";
import { guideTopics } from "../src/agent/definitions/skills.ts";
import { BLOCK_MAX_TOKENS, BUNDLED_TOPICS, checkRoleTopics, guide, rolePromptOf, tokensOf, TOPIC_MAX_TOKENS, type GuideAnswer } from "../src/agent/guide.ts";
import { BUNDLED_ROLES, type Role } from "../src/agent/roles.ts";
import { rootStripper } from "../src/plugins/scrub.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { ok } from "./support/ndjson-client.ts";

const skill = (pack: string, slug: string, over: Partial<PackSkill> = {}): PackSkill => ({
  id: `${pack}:${slug}`,
  pack,
  slug,
  title: `Title of ${slug}`,
  summary: `What ${slug} covers`,
  version: 1,
  text: `Steps for ${slug}.`,
  ...over,
});
const ROUGH = skill("@acme/cuts", "rough-cut");
const NOTES = skill("@acme/cuts", "grade-notes");
const OTHER = skill("@other/tools", "loudness");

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
    const content = memoryPackContent({ skills: () => [ROUGH, NOTES, OTHER] });
    const topics = guideTopics(BUNDLED_TOPICS, content);
    const role = roleNaming("@acme/cuts:grade-notes", "colour-matching", "@acme/cuts:rough-cut");
    // In the role's order, a pack topic under its qualified id; the pack's other topics are not the role's.
    expect(await listed(topics, role)).toEqual(["@acme/cuts:grade-notes", "colour-matching", "@acme/cuts:rough-cut"]);
    // A person lists every topic: the bundled ones, then each enabled pack's, by qualified id.
    const all = await listed(topics, undefined);
    expect(all.slice(0, BUNDLED_TOPICS.size)).toEqual([...BUNDLED_TOPICS.keys()]);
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
    expect(() => checkRoleTopics(new Map([["x", role]]), topics)).not.toThrow();
  });

  test("bare_slug_is_bundled_only", async () => {
    // A pack's `timeline-basics` neither shadows the bundled one nor answers to a bare name; a pack's own slug is reached by its id only.
    const clash = skill("@acme/cuts", "timeline-basics", { text: "A pack's own take." });
    const custom = skill("@acme/cuts", "custom-notes");
    const topics = guideTopics(BUNDLED_TOPICS, memoryPackContent({ skills: () => [clash, custom] }));
    const bundled = await run(topics, undefined, "timeline-basics");
    expect(bundled._tag === "Success" ? bundled.success : bundled).toMatchObject({ topic: { text: BUNDLED_TOPICS.get("timeline-basics")!.text } });
    const bare = await run(topics, undefined, "custom-notes");
    expect(bare._tag === "Failure" ? bare.failure : bare).toMatchObject({ code: "GUIDE_TOPIC_UNKNOWN", details: { topic: "custom-notes" } });
    const qualified = await run(topics, undefined, "@acme/cuts:custom-notes");
    expect(qualified._tag).toBe("Success");
    expect(topics.get("custom-notes")).toBeUndefined();
    // A role naming the bare slug gets nothing from the pack, and a bare name no bundled file has still fails the start.
    expect(await listed(topics, roleNaming("custom-notes"))).toEqual([]);
    expect(() => checkRoleTopics(new Map([["x", roleNaming("custom-notes")]]), topics)).toThrow(/no fin guide topic named custom-notes/);
  });

  test("missing_topic_problem_at_use", async () => {
    // The pack is enabled when the role is read, and gone (disabled, removed) at use.
    let enabled: readonly PackSkill[] = [ROUGH, NOTES];
    const content = memoryPackContent({ skills: () => enabled });
    const role = roleNaming("colour-matching", "@acme/cuts:rough-cut", "@acme/cuts:grade-notes");
    expect(await listed(guideTopics(BUNDLED_TOPICS, content), role)).toEqual(["colour-matching", "@acme/cuts:rough-cut", "@acme/cuts:grade-notes"]);
    enabled = [NOTES];
    const topics = guideTopics(BUNDLED_TOPICS, content);
    // The start is unharmed; the unavailable topic is out of the list and the prompt, and asking for it is the problem.
    expect(() => checkRoleTopics(new Map([["x", role]]), topics)).not.toThrow();
    expect(await listed(topics, role)).toEqual(["colour-matching", "@acme/cuts:grade-notes"]);
    expect(rolePromptOf(role, topics)).not.toContain("@acme/cuts:rough-cut");
    const missing = await run(topics, role, "@acme/cuts:rough-cut");
    expect(missing._tag === "Failure" ? missing.failure : missing).toMatchObject({
      code: "GUIDE_TOPIC_UNKNOWN",
      details: { topic: "@acme/cuts:rough-cut", topics: ["colour-matching", "@acme/cuts:grade-notes"] },
    });
    // Everything else still answers.
    expect((await run(topics, role, "@acme/cuts:grade-notes"))._tag).toBe("Success");
    expect((await run(topics, role, "colour-matching"))._tag).toBe("Success");
  });

  test("pack_topic_text_scrubbed_of_paths", async () => {
    const dirty = skill("@acme/cuts", "dirty", {
      title: "Cuts in /srv/My Data/p1",
      summary: "See C:\\Users\\me\\cut.mov",
      text: "Open /home/runner/proj/cut.mov, then /srv/My Data/p1/render.mov and C:\\Users\\me\\a.mov.\nKeep ./rel/path and https://example.com/a/b, and `fin edit trim`.",
    });
    const topics = guideTopics(BUNDLED_TOPICS, memoryPackContent({ skills: () => [dirty] }), rootStripper(["/srv/My Data"]));
    const t = topics.get("@acme/cuts:dirty")!;
    for (const s of [t.title, t.summary, t.text]) {
      expect(s).not.toMatch(/\/home\/|\/srv\/|My Data|C:\\|Users/);
    }
    expect(t.title).toBe("Cuts in <path>");
    expect(t.summary).toBe("See <path>");
    expect(t.text).toContain("Open <path>, then <path> and <path>.");
    // What is not a location stays: a relative path, a URL, a command.
    expect(t.text).toContain("./rel/path and https://example.com/a/b, and `fin edit trim`");
    // Bundled topics are served as they are.
    for (const [slug, b] of BUNDLED_TOPICS) expect(topics.get(slug)).toBe(b);
  });

  test("topic_budget_enforced", async () => {
    const raw = (s: PackSkill) => `---\nslug: ${s.slug}\ntitle: ${s.title}\nsummary: ${s.summary}\nversion: ${s.version}\n---\n${s.text}`;
    // The budget is the whole file's (front matter included), as `parseTopic` counts a bundled topic.
    const fit = skill("@acme/cuts", "fits", { text: "w".repeat(10) });
    const pad = (s: PackSkill) => TOPIC_MAX_TOKENS * 4 - raw(s).length;
    const exact = { ...fit, text: "w".repeat(10 + pad(fit)) };
    expect(tokensOf(raw(exact))).toBe(TOPIC_MAX_TOKENS);
    const over = skill("@acme/cuts", "too-long", { text: "w".repeat(10 + pad(fit) + 4) });
    expect(tokensOf(raw(over))).toBeGreaterThan(TOPIC_MAX_TOKENS);
    const longSummary = skill("@acme/cuts", "wordy", { summary: "s".repeat(121) });
    const badSlug = skill("@acme/cuts", "Not_A_Slug");
    const wrongId = { ...skill("@acme/cuts", "mismatch"), id: "@acme/cuts:other" as const };
    const topics = guideTopics(BUNDLED_TOPICS, memoryPackContent({ skills: () => [exact, over, longSummary, badSlug, wrongId] }));
    expect([...topics.keys()].filter((k) => k.startsWith("@"))).toEqual(["@acme/cuts:fits"]);
    for (const id of ["too-long", "wordy", "Not_A_Slug", "mismatch"]) {
      const r = await run(topics, undefined, `@acme/cuts:${id}`);
      expect(r._tag === "Failure" ? r.failure.code : r._tag, id).toBe("GUIDE_TOPIC_UNKNOWN");
    }
    // The role's prompt block keeps its budget however many pack topics the role names; the guide's list still has them all.
    const many = Array.from({ length: 40 }, (_, i) => skill("@acme/cuts", `topic-${i}`, { summary: "x".repeat(110) }));
    const big = guideTopics(BUNDLED_TOPICS, memoryPackContent({ skills: () => many }));
    const role = roleNaming(...many.map((s) => s.id));
    const block = rolePromptOf(role, big).slice(role.prompt.text.length);
    expect(tokensOf(block)).toBeLessThanOrEqual(BLOCK_MAX_TOKENS);
    expect(block).toContain("`fin guide`");
    expect(await listed(big, role)).toHaveLength(40);
  });
});

describe("agent.guide with packs", () => {
  let tmp: string;
  let server: AgentServer;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-guide-packs-")));
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    const role = { ...roleNaming("colour-matching", "@acme/cuts:rough-cut", "@acme/cuts:gone"), id: "@acme/roles:grader", name: "grader" } as Role;
    server = new AgentServer(serverData, { roles: new Map([...BUNDLED_ROLES, ["grader", role]]), packContent: memoryPackContent({ skills: () => [ROUGH] }) });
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
    expect(list.topics.map((t) => t.slug)).toEqual(["colour-matching", "@acme/cuts:rough-cut"]);
    const one = ok<{ topic: { text: string } }>(await agent.call("agent.guide", { projectId, topic: "@acme/cuts:rough-cut" }));
    expect(one.topic.text).toBe("Steps for rough-cut.");
    expect(code(await agent.call("agent.guide", { projectId, topic: "@acme/cuts:gone" }))).toBe("GUIDE_TOPIC_UNKNOWN");
    // A person lists every topic, the pack's by qualified id.
    const all = ok<{ topics: Array<{ slug: string }> }>(await local.call("agent.guide", { projectId }));
    expect(all.topics.map((t) => t.slug)).toContain("@acme/cuts:rough-cut");
  });
});
