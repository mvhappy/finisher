// `fin guide` topics from packs (8J Task 11; plugins-first-class §2.3, §3.2, §4.4; 7G OD9 lifted).
//
// - **Identity.** A pack's `skills` are `fin guide` topics under their qualified id,
//   `@pub/pack:slug`: that id is the topic's key and its `slug` in every answer. **A bare slug
//   reaches what comes with the app only** (§4.4 step 5): the host's own topic files and a
//   bundled pack's skills (`shortName`). A registry or developer pack's `timeline-basics`
//   neither shadows the bundled one nor answers to the bare name, so installing a pack changes
//   what no bare name means. A role's `prompt.skills` may name either spelling.
// - **Visibility** (fc §2.3 "Visible to `agent` and `mcp` principals": every source but developer
//   plugins, `provenance.ts` `agentVisible`; the spec lists no exception for `skills`): an agent
//   is not told of a developer pack's topic and cannot open it; the role prompt, which an agent
//   reads, names none. A person sees every enabled pack's.
// - **At use.** The topic set is built per call from the enabled packs (`PackContent`), so a pack
//   disabled or removed after a role named its topic leaves that topic unavailable (out of the
//   lists and the prompt's block, `GUIDE_TOPIC_UNKNOWN` when asked for), never a failed start.
// - **What the host re-checks** when it serves one (a pack's file was validated at install, but a
//   source the host did not validate is not trusted): the id is `<pack>:<slug>`, the slug is a
//   slug, the summary is one line of at most `SUMMARY_MAX` characters, the whole file (front
//   matter included, as `parseTopic` counts a bundled one) is at most `TOPIC_MAX_TOKENS`, the
//   text is not empty; a topic that fails any is left out. Its title, summary and text then go
//   through the path scrubber (fc §6.3 M2: pack-authored text reaches an agent with no location
//   of this host in it), the host's own folders first, and the scrubbed topic is held to the same
//   budget (a scrub can lengthen a short location): one past it is left out.
// - **The bundle's build check** (§4.4 step 5): two bundled packs defining one slug is a build
//   error at the server's start (`checkBundleTopicNames`); so is a role that comes with the app
//   (a bundled pack's) naming a bare slug no bundled pack defines (`checkRoleTopics`, the pack
//   validation of the bundle, run by `checkBundleTopics` once the packs are installed and read,
//   and by the build's check over the source tree). The app's own topics are `@finisher/agents`'s
//   (P0 Task 10); the host keeps none.
import { finError } from "../../errors.ts";
import { hostRoots } from "../../plugins/host/log.ts";
import { agentVisible } from "../../plugins/provenance.ts";
import { rootStripper, stripDataPaths } from "../../plugins/scrub.ts";
import { isPackTopic, SLUG, SUMMARY_MAX, TOPIC_MAX_TOKENS, tokensOf, type Topic } from "../guide.ts";
import type { Role } from "../roles.ts";
import type { Skill } from "@finisher/core-types";
import type { PackContent, PackDefinition, Viewer } from "./pack-content.ts";

const PACK = /^@[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}$/;

/** A topic as its file reads, for the budget (the front matter counts, as for a bundled topic). */
const fileOf = (s: Pick<Skill, "slug" | "title" | "summary" | "version" | "text">): string => `---\nslug: ${s.slug}\ntitle: ${s.title}\nsummary: ${s.summary}\nversion: ${s.version}\n---\n${s.text}`;

/** Whether the host serves `d` (the checks above). */
export function usable(d: PackDefinition<Skill>): boolean {
  const s = d.definition;
  return (
    PACK.test(d.pack) &&
    SLUG.test(s.slug) &&
    d.local === s.slug &&
    d.id === `${d.pack}:${s.slug}` &&
    s.title.trim() !== "" &&
    s.summary.trim() !== "" &&
    !s.summary.includes("\n") &&
    s.summary.length <= SUMMARY_MAX &&
    Number.isInteger(s.version) &&
    s.version >= 1 &&
    s.text.trim() !== "" &&
    tokensOf(fileOf(s)) <= TOPIC_MAX_TOKENS
  );
}

