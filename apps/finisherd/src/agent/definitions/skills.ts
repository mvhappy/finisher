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
//   of this host in it), the host's own folders first.
// - **The bundle's build check** (§4.4 step 5): two bundled sources defining one slug, the host's
//   files and the bundled packs' skills, is a build error at the server's start
//   (`checkBundleTopicNames`).
import { finError } from "../../errors.ts";
import { hostRoots } from "../../plugins/host/log.ts";
import { agentVisible } from "../../plugins/provenance.ts";
import { rootStripper, stripDataPaths } from "../../plugins/scrub.ts";
import { SLUG, SUMMARY_MAX, TOPIC_MAX_TOKENS, tokensOf, type Topic } from "../guide.ts";
import type { PackContent, PackDefinition, PackSkill } from "./pack-content.ts";

const PACK = /^@[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}$/;

/** Who is asking: an agent (a session, MCP, or a call from an agent's process) or a person. */
export interface GuideViewer {
  readonly agent: boolean;
}

/** The skill as its file reads, for the budget (the front matter counts, as for a bundled topic). */
const fileOf = (s: PackSkill): string => `---\nslug: ${s.slug}\ntitle: ${s.title}\nsummary: ${s.summary}\nversion: ${s.version}\n---\n${s.text}`;

/** Whether the host serves `d` (the checks above). */
export function usable(d: PackDefinition<PackSkill>): boolean {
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
export function packTopics(content: PackContent, viewer: GuideViewer = { agent: false }, roots: (text: string) => string = rootStripper(hostRoots())): ReadonlyMap<string, Topic> {
  const scrub = (t: string) => stripDataPaths(t, roots);
  const topics = new Map<string, Topic>();
  for (const d of content.skills()) {
    if (topics.has(d.id) || !usable(d) || (viewer.agent && !agentVisible.toAgents(d))) continue;
    const s = d.definition;
    const topic: Topic = { slug: d.id, title: scrub(s.title), summary: scrub(s.summary), version: s.version, text: scrub(s.text).trim() };
    topics.set(d.id, topic);
    if (d.shortName && !topics.has(d.local)) topics.set(d.local, topic);
  }
  return topics;
}

/** Every topic a caller may ask for: the bundled ones (as they are, and first), then the packs'. */
export function guideTopics(bundled: ReadonlyMap<string, Topic>, content: PackContent, viewer?: GuideViewer, roots?: (text: string) => string): ReadonlyMap<string, Topic> {
  const merged = new Map(bundled);
  for (const [k, t] of packTopics(content, viewer, roots)) if (!merged.has(k)) merged.set(k, t);
  return merged;
}

/**
 * The bundle's build check (fc §4.4 step 5): no two topics that come with the app, the host's
 * files (`host`, their slugs) and the bundled packs' (`shortName`), share a slug. Throws at the
 * server's start; a pack enabled later is not here, its bare slug is simply not served (the
 * first of a key wins).
 */
export function checkBundleTopicNames(host: Iterable<string>, content: PackContent): void {
  const seen = new Map<string, string[]>();
  for (const slug of host) seen.set(slug, [slug]);
  for (const d of content.skills()) if (d.shortName) seen.set(d.local, [...(seen.get(d.local) ?? []), d.id]);
  for (const [slug, ids] of seen) {
    if (ids.length > 1) throw finError("INTERNAL", `fin guide topic ${slug} is defined more than once by what comes with the app (${ids.join(", ")}): a build error`, { kind: "skill", name: slug, ids });
  }
}
