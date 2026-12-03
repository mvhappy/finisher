// The agent content of the enabled packs (8J Tasks 9 to 11; plugins-first-class §3.2, §4.4): the
// seam the consumers read, so they do not depend on how a manifest's `roles`, `prompts` and
// `skills` reach the server. Each accessor lists the **validated** definitions of every enabled
// pack, each with its qualified id (`@publisher/name:<local>`) and where the pack comes from.
// Disabled and revoked packs are not listed: their content does not exist for a consumer.
//
// A definition here has already passed install validation (Task 8), so a consumer checks only
// what needs the rest of the server (a prompt's role, a skill's use), at use.
import { lstatSync } from "node:fs";
import { join } from "node:path";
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
  /**
   * The packs installed but off (disabled, revoked or crash-looped) that would serve the bare name
   * `local` of `kind` if on: those a short name may reach (`shortName.flag`), read from their
   * installed rows and folders. Only an error's fix asks (fc §2.5 "no kernel fallback hides a
   * disabled pack", P0 Decision 8); none for content that is not read from installed rows.
   */
  heldOff?(kind: AgentKind, local: string): readonly string[];
}

/** The agent content kinds, by their `contributes` key. */
export type AgentKind = "roles" | "prompts" | "skills";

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
  /** The folder's reader (default fin-node's `packAgentContent`; a test's seam). */
  readonly read?: (dir: string) => ReturnType<typeof packAgentContent>;
}

/** What one row's folder held when last read: the folder, the stats of the files read, the definitions. */
interface FolderRead {
  readonly dir: string;
  readonly files: readonly string[];
  readonly print: string;
  readonly roles: readonly PackDefinition<RoleDefinition>[];
  readonly prompts: readonly PackDefinition<SavedPrompt>[];
  readonly skills: readonly PackDefinition<Skill>[];
}

/** One path's stats, a link never followed; `-` when it cannot be read. */
function statOf(path: string): string {
  try {
    const s = lstatSync(path, { bigint: true });
    return `${s.ino}:${s.size}:${s.mtimeNs}:${s.ctimeNs}:${s.isSymbolicLink() ? "l" : s.isDirectory() ? "d" : "f"}`;
  } catch {
    return "-";
  }
}

/**
 * The stats of the folder `dir`, of every folder on the way to each of `files` and of the files
 * themselves, a link never followed: a file or folder deleted, replaced or edited changes it.
 */
function printOf(dir: string, files: readonly string[]): string {
  const paths = new Set<string>([dir]);
  for (const f of files) {
    const parts = f.split("/");
    for (let i = 1; i <= parts.length; i++) paths.add(join(dir, ...parts.slice(0, i)));
  }
  return [...paths].map((p) => `${p}=${statOf(p)}`).join("|");
}

/** Whether a fingerprint holds a path that could not be read. */
const missing = (print: string): boolean => print.split("|").some((e) => e.endsWith("=-"));

/**
 * The enabled plugins' validated `contributes.roles`, `prompts` and `skills` (8J Tasks 9 to 11), read from each one's folder by
 * fin-node's `packAgentContent` as install validation read them (no symbolic link below the
 * folder followed), each with the provenance its row gives (`provenance.ts`). A plugin that is
 * disabled, revoked or crash-looped lists nothing; one whose folder no longer holds what was
 * validated, or whose manifest names another plugin than its row, lists nothing and is logged
 * once. Every lookup checks the folder, the folders on the way and the files its definitions came
 * from (their stats, never their text) and reads it again when one changed, so a file deleted or
 * edited after a read is never served from the cache; a read the folder changed under is neither
 * served nor cached (`load`). The rows are read again when they change.
 */