/**
 * The enabled packs' usable topics `viewer` may see, by qualified id, each scrubbed; a bundled
 * pack's also by its bare slug (the same topic, listed once). The first of a key wins.
 */
export function packTopics(content: PackContent, viewer: Viewer = {}, roots: (text: string) => string = rootStripper(hostRoots())): ReadonlyMap<string, Topic> {
  const scrub = (t: string) => stripDataPaths(t, roots);
  const topics = new Map<string, Topic>();
  for (const d of content.skills()) {
    if (topics.has(d.id) || !usable(d) || (viewer.agent === true && !agentVisible.toAgents(d))) continue;
    const s = d.definition;
    const topic: Topic = { slug: d.id, title: scrub(s.title), summary: scrub(s.summary), version: s.version, text: scrub(s.text).trim() };
    // The budget again after the scrub, which may lengthen a short location (`/a` is `<path>`).
    const served = { slug: s.slug, title: topic.title, summary: topic.summary, version: s.version, text: topic.text };
    if (topic.summary.length > SUMMARY_MAX || tokensOf(fileOf(served)) > TOPIC_MAX_TOKENS) continue;
    topics.set(d.id, topic);
    if (d.shortName && !topics.has(d.local)) topics.set(d.local, topic);
  }
  return topics;
}

/** Every topic a caller may ask for: the enabled packs' (`packTopics`). */
export function guideTopics(content: PackContent, viewer?: Viewer, roots?: (text: string) => string): ReadonlyMap<string, Topic> {
  return packTopics(content, viewer, roots);
}

/**
 * The bundle's build check (fc §4.4 step 5): no two topics that come with the app (the bundled
 * packs', `shortName`) share a slug. Throws at the server's start; a pack enabled later is not
 * here, its bare slug is simply not served (the first of a key wins).
 */
export function checkBundleTopicNames(content: PackContent): void {
  const seen = new Map<string, string[]>();
  for (const d of content.skills()) if (d.shortName) seen.set(d.local, [...(seen.get(d.local) ?? []), d.id]);
  for (const [slug, ids] of seen) {
    if (ids.length > 1) throw finError("INTERNAL", `fin guide topic ${slug} is defined more than once by what comes with the app (${ids.join(", ")}): a build error`, { kind: "skill", name: slug, ids });
  }
}

/**
 * The bundle's role check (`checkRoleTopics`, P0 Task 10: the check a bad bundled role file once
 * failed the start with, now the bundled packs' validation): every bare `prompt.skills` entry of
 * `roles` names a topic in `topics`; else `ROLE_INVALID {file, field, reason}`. A pack topic
 * (`@pub/pack:slug`) is checked at use.
 */
export function checkRoleTopics(roles: Iterable<{ readonly pack: string; readonly definition: Pick<Role, "name" | "prompt"> }>, topics: ReadonlyMap<string, Topic>): void {
  for (const { pack, definition: role } of roles) {
    role.prompt.skills.forEach((s, i) => {
      if (isPackTopic(s) && !s.startsWith(`${pack}:`)) return;
      if (topics.has(s)) return;
      const file = `${role.name}.json`;
      throw finError("ROLE_INVALID", `${pack} role file ${file}: prompt.skills[${i}]: no fin guide topic named ${s} comes with the app`, { file, field: `prompt.skills[${i}]`, reason: `no topic ${s}` }, `name a topic of a bundled pack, or add ${s}.md to ${pack}'s skills`);
    });
  }
}

/**
 * The start's topic checks, once the packs are read (§4.4 step 5): the bundle's slugs are unique,
 * and every bare `prompt.skills` entry of a role that comes with the app (a bundled pack's) names
 * a bundled pack's skill. A registry pack's skill answers to its id only, so it never satisfies a
 * bare slug.
 */
export function checkBundleTopics(content: PackContent): void {
  checkBundleTopicNames(content);
  const bundled: PackContent = { roles: () => content.roles().filter((r) => r.shortName), prompts: () => [], skills: () => content.skills().filter((r) => r.shortName) };
  checkRoleTopics(bundled.roles(), guideTopics(bundled));
}
