// The bundled `@finisher/agents` pack's files as tests read them (P0 Task 10): the server reads
// them only through the installed pack (`agent/content-wiring.ts`); a unit test that needs the
// app's roles, prompt or topics without a server reads the pack's folder here.
import { readdirSync, readFileSync } from "node:fs";
import type { SavedPrompt } from "@finisher/core-types";
import { parseSavedPrompt } from "@finisher/fin-node";
import { type InMemoryPack, inMemoryPackContent, type PackContent } from "../../src/agent/definitions/pack-content.ts";
import { loadTopics, type Topic } from "../../src/agent/guide.ts";
import { loadRoles, type Role } from "../../src/agent/roles.ts";

export const AGENTS_PACK = "@finisher/agents";
/** The pack's folder in the source tree. */
export const AGENTS_DIR = new URL("../../../../resources/plugins/bundled/agents/", import.meta.url);
export const ROLES_DIR = new URL("roles/", AGENTS_DIR);
export const PROMPTS_DIR = new URL("prompts/", AGENTS_DIR);
export const SKILLS_DIR = new URL("skills/", AGENTS_DIR);

/** The pack's seven roles by local name, ids `@finisher/agents:<name>`. */
export const BUNDLED_ROLES: ReadonlyMap<string, Role> = loadRoles(ROLES_DIR, AGENTS_PACK);
/** The pack's twenty topics by bare slug, as their files read. */
export const BUNDLED_TOPICS: ReadonlyMap<string, Topic> = loadTopics(SKILLS_DIR);

/** The pack's saved prompts, by name. */
export function bundledPrompts(): ReadonlyMap<string, SavedPrompt> {
  const out = new Map<string, SavedPrompt>();
  for (const f of readdirSync(PROMPTS_DIR).filter((n) => n.endsWith(".json")).sort()) {
    const p = parseSavedPrompt(readFileSync(new URL(f, PROMPTS_DIR), "utf8"));
    if (!p.ok) throw new Error(`${f}: ${p.message}`);
    out.set(p.definition.name, p.definition as SavedPrompt);
  }
  return out;
}

/** The pack as an in-memory pack (source `bundled`): its roles, prompts and skills as its files hold them. */
export function agentsPack(): InMemoryPack {
  const json = (dir: URL) => readdirSync(dir).filter((n) => n.endsWith(".json")).sort().map((f) => JSON.parse(readFileSync(new URL(f, dir), "utf8")) as unknown);
  return { pack: AGENTS_PACK, source: "bundled", roles: json(ROLES_DIR), prompts: json(PROMPTS_DIR), skills: [...BUNDLED_TOPICS.values()] };
}

/** A `PackContent` of the agents pack and `more` packs: what a server with the pack enabled lists. */
export function withAgentsPack(...more: InMemoryPack[]): PackContent {
  return inMemoryPackContent([agentsPack(), ...more]);
}
