// The agent content of the enabled packs (8J Tasks 9 to 11; plugins-first-class §3.2, §4.4): the
// seam the consumers read, so they do not depend on how a manifest's `roles`, `prompts` and
// `skills` reach the server. Each accessor lists the **validated** definitions of every enabled
// pack, each with its qualified id (`@publisher/name:<local>`) and where the pack comes from.
// Disabled and revoked packs are not listed: their content does not exist for a consumer.
//
// A definition here has already passed install validation (Task 8), so a consumer checks only
// what needs the rest of the server (a prompt's role, a skill's use), at use.
import type { RoleDefinition, SavedPrompt, Skill } from "@finisher/core-types";
import { packAgentContent, parseRole, parseSavedPrompt, parseSkill } from "@finisher/fin-node";
import { diagnostics, shortName } from "../../plugins/provenance.ts";
import type { InstalledFull } from "../../plugins/tables.ts";

/**
 * Where a pack comes from, for display. Host code never compares it (fc §2.3, `check-private-door`):
 * whether a definition may take a short name is `shortName`, decided where the row is read.
 */
export type PackSource = "bundled" | "registry" | "dev";

/**
 * Who asks for pack content: an agent or MCP caller (a session, or a call from an agent's process)
 * sees no developer pack's definitions (fc §2.3 "Visible to `agent` and `mcp` principals",
 * `provenance.ts` `agentVisible`); a person sees every enabled pack's.
 */
export interface Viewer {
  readonly agent?: boolean;
}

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

export interface PackContent {
  /** The saved prompts of every enabled pack. */
  prompts(): readonly PackDefinition<SavedPrompt>[];
  /** The roles of every enabled pack. */
  roles(): readonly PackDefinition<RoleDefinition>[];
  /** The skills of every enabled pack. */
  skills(): readonly PackDefinition<Skill>[];
}

const idOf = (pack: string, local: string) => `${pack}:${local}`;

/** No pack content: the server before its manifests are read. */
export const NO_PACK_CONTENT: PackContent = { prompts: () => [], roles: () => [], skills: () => [] };

/** The content the server reads from its installed plugins (`manifestPackContent`). */
export interface LivePackContent extends PackContent {
  /**
   * Reads the enabled packs now. The server calls it once its plugins are settled at start (the
   * bundled ones installed or updated); until then nothing is listed, as before any manifest is read.
   */
  refresh(): void;
}

/** What the manifest-backed content reads. */
export interface ManifestPackDeps {
  /** Every installed plugin's row, with its folder. */
  readonly rows: () => readonly InstalledFull[];
  /** A cheap key of the rows' state: a changed key reads them again (`control.db`'s rows, any writer). */
  readonly key: () => string;
  /** Called when the plugins' rows change through this server (`PluginTables.onChange`). */
  readonly onChange: (f: () => void) => void;
  /** A row's folder, absolute (`storeDirOf`); throws for a row with none. */
  readonly dirOf: (row: InstalledFull) => string;
  readonly log: (message: string) => void;
}

/**
 * The enabled plugins' validated `contributes.roles`, `prompts` and `skills` (8J Tasks 9 to 11), read from each one's folder by
 * fin-node's `packAgentContent` as install validation read them, each with the provenance its row
 * gives (`provenance.ts`). A plugin that is disabled, revoked or crash-looped lists nothing; one
 * whose folder no longer holds what was validated lists nothing and is logged once. Read again
 * when the rows change, never per call.
 */
export function manifestPackContent(d: ManifestPackDeps): LivePackContent {
  let ready = false;
  let stale = true;
  let seen = "";
  let roles: PackDefinition<RoleDefinition>[] = [];
  let prompts: PackDefinition<SavedPrompt>[] = [];
  let skills: PackDefinition<Skill>[] = [];
  const logged = new Set<string>();
  d.onChange(() => {
    stale = true;
  });
  const read = (): void => {
    roles = [];
    prompts = [];
    skills = [];
    for (const row of d.rows()) {
      if (!row.enabled || row.state !== "active") continue;
      const who = diagnostics.inClear(row) ? row.id : "an installed plugin";
      let got: ReturnType<typeof packAgentContent>;
      try {
        got = packAgentContent(d.dirOf(row));
      } catch (e) {
        got = { ok: false, file: "", reason: "dir", message: (e as Error).message };
      }
      if (!got.ok) {
        const once = `${row.id}\n${row.dir}`;
        if (!logged.has(once)) d.log(`the agent content of ${who} is not used: ${got.file === "" ? "its folder" : got.file}: ${got.reason}: ${got.message}`);
        logged.add(once);
        continue;
      }
      const named = shortName.flag(row);
      const source = row.source as PackSource;
      const entry = <T>(local: string, f: { readonly definition: T; readonly sha256: string }): PackDefinition<T> => ({ id: idOf(row.id, local), pack: row.id, local, source, shortName: named, sha256: f.sha256, definition: f.definition });
      roles.push(...got.roles.map((f) => entry(f.definition.name, f)));
      prompts.push(...got.prompts.map((f) => entry(f.definition.name, f)));
      skills.push(...got.skills.map((f) => entry(f.definition.slug, f)));
    }
  };
  const current = (): void => {
    if (!ready) return;
    const key = d.key();
    if (!stale && key === seen) return;
    stale = false;
    seen = key;
    read();
  };
  return {
    prompts: () => (current(), prompts),
    roles: () => (current(), roles),
    skills: () => (current(), skills),
    refresh: () => {
      ready = true;
      stale = true;
      current();
    },
  };
}

/** A pack of an in-memory `PackContent`: definitions as their files would hold them. */
export interface InMemoryPack {
  /** `@publisher/name`. */
  readonly pack: string;
  readonly source: PackSource;
  readonly prompts?: readonly unknown[];
  readonly roles?: readonly unknown[];
  readonly skills?: readonly Skill[];
}

/** A definition's text (a file's, or its JSON value) through fin-node's parser, as install validation reads it (a bad one throws: a test's mistake). */
function parsed<T>(read: (json: string) => { readonly ok: true; readonly definition: T; readonly sha256: string } | { readonly ok: false; readonly field: string; readonly message: string }, raw: unknown, pack: string): { definition: T; sha256: string } {
  const r = read(typeof raw === "string" ? raw : JSON.stringify(raw));
  if (!r.ok) throw new Error(`in-memory pack ${pack}: ${r.field}: ${r.message}`);
  return { definition: r.definition, sha256: r.sha256 };
}

/** A `PackContent` over fixed packs, for tests; definitions are parsed with the crate's validation. */
export function inMemoryPackContent(packs: readonly InMemoryPack[]): PackContent {
  const prompts: PackDefinition<SavedPrompt>[] = [];
  const roles: PackDefinition<RoleDefinition>[] = [];
  const skills: PackDefinition<Skill>[] = [];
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
      // The skill as its file would hold it, through the crate's parser (its hash the file's).
      const file = `---\nslug: ${s.slug}\ntitle: ${s.title}\nsummary: ${s.summary}\nversion: ${s.version}\n---\n\n${s.text}\n`;
      const { definition, sha256 } = parsed<Skill>(parseSkill, file, p.pack);
      skills.push({ id: idOf(p.pack, definition.slug), pack: p.pack, local: definition.slug, source: p.source, shortName: named, sha256, definition });
    }
  }
  return { prompts: () => prompts, roles: () => roles, skills: () => skills };
}
