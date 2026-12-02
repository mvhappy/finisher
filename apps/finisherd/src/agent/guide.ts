// `fin guide [<topic>]` (plan 7G Task 8, Decision 16; owner decisions OD7 and OD9): the roles'
// skill topics, served by `agent.guide`.
//
// - **Topics** are bundled Markdown files `skills/<slug>.md`, each with a front matter of exactly
//   `slug`, `title`, `summary` (one line, at most 120 characters) and `version` (a positive
//   integer), then the text: at most 1,200 tokens (chars/4) for the whole file. The set is
//   versioned with the server (`serverVersion` in every answer). A bad file fails the server's
//   start, as a bad role file does. A pack's topics are served under `@pub/pack:slug`
//   (`definitions/skills.ts`, 8J Task 11; OD9 lifted); a bare slug is a bundled topic only.
// - **`agent.guide {projectId, topic?}`**: without a topic, the caller's list, `{slug, title,
//   summary}` each: a session's role's topics in the role's order, every topic for a person.
//   With one, its text, whoever asks (topics are not secrets). A topic no file names is
//   `GUIDE_TOPIC_UNKNOWN {topic, topics}` (exit 3), `topics` the caller's list.
// - **The role prompt lists the role's topics, not their texts** (OD7): `rolePromptOf` appends one
//   block naming each topic (slug and summary) and how to fetch one, the same block for every
//   harness (`session-environment.ts` composes it; the CLIs receive it as their system text).
//   A role naming a bare topic nothing bundled defines (a host file, a bundled pack's skill) fails the
//   server's start (`checkRoleTopics`, run by `definitions/skills.ts` once the packs are read); one
//   naming a pack's topic is checked at use: a pack gone leaves the topic unavailable, not the start failed.
import { readdirSync, readFileSync } from "node:fs";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { SERVER_VERSION } from "../config.ts";
import { finError } from "../errors.ts";
import type { Role } from "./roles.ts";

export interface Topic {
  readonly slug: string;
  readonly title: string;
  readonly summary: string;
  readonly version: number;
  /** The Markdown after the front matter. */
  readonly text: string;
}

export const SUMMARY_MAX = 120;
export const TOPIC_MAX_TOKENS = 1200;
/** The topic block of one role's prompt, at most. */
export const BLOCK_MAX_TOKENS = 300;
/** The repo's token estimate (chars/4), as the map's and `fin context`'s budgets count. */
export const tokensOf = (s: string): number => Math.ceil(s.length / 4);

export const SLUG = /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/;
const KEYS = ["slug", "title", "summary", "version"] as const;

function bad(file: string, field: string, reason: string): never {
  throw finError("INTERNAL", `skill topic ${file}: ${field === "" ? "" : `${field}: `}${reason}`, { file, field, reason }, `fix ${file} (agent/guide.ts)`);
}

/** One topic file: its front matter checked, its text after it. */
export function parseTopic(file: string, raw: string): Topic {
  const m = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(raw.replace(/\r\n/g, "\n"));
  if (m === null) return bad(file, "", "no front matter (--- … ---)");
  const fields = new Map<string, string>();
  for (const line of (m[1] as string).split("\n")) {
    const kv = /^([a-z]+): (.+)$/.exec(line);
    if (kv === null) bad(file, "", `not a "key: value" line: ${line}`);
    const [, k, v] = kv as unknown as [string, string, string];
    if (!(KEYS as readonly string[]).includes(k)) bad(file, k, `not a front matter key (${KEYS.join(", ")})`);
    if (fields.has(k)) bad(file, k, "given twice");
    fields.set(k, v.trim());
  }
  for (const k of KEYS) if (!fields.has(k)) bad(file, k, "missing");
  const slug = fields.get("slug") as string;
  if (!SLUG.test(slug)) bad(file, "slug", `${slug} is not a slug`);
  if (file !== `${slug}.md`) bad(file, "slug", `must match the file name (${slug}.md)`);
  const summary = fields.get("summary") as string;
  if (summary.length > SUMMARY_MAX) bad(file, "summary", `${summary.length} characters, at most ${SUMMARY_MAX}`);
  const version = Number(fields.get("version"));
  if (!Number.isInteger(version) || version < 1) bad(file, "version", "must be a positive integer");
  if (tokensOf(raw) > TOPIC_MAX_TOKENS) bad(file, "", `${tokensOf(raw)} tokens, at most ${TOPIC_MAX_TOKENS}`);
  const text = (m[2] as string).trim();
  if (text === "") bad(file, "", "no text");
  return { slug, title: fields.get("title") as string, summary, version, text };
}

/** The topics in `dir` (the bundled `skills/` by default), by slug, in name order. */
export function loadTopics(dir: URL = new URL("./skills/", import.meta.url)): ReadonlyMap<string, Topic> {
  const topics = new Map<string, Topic>();
  for (const f of readdirSync(dir).filter((n) => n.endsWith(".md")).sort()) {
    const t = parseTopic(f, readFileSync(new URL(f, dir), "utf8"));
    topics.set(t.slug, t);
  }
  return topics;
}

