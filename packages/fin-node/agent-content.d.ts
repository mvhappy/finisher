// Types of `agent-content.js`: role and saved-prompt files checked by `fin-plugin-api`.
import type { RoleDefinition, SavedPrompt, Skill } from "@finisher/core-types";

/** Why a definition file is refused: the field (`rules[0].id`, `""` for the file), a stable reason, words. */
export interface DefinitionRefused {
  readonly ok: false;
  readonly field: string;
  /** `notJson`, `unknownField`, `reservedId`, `unknownSlot`, ... (`fin_plugin_api::definitions::Problem`). */
  readonly reason: string;
  readonly message: string;
}

/** A definition and the SHA-256 (hex) of its file's RFC 8785 canonical JSON. */
export interface DefinitionParsed<T> {
  readonly ok: true;
  readonly definition: T;
  readonly sha256: string;
}

/** A role file's text, parsed and checked in Rust (8J Task 7). */
export declare function parseRole(json: string): DefinitionParsed<RoleDefinition> | DefinitionRefused;

/** A saved prompt's text, parsed and checked in Rust (8J Task 7). */
export declare function parseSavedPrompt(json: string): DefinitionParsed<SavedPrompt> | DefinitionRefused;

/** A pack's role file, checked as `parseRole` does, with its qualified id `<pack>:<name>`; `{field: "pack", reason: "notPack"}` for a `pack` that is no plugin id (8J Task 9). */
export declare function packRole(pack: string, json: string): (DefinitionParsed<RoleDefinition> & { readonly id: string }) | DefinitionRefused;

/** One definition of a pack and its hash, as `parseRole` answers it. */
export interface PackFile<T> {
  readonly definition: T;
  readonly sha256: string;
}

/**
 * An installed plugin's agent-facing content, read from its folder (absolute: a store folder or a
 * developer plugin's own): each file its manifest lists under a kind the host consumes, parsed as
 * install validation parses it (8J Tasks 9 to 11). A folder that no longer holds what was
 * validated is refused whole, naming the file (`""` for the folder) and why. `files` is every package
 * path read, the manifest first. A symbolic link below the folder is never followed.
 */
export declare function packAgentContent(dir: string):
  | { readonly ok: true; readonly id: string; readonly files: readonly string[]; readonly roles: readonly PackFile<RoleDefinition>[]; readonly prompts: readonly PackFile<SavedPrompt>[]; readonly skills: readonly PackFile<Skill>[] }
  | { readonly ok: false; readonly file: string; readonly reason: string; readonly message: string; readonly problem?: Omit<DefinitionRefused, "ok"> };

/** A skill file's text (Markdown with its front matter), parsed and checked in Rust (8J Task 11); `sha256` is the file's bytes'. */
export declare function parseSkill(text: string): DefinitionParsed<Skill> | DefinitionRefused;
