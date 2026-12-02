// The agent-facing content of installed packs (8J Tasks 9–11; plugins-first-class §3.2): the
// roles, saved prompts and skills each pack contributes, under their qualified ids
// (`@pub/pack:name`, §4.4), each with its pack and its definition as install validation
// accepted it. The catalogues (`roles.ts`, `prompts.ts`, `skills.ts` beside this file) read
// packs only through this seam, so what a pack is (its manifest, its folder, whether it is
// bundled or enabled) stays the plugin host's, and a pack's definition is the same one whichever
// catalogue asks.
//
// `MemoryPackContent` holds them in memory: the tests', and the server's until Task 8 types
// `roles`, `prompts` and `skills` in manifests.
// T8: the manifest-backed `PackContent` plugs in here: each enabled-or-disabled installed pack's
// `contributes.roles` files, read from its folder and checked by fin-node's `packRole` (as
// `Registry.packStyle` reads a style), its prompts and skills likewise.
import type { RoleDefinition, SavedPrompt } from "@finisher/core-types";
import { packRole } from "@finisher/fin-node";
import { finError } from "../../errors.ts";

/** The pack a definition comes from. */
export interface PackOf {
  /** `@publisher/name`. */
  readonly id: string;
  /** A bundled plugin's (installed and updated with the app): only these reach short names (§4.4 step 5). */
  readonly bundled: boolean;
  /** Whether the pack is enabled now; a disabled pack's definitions are listed, never used. */
  readonly enabled: boolean;
}

/** One definition of a pack. */
export interface PackItem<D> {
  /** The qualified id, `<pack>:<name>`. */
  readonly id: string;
  readonly pack: PackOf;
  /** The local name. */
  readonly name: string;
  readonly definition: D;
  /** The SHA-256 (hex) of the definition's RFC 8785 canonical JSON (plan Decision 7). */
  readonly sha256: string;
}

/** A skill (`fin guide` topic) as a pack ships it. T8: the generated `SkillDefinition` replaces this. */
export interface PackSkillDefinition {
  readonly slug: string;
  readonly title: string;
  readonly summary: string;
  readonly version: number;
  readonly text: string;
}

export type PackRole = PackItem<RoleDefinition>;
export type PackPrompt = PackItem<SavedPrompt>;
export type PackSkill = PackItem<PackSkillDefinition>;

/** Every installed pack's agent-facing definitions, read when asked (a pack may be enabled or disabled between calls). */
export interface PackContent {
  roles(): readonly PackRole[];
  prompts(): readonly PackPrompt[];
  skills(): readonly PackSkill[];
}

/** A pack's role file checked by fin-node (`packRole`): its definition, qualified id and hash; `ROLE_INVALID` for a bad one. */
export function packRoleOf(pack: PackOf, text: string): PackRole {
  const parsed = packRole(pack.id, text);
  const file = `${pack.id} role`;
  if (!parsed.ok) {
    throw finError("ROLE_INVALID", `${file}: ${parsed.field === "" ? "" : `${parsed.field}: `}${parsed.message}`, { file, field: parsed.field, reason: parsed.reason }, `fix the pack's role (role schema v1, fin_plugin_api::definitions)`);
  }
  return { id: parsed.id, pack, name: parsed.definition.name, definition: parsed.definition, sha256: parsed.sha256 };
}

/** Pack content held in memory (module docs): a pack's state changes with `setEnabled`. */
export class MemoryPackContent implements PackContent {
  readonly #roles: readonly PackRole[];
  readonly #prompts: readonly PackPrompt[];
  readonly #skills: readonly PackSkill[];
  readonly #enabled = new Map<string, boolean>();

  constructor(items: { readonly roles?: readonly PackRole[]; readonly prompts?: readonly PackPrompt[]; readonly skills?: readonly PackSkill[] } = {}) {
    this.#roles = items.roles ?? [];
    this.#prompts = items.prompts ?? [];
    this.#skills = items.skills ?? [];
  }

  /** Enables or disables every definition of pack `id`. */
  setEnabled(id: string, enabled: boolean): void {
    this.#enabled.set(id, enabled);
  }

  #now<D>(items: readonly PackItem<D>[]): readonly PackItem<D>[] {
    return items.map((x) => {
      const enabled = this.#enabled.get(x.pack.id);
      return enabled === undefined || enabled === x.pack.enabled ? x : { ...x, pack: { ...x.pack, enabled } };
    });
  }

  roles(): readonly PackRole[] {
    return this.#now(this.#roles);
  }

  prompts(): readonly PackPrompt[] {
    return this.#now(this.#prompts);
  }

  skills(): readonly PackSkill[] {
    return this.#now(this.#skills);
  }
}

/** No pack content: a server with no packs. */
export const NO_PACK_CONTENT: PackContent = new MemoryPackContent();
