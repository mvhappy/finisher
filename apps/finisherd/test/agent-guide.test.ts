// Plan 7G Task 8 (Decision 16; OD7, OD9): the roles' skill topics, `agent.guide` and the topic
// block every harness's role prompt carries. The topics are read here on their own terms (the
// files, not `loadTopics`), so a loader that let a bad file through still fails. Each `fin …` in
// the topics is parsed against `fin schema commands` by `crates/fin/tests/cli_guide.rs`.
import { chmodSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Harness, Session } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import { launchPlan } from "../src/agent/claude/launch.ts";
import { codexLaunch } from "../src/agent/codex/launch.ts";
import type { CodexProbe } from "../src/agent/codex/probe-types.ts";
import { BLOCK_MAX_TOKENS, loadTopics, parseTopic, rolePromptOf, tokensOf } from "../src/agent/guide.ts";
import { checkRoleTopics, guideTopics } from "../src/agent/definitions/skills.ts";
import { type Role } from "../src/agent/roles.ts";
import { sessionEnv } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";
import { sessionEnvironment } from "../src/agent/session-environment.ts";
import { SERVER_VERSION } from "../src/config.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { ok } from "./support/ndjson-client.ts";
import { AGENTS_PACK, BUNDLED_ROLES, BUNDLED_TOPICS, SKILLS_DIR as SKILLS, withAgentsPack } from "./support/agents-pack.ts";

/** The topics as a session sees them: the pack's, each by its qualified id (and its bare slug). */
const PACK_TOPICS = guideTopics(withAgentsPack(), { agent: true });
const qid = (slug: string) => `${AGENTS_PACK}:${slug}`;

const FILES = readdirSync(SKILLS).filter((f) => f.endsWith(".md")).sort();
const raw = (f: string) => readFileSync(new URL(f, SKILLS), "utf8");
/** The front matter and text of a topic file, split by hand. */
function split(f: string): { front: Record<string, string>; body: string } {
  const m = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(raw(f));
  expect(m, f).not.toBeNull();
  const front = Object.fromEntries((m![1] as string).split("\n").map((l) => [l.slice(0, l.indexOf(": ")), l.slice(l.indexOf(": ") + 2)]));
  return { front, body: m![2] as string };
}
const ROLE_SKILLS = [...BUNDLED_ROLES.values()].flatMap((r) => r.prompt.skills);