export const BUNDLED_TOPICS: ReadonlyMap<string, Topic> = loadTopics();

/** A pack topic's id, `@pub/pack:slug`; a bare slug is a bundled topic's. */
export const isPackTopic = (name: string): boolean => name.startsWith("@");

/** Every role's bare `prompt.skills` names a bundled topic: else `ROLE_INVALID`, failing the server's start (a pack topic is checked at use). */
export function checkRoleTopics(roles: ReadonlyMap<string, Role>, topics: ReadonlyMap<string, Topic>): void {
  for (const role of roles.values()) {
    role.prompt.skills.forEach((s, i) => {
      if (isPackTopic(s) || topics.has(s)) return;
      const file = `${role.name}.json`;
      throw finError("ROLE_INVALID", `role file ${file}: prompt.skills[${i}]: no fin guide topic named ${s}`, { file, field: `prompt.skills[${i}]`, reason: `no topic ${s}` }, `name a topic in agent/skills/ or add ${s}.md there`);
    });
  }
}

/** The role's topics, in the role's order. */
const topicsOf = (role: Role, topics: ReadonlyMap<string, Topic>): Topic[] => role.prompt.skills.flatMap((s) => topics.get(s) ?? []);

/**
 * The prompt's topic block: each of the role's topics by slug (a pack's, its qualified id) and
 * summary, and how to fetch one. None without topics. At most `BLOCK_MAX_TOKENS`: topics that do
 * not fit are counted in a last line that points to `fin guide`, which lists them all.
 */
export function topicBlock(role: Role, topics: ReadonlyMap<string, Topic>): string {
  const own = topicsOf(role, topics);
  if (own.length === 0) return "";
  const head = ["# Skill topics", "", "Short guides to this role's work; fetch one with `fin guide <topic>`:", ""];
  const lines = own.map((t) => `- ${t.slug}: ${t.summary}`);
  const shown = (k: number) => (k === own.length ? lines : [...lines.slice(0, k), `- … and ${own.length - k} more: \`fin guide\` lists them`]);
  let k = own.length;
  while (k > 0 && tokensOf([...head, ...shown(k)].join("\n")) > BLOCK_MAX_TOKENS) k--;
  return [...head, ...shown(k)].join("\n");
}

/** The role's prompt as every harness receives it: its text, then its topic block (never a topic's text). */
export function rolePromptOf(role: Role, topics: ReadonlyMap<string, Topic> = BUNDLED_TOPICS): string {
  const block = topicBlock(role, topics);
  return block === "" ? role.prompt.text : `${role.prompt.text}\n\n${block}`;
}

export type GuideAnswer =
  | { readonly kind: "list"; readonly serverVersion: string; readonly topics: ReadonlyArray<{ slug: string; title: string; summary: string }> }
  | { readonly kind: "topic"; readonly serverVersion: string; readonly topic: { slug: string; title: string; revision: number; text: string } };

/**
 * `agent.guide`: `role` is the calling session's role (undefined for a person, who lists every
 * topic). The chain has checked `project.read` and the project's reach.
 */
export function guide(topics: ReadonlyMap<string, Topic>, role: Role | undefined, topic: string | undefined): Effect.Effect<GuideAnswer, FinError> {
  return Effect.suspend((): Effect.Effect<GuideAnswer, FinError> => {
    const listed = role === undefined ? [...new Set(topics.values())] : topicsOf(role, topics);
    if (topic === undefined) {
      return Effect.succeed({ kind: "list", serverVersion: SERVER_VERSION, topics: listed.map(({ slug, title, summary }) => ({ slug, title, summary })) });
    }
    const t = topics.get(topic);
    if (t === undefined) {
      // §4.4 step 6: a bare slug only packs define (no bare key reaches them) names their qualified
      // ids, from the topics this caller may see, so a developer pack's stays unknown to an agent.
      const candidates = topic.startsWith("@") ? [] : [...topics.keys()].filter((k) => k.startsWith("@") && k.slice(k.indexOf(":") + 1) === topic).sort();
      if (candidates.length > 0) {
        return Effect.fail(finError("NAME_UNQUALIFIED", `no fin guide topic is named ${topic} without its pack`, { kind: "skill", name: topic, candidates }, `name the topic by its id: ${candidates.join(", ")}`));
      }
      const slugs = listed.map((x) => x.slug);
      return Effect.fail(finError("GUIDE_TOPIC_UNKNOWN", `no guide topic named ${topic}`, { topic, topics: slugs }, "run `fin guide` for the list, then `fin guide <topic>` with one of its slugs"));
    }
    return Effect.succeed({ kind: "topic", serverVersion: SERVER_VERSION, topic: { slug: t.slug, title: t.title, revision: t.version, text: t.text } });
  });
}
