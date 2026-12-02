// Types of `agent-content.js`: role and saved-prompt files checked by `fin-plugin-api`.
import type { RoleDefinition, SavedPrompt } from "@finisher/core-types";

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