describe("the bundled topics", () => {
  test("every_role_skill_has_a_topic", () => {
    const slugs = new Set(FILES.map((f) => qid(f.slice(0, -3))));
    expect(ROLE_SKILLS.filter((s) => !slugs.has(s))).toEqual([]);
    expect(ROLE_SKILLS.length).toBeGreaterThanOrEqual(20);
    // And the bundle's check refuses a bundled role that names a topic no file has (P0 Task 10: the pack's validation).
    const of = (roles: Iterable<Role>) => [...roles].map((definition) => ({ pack: "@finisher/agents", definition }));
    const broken = { ...BUNDLED_ROLES.get("editor")!, name: "x", prompt: { text: "t", skills: ["no-such-topic"] } } as Role;
    const brokenOwn = { ...BUNDLED_ROLES.get("editor")!, name: "y", prompt: { text: "t", skills: [qid("no-such-topic")] } } as Role;
    expect(() => checkRoleTopics(of([broken]), PACK_TOPICS)).toThrow(/no fin guide topic named no-such-topic/);
    expect(() => checkRoleTopics(of([brokenOwn]), PACK_TOPICS)).toThrow(/no fin guide topic named @finisher\/agents:no-such-topic/);
    expect(() => checkRoleTopics(of(BUNDLED_ROLES.values()), PACK_TOPICS)).not.toThrow();
  });

  test("every_topic_is_named_by_a_role", () => {
    const named = new Set(ROLE_SKILLS);
    expect(FILES.filter((f) => !named.has(qid(f.slice(0, -3))))).toEqual([]);
    expect(FILES).toHaveLength(20);
  });

  test("topic_front_matter_valid", () => {
    for (const f of FILES) {
      const { front, body } = split(f);
      expect(Object.keys(front).sort(), f).toEqual(["slug", "summary", "title", "version"]);
      expect(`${front.slug}.md`, f).toBe(f);
      expect(front.summary!.length, f).toBeLessThanOrEqual(120);
      expect(front.summary!.length, f).toBeGreaterThan(0);
      expect(front.title!.length, f).toBeGreaterThan(0);
      expect(Number.isInteger(Number(front.version)) && Number(front.version) >= 1, f).toBe(true);
      expect(body.trim().length, f).toBeGreaterThan(0);
      // The loader serves exactly that.
      expect(BUNDLED_TOPICS.get(front.slug!)).toEqual({ slug: front.slug, title: front.title, summary: front.summary, version: Number(front.version), text: body.trim() });
    }
    expect(BUNDLED_TOPICS.size).toBe(FILES.length);
  });

  test("topic_under_1200_tokens", () => {
    for (const f of FILES) expect(tokensOf(raw(f)), f).toBeLessThanOrEqual(1200);
  });

  test("a bad topic file fails the load", () => {
    const good = raw("timeline-basics.md");
    const cases: Array<[string, string, RegExp]> = [
      ["timeline-basics.md", good.replace(/^summary: .*$/m, `summary: ${"x".repeat(121)}`), /summary: 121 characters/],
      ["other.md", good, /must match the file name/],
      ["timeline-basics.md", good.replace(/^version: 1$/m, "version: 0"), /version/],
      ["timeline-basics.md", good.replace(/^title: .*\n/m, ""), /title: missing/],
      ["timeline-basics.md", good.replace(/^title: /m, "author: x\ntitle: "), /author: not a front matter key/],
      ["timeline-basics.md", good + "word ".repeat(1000), /tokens, at most 1200/],
      ["timeline-basics.md", good.replace(/^---\n/, ""), /no front matter/],
    ];
    for (const [file, text, why] of cases) expect(() => parseTopic(file, text), String(why)).toThrow(why);
    const dir = mkdtempSync(join(tmpdir(), "finisherd-topics-"));
    try {
      writeFileSync(join(dir, "other.md"), good);
      expect(() => loadTopics(new URL(`file://${dir}/`))).toThrow(/must match the file name/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

// One session per harness, as each launches: its environment's `system`, then (for the CLIs)
// what the launch hands the CLI (Claude Code's appended prompt file, Codex's instructions).
const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const ROOT = "/srv/data/agents";
const PROJECT = "/p/P";
const HARNESSES: readonly Harness[] = ["builtin", "claudeCode", "codex", "fake"];

/** A `fin` whose map is a fixed line (the built-in environment runs `fin` with no arguments). */
function fakeFin(dir: string): string {
  const path = join(dir, "fin");
  writeFileSync(path, `#!${process.execPath}\nprocess.stdout.write('{"commands":["read: status view"]}\\n');\n`);
  chmodSync(path, 0o755);
  return path;
}

async function promptsOf(role: Role, fin: string, project: string): Promise<Array<[Harness, string]>> {
  const env = sessionEnvironment({ roles: BUNDLED_ROLES, topics: PACK_TOPICS, finPath: fin, server: "/run/fin.sock", projectDirOf: () => project });
  const out: Array<[Harness, string]> = [];
  for (const harness of HARNESSES) {
    const s = { id: SID, projectId: "P1", role: role.name, harness } as Session;
    const system = (await env.prepare(s)).system;
    const spec: SessionSpec = { sessionId: SID, projectId: "P1", model: "default", role: role.name, mode: "draft", system, cwd: `${PROJECT}/workspace/${SID}`, env: {}, providerRef: null, tools: role.tools.allow };
    if (harness === "claudeCode") {
      const p = launchPlan(s, { ...spec, env: { TMPDIR: `${ROOT}/${SID}/tmp` } }, { version: "2.1.321", permissionPath: "stdio", tools: [], models: [], capabilities: [] }, "linux", { binary: "/opt/claude", cliTmp: "/t/fin-cli-ab/S", remainingMoneyMicros: null, planSignIn: true });
      out.push([harness, p.files.find((f) => f.path.endsWith("role.md"))!.body]);
    } else if (harness === "codex") {
      const parent = { PATH: "/usr/bin:/bin", LANG: "C.UTF-8", HOME: "/home/u", SHELL: "/bin/zsh" };
      const cenv = sessionEnv({ session: s, server: "/run/fin.sock", projectDir: PROJECT, dirs: sessionDirs(ROOT, SID, "linux"), parent, platform: "linux" });
      const probe: CodexProbe = { version: "0.167.0", mode: "auto", finServer: "socket", sandbox: "direct", codexSandbox: "ok", models: [{ id: "m", displayName: "M", isDefault: true }] };
      out.push([harness, codexLaunch(s, { ...spec, env: cenv }, probe, "linux", { binary: "/opt/codex", mode: "auto" }).startParams.developerInstructions as string]);
    } else {
      out.push([harness, system]);
    }
  }
  return out;
}

/** The lines of a topic's text long enough to be its own (not a heading or a shared phrase). */
const bodyLines = (text: string) => text.split("\n").map((l) => l.trim()).filter((l) => l.length >= 40);

describe.skipIf(process.platform === "win32")("the role prompt", () => {
  let tmp: string;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-guide-prompt-")));
  });
  afterEach(() => rmSync(tmp, { recursive: true, force: true }));

  test("role_prompt_lists_topics_not_texts", async () => {
    const fin = fakeFin(tmp);
    const project = join(tmp, "P");
    mkdirSync(project);
    expect(BUNDLED_ROLES.size).toBe(7);
    for (const role of BUNDLED_ROLES.values()) {
      const block = rolePromptOf(role, PACK_TOPICS).slice(role.prompt.text.length);
      expect(tokensOf(block), role.name).toBeLessThanOrEqual(BLOCK_MAX_TOKENS);
      const prompts = await promptsOf(role, fin, project);
      expect(prompts.map(([h]) => h)).toEqual(HARNESSES);
      for (const [harness, prompt] of prompts) {
        const at = `${role.name} on ${harness}`;
        expect(prompt, at).toContain(role.prompt.text);
        expect(prompt, at).toContain(block);
        expect(prompt, at).toContain("fetch one with `fin guide <topic>`");
        for (const skill of role.prompt.skills) {
          const t = PACK_TOPICS.get(skill)!;
          expect(prompt, `${at}: ${skill}`).toContain(`- ${skill}: ${t.summary}`);
        }
        // No topic's text, the role's own or another's, beyond the role's own prompt text.
        const rest = prompt.replace(role.prompt.text, "");
        for (const t of BUNDLED_TOPICS.values()) {
          for (const line of bodyLines(t.text)) expect(rest.includes(line), `${at}: ${t.slug}: ${line}`).toBe(false);
        }
        // The topics the role does not name are not listed.
        for (const t of BUNDLED_TOPICS.values()) if (!role.prompt.skills.includes(qid(t.slug))) expect(prompt.includes(`- ${qid(t.slug)}: `), `${at}: ${t.slug}`).toBe(false);
      }
      // One prompt for every harness that runs `fin` (the fake has no map).
      const fins = prompts.filter(([h]) => h !== "fake").map(([, p]) => p);
      expect(new Set(fins).size, role.name).toBe(1);
    }
  });
});

describe("agent.guide", () => {
  let tmp: string;
  let server: AgentServer;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-agent-guide-")));
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    server = new AgentServer(serverData);
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  async function setUp(role = "colourist") {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    const one = await open(server.core, local, projectId, { role });
    const agent = await server.agent(one.credentialPath);
    return { local, projectId, agent };
  }
  type Listed = { kind: "list"; serverVersion: string; topics: Array<{ slug: string; title: string; summary: string }> };
  type One = { kind: "topic"; serverVersion: string; topic: { slug: string; title: string; revision: number; text: string } };

  test("guide_lists_role_topics", async () => {
    const { projectId, agent } = await setUp("colourist");
    const r = ok<Listed>(await agent.call("agent.guide", { projectId }));
    const skills = BUNDLED_ROLES.get("colourist")!.prompt.skills;
    expect(r.topics.map((t) => t.slug)).toEqual(skills);
    expect(r.topics[0]).toEqual({ slug: skills[0]!, title: PACK_TOPICS.get(skills[0]!)!.title, summary: PACK_TOPICS.get(skills[0]!)!.summary });
    // Any topic's text, the role's or not.
    const other = ok<One>(await agent.call("agent.guide", { projectId, topic: "trim-and-ripple" }));
    expect(other.topic).toEqual({ slug: qid("trim-and-ripple"), title: "Trim and ripple", revision: 1, text: BUNDLED_TOPICS.get("trim-and-ripple")!.text });
  });

  test("guide_lists_all", async () => {
    const { local, projectId } = await setUp();
    const r = ok<Listed>(await local.call("agent.guide", { projectId }));
    expect(r.topics.map((t) => t.slug)).toEqual(FILES.map((f) => qid(f.slice(0, -3))));
  });

  test("guide_unknown_topic", async () => {
    const { local, projectId, agent } = await setUp("colourist");
    const e = await agent.call("agent.guide", { projectId, topic: "no-such-topic" });
    expect(code(e)).toBe("GUIDE_TOPIC_UNKNOWN");
    expect(e.ok ? undefined : e.error.details).toEqual({ topic: "no-such-topic", topics: BUNDLED_ROLES.get("colourist")!.prompt.skills });
    const p = await local.call("agent.guide", { projectId, topic: "no-such-topic" });
    expect(p.ok ? undefined : (p.error.details as { topics: string[] }).topics).toHaveLength(20);
    // Any name, however long, is the unknown topic with the list, never a schema refusal.
    const long = "x".repeat(201);
    const l = await agent.call("agent.guide", { projectId, topic: long });
    expect(code(l)).toBe("GUIDE_TOPIC_UNKNOWN");
    expect(l.ok ? undefined : l.error.details).toEqual({ topic: long, topics: BUNDLED_ROLES.get("colourist")!.prompt.skills });
    // The chain checks the project's reach as for every `project.read` call.
    expect(code(await agent.call("agent.guide", { projectId: "01NOTAPROJECT0000000000000" }))).toBeDefined();
  });

  test("guide_answers_server_version", async () => {
    const { local, projectId, agent } = await setUp();
    expect(ok<Listed>(await local.call("agent.guide", { projectId })).serverVersion).toBe(SERVER_VERSION);
    expect(ok<One>(await agent.call("agent.guide", { projectId, topic: "colour-matching" })).serverVersion).toBe(SERVER_VERSION);
  });

  test("guide_answers_are_tagged_by_kind", async () => {
    // The union's literal tag (#571): a list or one topic.
    const { local, projectId } = await setUp();
    expect(ok<Listed>(await local.call("agent.guide", { projectId })).kind).toBe("list");
    expect(ok<One>(await local.call("agent.guide", { projectId, topic: "colour-matching" })).kind).toBe("topic");
  });
});
