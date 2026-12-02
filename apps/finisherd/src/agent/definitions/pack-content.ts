// The agent content of the enabled packs (8J Tasks 9 to 11; plugins-first-class §3.2, §4.4): the
// seam the consumers read, so they do not depend on how a manifest's `roles`, `prompts` and
// `skills` reach the server. Each accessor lists the **validated** definitions of every enabled
// pack, each with its qualified id (`@publisher/name:<local>`) and where the pack comes from.
// Disabled and revoked packs are not listed: their content does not exist for a consumer.
//
// A definition here has already passed install validation (Task 8), so a consumer checks only
// what needs the rest of the server (a prompt's role, a skill's use), at use.
import { createHash } from "node:crypto";
import type { RoleDefinition, SavedPrompt } from "@finisher/core-types";
import { parseRole, parseSavedPrompt } from "@finisher/fin-node";
import { shortName } from "../../plugins/provenance.ts";

/**
 * Where a pack comes from, for display. Host code never compares it (fc §2.3, `check-private-door`):
 * whether a definition may take a short name is `shortName`, decided where the row is read.
 */
export type PackSource = "bundled" | "registry" | "dev";

/** One definition of a pack, with its identity. */
export interface PackDefinition<T> {
  /** The qualified id, `@publisher/name:<local>`. */
  readonly id: string;
  /** The pack, `@publisher/name`. */
  readonly pack: string;
  /** The local name, `[a-z0-9][a-z0-9-]{0,63}`. */
  readonly local: string;
  readonly source: PackSource;
  /**
   * fc §2.3 "A short name without an alias" (§4.4 step 5): a bare name may reach this pack's
   * definitions. True for a pack that comes with the app, false for a registry or developer
   * pack's, which are reached by their qualified ids only (`provenance.ts` `shortName.flag`).
   */
  readonly shortName: boolean;
  /** The SHA-256 (hex) of the definition's RFC 8785 canonical JSON (a session records it, Task 12). */
  readonly sha256: string;
  readonly definition: T;
}

/** A skill: a `fin guide` topic (Task 11). */
// T8: replaced by the generated `SkillDefinition` once `definitions/skill.rs` exists.
export interface PackSkill {
  readonly slug: string;
  readonly title: string;
  readonly summary: string;
  readonly version: number;
  /** The topic's text. */
  readonly text: string;
}

export interface PackContent {
  /** The saved prompts of every enabled pack. */
  prompts(): readonly PackDefinition<SavedPrompt>[];
  /** The roles of every enabled pack. */
  roles(): readonly PackDefinition<RoleDefinition>[];
  /** The skills of every enabled pack. */
  skills(): readonly PackDefinition<PackSkill>[];
}

/** No pack content: the server before its manifests are read. */
export const NO_PACK_CONTENT: PackContent = { prompts: () => [], roles: () => [], skills: () => [] };

// T8: the manifest-backed `PackContent` plugs in here (the enabled plugin rows' validated
// `contributes.roles|prompts|skills`, read as `Registry.packStyle` reads a pack's definition);
// `wiring.ts` builds it where it now takes `NO_PACK_CONTENT` unless a test hands one over.

/** A pack of an in-memory `PackContent`: definitions as their files would hold them. */
export interface InMemoryPack {
  /** `@publisher/name`. */
  readonly pack: string;
  readonly source: PackSource;
  readonly prompts?: readonly unknown[];
  readonly roles?: readonly unknown[];
  readonly skills?: readonly PackSkill[];
}

const idOf = (pack: string, local: string) => `${pack}:${local}`;

/** A definition's text through fin-node's parser, as install validation reads it (a bad one throws: a test's mistake). */
function parsed<T>(read: (json: string) => { readonly ok: true; readonly definition: T; readonly sha256: string } | { readonly ok: false; readonly field: string; readonly message: string }, raw: unknown, pack: string): { definition: T; sha256: string } {
  const r = read(JSON.stringify(raw));
  if (!r.ok) throw new Error(`in-memory pack ${pack}: ${r.field}: ${r.message}`);
  return { definition: r.definition, sha256: r.sha256 };
}

/** A `PackContent` over fixed packs, for tests; definitions are parsed with the crate's validation. */
export function inMemoryPackContent(packs: readonly InMemoryPack[]): PackContent {
  const prompts: PackDefinition<SavedPrompt>[] = [];
  const roles: PackDefinition<RoleDefinition>[] = [];
  const skills: PackDefinition<PackSkill>[] = [];
  for (const p of packs) {
    const named = shortName.flag(p);
    for (const raw of p.prompts ?? []) {
      const { definition, sha256 } = parsed<SavedPrompt>(parseSavedPrompt, raw, p.pack);
      prompts.push({ id: idOf(p.pack, definition.name), pack: p.pack, local: definition.name, source: p.source, shortName: named, sha256, definition });
    }
    for (const raw of p.roles ?? []) {
      const { definition, sha256 } = parsed<RoleDefinition>(parseRole, raw, p.pack);
      roles.push({ id: idOf(p.pack, definition.name), pack: p.pack, local: definition.name, source: p.source, shortName: named, sha256, definition });
    }
    for (const s of p.skills ?? []) {
      // T8: the skill's hash is the crate's, once there is one.
      const sha256 = createHash("sha256").update(JSON.stringify(s)).digest("hex");
      skills.push({ id: idOf(p.pack, s.slug), pack: p.pack, local: s.slug, source: p.source, shortName: named, sha256, definition: s });
    }
  }
  return { prompts: () => prompts, roles: () => roles, skills: () => skills };
}