export function manifestPackContent(d: ManifestPackDeps): LivePackContent {
  let ready = false;
  let stale = true;
  let seen = "";
  let rows: readonly InstalledFull[] = [];
  const folders = new Map<string, FolderRead>();
  const logged = new Set<string>();
  d.onChange(() => {
    stale = true;
  });
  const refuse = (row: InstalledFull, file: string, reason: string, message: string): undefined => {
    const once = `${row.id}\n${row.dir}\n${file}\n${reason}`;
    const who = diagnostics.inClear(row) ? row.id : "an installed plugin";
    if (!logged.has(once)) d.log(`the agent content of ${who} is not used: ${file === "" ? "its folder" : file}: ${reason}: ${message}`);
    logged.add(once);
    return undefined;
  };
  const read = (row: InstalledFull, dir: string): ReturnType<typeof packAgentContent> | undefined => {
    try {
      return (d.read ?? packAgentContent)(dir);
    } catch (e) {
      return refuse(row, "", "dir", (e as Error).message);
    }
  };
  /**
   * The folder read so that what is cached is what its fingerprint describes: a first read finds
   * the files, the fingerprint is taken, the folder is read again and fingerprinted again. Any
   * difference, or a path that cannot be read, means the folder changed under the read: nothing is
   * served for this lookup and nothing is cached, so the next lookup reads it afresh.
   */
  const load = (row: InstalledFull, dir: string): FolderRead | undefined => {
    const first = read(row, dir);
    if (first === undefined) return undefined;
    if (!first.ok) return refuse(row, first.file, first.reason, first.message);
    const before = printOf(dir, first.files);
    const got = read(row, dir);
    if (got === undefined) return undefined;
    if (!got.ok) return refuse(row, got.file, got.reason, got.message);
    const print = printOf(dir, got.files);
    if (print !== before || missing(print)) return undefined;
    // The folder is the row's plugin's: its manifest names the row's id, which every id here is under.
    if (got.id !== row.id) return refuse(row, "finisher-plugin.json", "idMismatch", "the manifest names another plugin than the installed row");
    const named = shortName.flag(row);
    const source = row.source as PackSource;
    const entry = <T>(local: string, f: { readonly definition: T; readonly sha256: string }): PackDefinition<T> => ({ id: idOf(row.id, local), pack: row.id, local, source, shortName: named, sha256: f.sha256, definition: f.definition });
    const roles = got.roles.map((f) => entry(f.definition.name, f));
    const prompts = got.prompts.map((f) => entry(f.definition.name, f));
    const skills = got.skills.map((f) => entry(f.definition.slug, f));
    return { dir, files: got.files, print, roles, prompts, skills };
  };
  const folder = (row: InstalledFull): FolderRead | undefined => {
    let dir: string;
    try {
      dir = d.dirOf(row);
    } catch (e) {
      return refuse(row, "", "dir", (e as Error).message);
    }
    const prev = folders.get(row.id);
    if (prev !== undefined && prev.dir === dir && printOf(dir, prev.files) === prev.print) return prev;
    folders.delete(row.id);
    const next = load(row, dir);
    if (next !== undefined) folders.set(row.id, next);
    return next;
  };
  const current = (): readonly FolderRead[] => {
    if (!ready) return [];
    const key = d.key();
    if (stale || key !== seen) {
      stale = false;
      seen = key;
      rows = d.rows().filter((r) => r.enabled && r.state === "active");
      for (const id of [...folders.keys()]) if (!rows.some((r) => r.id === id)) folders.delete(id);
    }
    return rows.flatMap((r) => folder(r) ?? []);
  };
  /**
   * The bare-name packs an owner disabled that list `local` of `kind` (read now: an error path only,
   * nothing cached). An enabled pack that failed to load is not one: enabling it would not help.
   */
  const heldOff = (kind: AgentKind, local: string): readonly string[] => {
    if (!ready) return [];
    const off = d.rows().filter((r) => !r.enabled && shortName.flag(r));
    return off
      .filter((row) => {
        try {
          const got = (d.read ?? packAgentContent)(d.dirOf(row));
          if (!got.ok || got.id !== row.id) return false;
          const names = kind === "skills" ? got.skills.map((f) => f.definition.slug) : (kind === "roles" ? got.roles : got.prompts).map((f) => f.definition.name);
          return names.includes(local);
        } catch {
          return false;
        }
      })
      .map((r) => r.id)
      .sort();
  };
  return {
    heldOff,
    prompts: () => current().flatMap((f) => f.prompts),
    roles: () => current().flatMap((f) => f.roles),
    skills: () => current().flatMap((f) => f.skills),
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
