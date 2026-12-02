// The seam between agent content and the packs that carry it (8J Tasks 9–11; plugins-first-class
// §3.2, §4.4): what the roles, saved-prompt and `fin guide` readers ask for, and nothing else.
// Each accessor answers the **enabled** packs' items, already validated, each under its qualified
// id (`@pub/pack:local`) with the pack it came from; a disabled or removed pack's items are not
// in the answer, so a reference to one is a problem *at use* (never at start).
//
// - **Skills** (Task 11, this file's `PackSkill`): a pack's `fin guide` topic, front matter
//   fields plus its text, the shape Task 8's generated type will have.
// - **Roles and prompts** (Tasks 9 and 10) fill their accessors on their own branches; their
//   types here are the placeholders `id`, `pack`, `name` and the definition left opaque.
//
// T8: the manifest-backed implementation plugs in here (enabled packs' `contributes.skills`,
// parsed and validated by `fin-plugin-api`, read through fin-node); until Task 8 (#882) lands,
// `NO_PACK_CONTENT` is the production value and `memoryPackContent` serves tests.

/** A qualified id, `@publisher/pack:local` (§4.4). */
export type QualifiedId = `@${string}:${string}`;

/** A pack's `fin guide` topic (the shape of Task 8's generated skill type). */
export interface PackSkill {
  readonly id: QualifiedId;
  /** The pack it came from, `@publisher/pack`. */
  readonly pack: string;
  /** The local name, a slug (`id` is `<pack>:<slug>`). */
  readonly slug: string;
  readonly title: string;
  readonly summary: string;
  readonly version: number;
  /** The Markdown after the front matter. */
  readonly text: string;
}

/** A pack's saved prompt (Task 10 fills this in). */
export interface PackPrompt {
  readonly id: QualifiedId;
  readonly pack: string;
  readonly name: string;
  readonly definition: unknown;
}

/** A pack's role (Task 9 fills this in). */
export interface PackRole {
  readonly id: QualifiedId;
  readonly pack: string;
  readonly name: string;
  readonly definition: unknown;
}

export interface PackContent {
  prompts(): readonly PackPrompt[];
  roles(): readonly PackRole[];
  skills(): readonly PackSkill[];
}

/** No pack contributes anything (what a server without the manifest-backed source has). */
export const NO_PACK_CONTENT: PackContent = { prompts: () => [], roles: () => [], skills: () => [] };

/** An in-memory source: the items a test holds, read afresh by each call (a test may change them). */
export function memoryPackContent(items: { prompts?: () => readonly PackPrompt[]; roles?: () => readonly PackRole[]; skills?: () => readonly PackSkill[] } = {}): PackContent {
  return { prompts: items.prompts ?? (() => []), roles: items.roles ?? (() => []), skills: items.skills ?? (() => []) };
}
