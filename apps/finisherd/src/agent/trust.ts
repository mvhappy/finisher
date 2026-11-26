// Rule files and project trust (sub-project 7B Decisions 4 and 6; spec §7.2, §9.4).
//
// - **Files.** Three layers are files: `managed` (`<server-data>/managed-settings.json`,
//   `agents.rules`; read-only to the server), `user` (`<server-data>/settings.json`,
//   `agents.rules`) and `project` (`finisher.rules.json` beside `finisher.project.json`,
//   `{"rules": […]}`). A rule in a file is `{id, effect, command, where?}`, as in a role file;
//   the reader fills `layer`, `source` (the file's name) and `createdAt` 0. Files are checked at
//   every decision, so an edit applies at once (`file-cache.ts`): each is opened and `fstat`ed,
//   and its parsed rules are kept by `(path, ino, size, mtime, ctime)`; any change re-reads it, hashing and
//   parsing the one buffer read (what is hashed is what applies). A file changed within
//   `RACY_MS` of being read is not kept (a second change in the same timestamp tick could keep
//   its key). A rule that does not decode is named in the error (`rule "<id>": …`).
// - **A layer that applies but cannot be read denies** every agent call (a synthetic rule
//   `<layer>.unreadable`, `deny **`): a broken file never silently drops the rules it held.
//   No file, or no `agents.rules` key, is no rules.
// - **Project trust.** The project file lives in the project folder and travels with it (an
//   agent could edit it), so it applies only once a person trusts it (`finisherd project trust`,
//   `agent.project.trust`), which records the file's hash (`sha256:<hex>` of its bytes, `none`
//   for no file) in `project_trust`. A file whose hash differs from the trusted one is ignored
//   (`changed`) until it is trusted again, and so is a trusted file since deleted (`deleted`) or
//   unreadable (`unreadable`); an untrusted project's rules do not apply at all, neither its
//   `deny` nor its `allow` (owner decision 2026-11-08). Trusting drops the record of each
//   remembered rule (`RuleStore.keepRemembered`) the file no longer holds as `remember` wrote it,
//   so one taken out and written back by hand lifts nothing. Trusting binds what the person saw: the
//   console lists the file with its hash and sends it back (`expectedHash`); a file changed in
//   between is refused (`INVALID_REQUEST {field: expectedHash, reason: changed}`). Trusting a
//   file that does not read as rules is refused, so a trusted file reads (unless a later
//   server's schema refuses one of its rules: it then denies, as an unreadable layer).
// - **Remembered rules** (owner decision 2026-11-24, #678): `finisher.remembered.json` beside it
//   (`remembered-file.ts`), what a `remember` at `project` scope writes, is read as more rules of
//   the `project` layer (source the file's name), and is not part of the trusted hash: it applies
//   whenever the project has a trust row on this server, whatever the rules file's state, and not
//   at all without one. Only exact entries are taken (`exactlyRememberable`, no `where`, effect
//   `allow` or `deny`): anything that can write the folder can deny named commands with it, never
//   `**`. Every other entry, and a file of another `version`, one that is not rules, a link or
//   unreadable, is skipped and listed (`skipped`), never a deny of everything; a file of another
//   version is a newer server's, and an older server never reads the file at all. Its allows lift
//   only with this server's record (`RuleStore.proves`), as every remembered allow. A record names
//   its file (agent 0017, #678 review): one of this file is proven only by this file's rule and
//   kept only while this file holds it, checked at every read of the project's rules
//   (`pruneRemembered`), whatever the rules file holds or whether it reads; dropped nothing when
//   this file cannot be read whole (a newer version). A hand edit is seen at this server's next
//   read: a line deleted and put back before then (a sync, a backup) was never seen gone, so the
//   revocation that sticks is `finisherd agent rules rm <id>` on the server that remembered it. A
//   record of the rules file (a remember before #678) is proven only by that file and kept at
//   trust while it holds it, as before.
// - **Portable entries** (#687 P1): the file's `portable` list holds `{id, effect, command}` with a
//   `PortableCommand` (`tool:<Tool>(${project}/<relative>)`, `portable-names.ts`), read as more
//   remembered rules under the same terms (exact, `allow` or `deny`, ids unique across both lists);
//   a bad entry is skipped and listed, a `portable` that is no list too (`{id: "portable"}`), never
//   the whole file. Their allows lift by their portable name only (`rules.ts`), their denies apply
//   expanded to this server's project folder (`expandPortable`). The file stays version 1.
// - **Refused segments** (#751): an entry of the portable shape (contracts `PortableShape`) whose
//   path segment holds a `:` or is a Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM0-9`,
//   `LPT0-9`, any case, with or without an extension; `portableSegmentRefused`) is skipped as
//   `refusedSegment` with its `effect` and `command`, so the console can say a deny does not apply
//   on any server and an allow lifts nothing (owner decision 2026-11-25: no migration, no
//   per-platform reading, one line means the same everywhere). Such an entry applies nowhere: a
//   deny denies nothing, an allow lifts nothing and is never adoptable, and this server's record of
//   it is pruned as any line's the file no longer holds as a rule. Every other malformed entry
//   (an empty or dots-only segment, a bad effect, a repeated id) stays `invalid`.
// - **One entry per line** (#687 Q9): servers write the file one entry per line for git's merges
//   (`rules-file.ts` `encodeRemembered`); reading needs no layout. A file holding a git conflict
//   marker line is skipped whole as `conflicted`, never parsed or resolved, its records kept.
// - **Adoption at trust** (#687 P2, `adopt.ts`): a trust sent with `expectedRememberedHash` (the
//   listing's `rememberedHash`, the remembered file's bytes as shown, `none` for no file) and
//   `expectedAdopt` (the ids shown as adoptable) records those still adoptable for this server, in
//   the trust's transaction: never a line not shown, fewer when one was declined or adopted since. The file is
//   read once, uncached, and what is hashed is what is parsed and adopted; every hash is checked
//   before anything is written, so a change since (`INVALID_REQUEST {field: expectedRememberedHash,
//   reason: changed}`) changes nothing, the trust included. A file read whole as nothing (not rules,
//   another version, conflicted) adopts nothing and the trust goes through; without the hash or the
//   ids (an older client) nothing is adopted.
import { join } from "node:path";
import { PortableCommand, PortableShape, type Rule, RuleCommand, RuleEffect, type RuleLayer, RuleWhere } from "@finisher/contracts";
import { Schema } from "effect";
import { settingsPath } from "../config.ts";
import { finError } from "../errors.ts";
import { adoptAll, adoptionOf, rootsHashOf } from "./adopt.ts";
import { isRootCommand, type MappedRoot } from "./portable-roots.ts";
import { CONFIG_FILE_MAX, entryKind, type FileWanted, firstLine, hashOf, RACY_MS, type Read as FileRead, readBytesOnce, readCached, readCachedBytes } from "./file-cache.ts";
import { exactlyRememberable, hasConflictMarkers, PORTABLE_KEY, REMEMBERED_FILE, REMEMBERED_VERSION } from "./remembered-file.ts";
import type { ProjectTrust, RuleStore } from "./rule-store.ts";

export { hashOf, RACY_MS };
export const RULES_FILE = "finisher.rules.json";
export const MANAGED_SETTINGS = "managed-settings.json";
/** The hash trust records for a project with no rules file. */
export const NO_FILE = "none";
/** The largest rules file read; a larger one is unreadable. */
export const RULES_FILE_MAX = CONFIG_FILE_MAX;

/**
 * A rule as a file writes it (roles, settings, the project file). Its `where` decodes strictly
 * (`RuleWhere`): a file naming a removed condition (`unlicensedDownload`, 7G Task 13) is not
 * rules (`invalidRules`; a trusted one stands as its layer's deny of everything), never a rule
 * widened to every call it names.
 */
export const FileRule = Schema.Struct({
  id: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128)),
  effect: RuleEffect,
  command: RuleCommand,
  where: Schema.optionalKey(RuleWhere),
});
const decodeRule = Schema.decodeUnknownSync(FileRule);

/** Whether a project's file rules apply: `none` (no file), `trusted`, `untrusted`, `changed`. */
export type ProjectRulesStatus = "none" | "trusted" | "untrusted" | "changed";
/** Why a project's file does not apply as trusted: gone since it was trusted, unreadable, or not rules. */
export type ProjectRulesReason = "deleted" | "unreadable" | "invalidRules";

/**
 * Why an entry of `finisher.remembered.json` (with `id`), or the whole file (without), is skipped;
 * `conflicted`: it holds git conflict markers (#687 Q9); `refusedSegment`: a portable entry whose
 * path segment is refused (module docs, #751).
 */
export type RememberedSkip = "unreadable" | "notRules" | "unknownVersion" | "conflicted" | "invalid" | "notExact" | "refusedSegment";

/** What of the file is skipped: a `refusedSegment` entry with its effect and portable-shaped command, any other with its reason alone. */
export type RememberedSkipped =
  | { readonly id?: string; readonly reason: Exclude<RememberedSkip, "refusedSegment"> }
  | { readonly id: string; readonly reason: "refusedSegment"; readonly effect: "allow" | "deny"; readonly command: string };

/** `finisher.remembered.json` as read (module docs). */
export interface RememberedRules {
  /** Whether its rules apply: the project has a trust row on this server. */
  readonly applies: boolean;
  /** Its exact rules (`project` layer, source the file's name). */
  readonly rules: readonly Rule[];
  readonly skipped: readonly RememberedSkipped[];
  /** The hash of the bytes read (`none`: no file); absent when they cannot be read (a link, unreadable). */
  readonly hash?: string;
}

const NO_REMEMBERED: RememberedRules = { applies: false, rules: [], skipped: [] };

export interface ProjectRules {
  readonly status: ProjectRulesStatus;
  /** The rules that apply (none unless `trusted`). */
  readonly rules: readonly Rule[];
  /** The file's rules that do not apply (untrusted, changed), for listing. */
  readonly ignored: readonly Rule[];
  /** The file's hash now (`none`: no file), what a person trusts; absent when it cannot be read. */
  readonly rulesHash?: string;
  readonly reason?: ProjectRulesReason;
  /** `finisher.remembered.json` (#678). */
  readonly remembered: RememberedRules;
}

/** A project's rules that apply: its trusted file's, and its remembered ones while they apply. */
export const projectLayer = (p: ProjectRules): readonly Rule[] => (p.remembered.applies && p.remembered.rules.length > 0 ? [...p.rules, ...p.remembered.rules] : p.rules);

/** No project (or no folder): no rules. */
export const NO_PROJECT_RULES: ProjectRules = { status: "none", rules: [], ignored: [], remembered: NO_REMEMBERED };

/** The deny-everything rule standing for a layer that cannot be read. */
export function unreadable(layer: RuleLayer, source: string): Rule {
  return { id: `${layer}.unreadable`, effect: "deny", command: "**", layer, source, createdAt: 0 };
}

const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** Decodes a file's rules one by one, so an error names the rule (`rule "<id>": …`). */
function decodeRules(list: unknown, layer: RuleLayer, source: string): Rule[] {
  if (!Array.isArray(list)) throw new Error("rules is not a list");
  return list.map((r, i) => {
    try {
      return { ...decodeRule(r), layer, source, createdAt: 0 };
    } catch (e) {
      const id = isObject(r) && typeof r.id === "string" ? JSON.stringify(r.id.slice(0, 64)) : `#${i}`;
      throw new Error(`rule ${id}: ${firstLine(e)}`);
    }
  });
}

/** A file's state: absent, unreadable, or read (its hash, and its rules or why they do not decode). */
type Read = { readonly absent: true } | { readonly error: string } | { readonly hash: string; readonly rules?: readonly Rule[]; readonly invalid?: string };

/** `path` read and parsed with `parse` (cached per `slot`, `file-cache.ts`). */
function readRules(path: string, slot: string, parse: (json: unknown) => Rule[]): Read {
  const read: FileRead<Rule[]> = readCached(path, slot, parse);
  if (!("hash" in read)) return read;
  return { hash: read.hash, ...(read.value === undefined ? {} : { rules: read.value }), ...(read.invalid === undefined ? {} : { invalid: read.invalid }) };
}

/** `agents.rules` of a settings file (`managed` or `user`): none without the file or the key. */
export function settingsRules(path: string, layer: "managed" | "user", source: string): readonly Rule[] {
  const read = readRules(path, `${layer}\0${path}`, (j) => {
    if (!isObject(j)) throw new Error("not an object");
    const agents = j.agents;
    if (agents === undefined) return [];
    if (!isObject(agents)) throw new Error("agents is not an object");
    return agents.rules === undefined ? [] : decodeRules(agents.rules, layer, source);
  });
  if ("absent" in read) return [];
  return "rules" in read && read.rules !== undefined ? read.rules : [unreadable(layer, source)];
}

/** The managed layer: `<server-data>/managed-settings.json`. */
export const managedRules = (serverData: string) => settingsRules(join(serverData, MANAGED_SETTINGS), "managed", MANAGED_SETTINGS);
/** The user layer: `agents.rules` in `<server-data>/settings.json`. */
export const userRules = (serverData: string) => settingsRules(settingsPath(serverData), "user", "settings.json");

function readProject(dir: string): Read {
  const path = join(dir, RULES_FILE);
  return readRules(path, `project\0${path}`, (j) => {
    if (!isObject(j) || !Array.isArray(j.rules)) throw new Error('a rules file is {"rules": [...]}');
    return decodeRules(j.rules, "project", RULES_FILE);
  });
}

type Remembered = Pick<RememberedRules, "rules" | "skipped" | "hash">;
const decodeEntry = Schema.decodeUnknownOption(FileRule);
const decodePortable = Schema.decodeUnknownOption(Schema.Struct({ ...FileRule.fields, command: PortableCommand }));
/** A portable entry of the right shape whose segment is refused (module docs, #751): exact but for that. */
const decodeRefused = Schema.decodeUnknownOption(Schema.Struct({ id: FileRule.fields.id, effect: Schema.Literals(["allow", "deny"]), command: PortableShape, where: Schema.optionalKey(RuleWhere) }));
const fileSkipped = (reason: Exclude<RememberedSkip, "refusedSegment">): Remembered => ({ rules: [], skipped: [{ reason }] });

/** The remembered file's entries: the exact ones as rules, the rest skipped (module docs). */
function parseRemembered(j: unknown): Remembered {
  if (!isObject(j) || !Array.isArray(j.rules)) return fileSkipped("notRules");
  if (j.version !== REMEMBERED_VERSION) return fileSkipped("unknownVersion");
  const rules: Rule[] = [];
  const skipped: RememberedSkipped[] = [];
  const seen = new Set<string>();
  /** A portable entry refused for its segment (module docs), else none. */
  const refusedOf = (entry: unknown): RememberedSkipped | undefined => {
    const r = decodeRefused(entry);
    return r._tag === "None" || r.value.where !== undefined || seen.has(r.value.id) ? undefined : { id: r.value.id, reason: "refusedSegment", effect: r.value.effect, command: r.value.command };
  };
  const take = (list: readonly unknown[], decode: typeof decodeEntry, exact: (command: string) => boolean, unnamed: string, refused?: typeof refusedOf) =>
    list.forEach((entry, i) => {
      const id = isObject(entry) && typeof entry.id === "string" ? entry.id.slice(0, 128) : `${unnamed}${i}`;
      const d = decode(entry);
      if (d._tag === "None") return void skipped.push(refused?.(entry) ?? { id, reason: "invalid" });
      if (seen.has(d.value.id)) return void skipped.push({ id, reason: "invalid" });
      const r = d.value;
      if (r.effect === "ask" || r.where !== undefined || !exact(r.command)) return void skipped.push({ id, reason: "notExact" });
      seen.add(r.id);
      rules.push({ id: r.id, effect: r.effect, command: r.command, layer: "project", source: REMEMBERED_FILE, createdAt: 0 });
    });
  take(j.rules, decodeEntry, exactlyRememberable, "#");
  // The portable list (module docs): its own entries; one that is no list is skipped whole, never the file.
  const portable = j[PORTABLE_KEY];
  if (Array.isArray(portable)) take(portable, decodePortable, (c) => !c.includes("*"), `${PORTABLE_KEY}#`, refusedOf);
  else if (portable !== undefined) skipped.push({ id: PORTABLE_KEY, reason: "invalid" });
  return { rules, skipped };
}

const NO_REMEMBERED_FILE: Remembered = { rules: [], skipped: [], hash: NO_FILE };
/** A file holding git conflict markers is skipped whole, never parsed nor resolved (#687 Q9). */
const parseRememberedBytes = (bytes: Buffer): Remembered => (hasConflictMarkers(bytes) ? fileSkipped("conflicted") : parseRemembered(JSON.parse(bytes.toString("utf8"))));

/** `finisher.remembered.json` of `dir`, never through a link (module docs): `undefined` when it is a regular file to read (a decision's snapshot says, `file-cache.ts`). */
function notRegularRemembered(path: string): Remembered | undefined {
  const kind = entryKind(path);
  return kind === "file" ? undefined : kind === "absent" ? NO_REMEMBERED_FILE : fileSkipped("unreadable");
}

/** The files a project's rules are read from (`rule-layers.ts` reads them off the event loop first, `file-cache.ts` `prefetchFiles`). */
export function projectFiles(dir: string): readonly FileWanted[] {
  const rules = join(dir, RULES_FILE);
  const remembered = join(dir, REMEMBERED_FILE);
  return [
    { path: rules, slot: `project\0${rules}` },
    { path: remembered, slot: `remembered\0${remembered}`, regular: true },
  ];
}

/** `finisher.remembered.json` of `dir`, never through a link (module docs), cached as the rule files are. */
function readRemembered(dir: string): Remembered {
  const path = join(dir, REMEMBERED_FILE);
  const not = notRegularRemembered(path);
  if (not !== undefined) return not;
  const read = readCachedBytes(path, `remembered\0${path}`, parseRememberedBytes);
  if ("absent" in read) return NO_REMEMBERED_FILE;
  if ("error" in read) return fileSkipped("unreadable");
  return { ...(read.value ?? fileSkipped("notRules")), hash: read.hash };
}

/** As `readRemembered`, read once with no cache: the hash is of the very bytes parsed (a trust's adoption binds them). */
function readRememberedOnce(dir: string): Remembered {
  const path = join(dir, REMEMBERED_FILE);
  const not = notRegularRemembered(path);
  if (not !== undefined) return not;
  const read = readBytesOnce(path);
  if ("absent" in read) return NO_REMEMBERED_FILE;
  if ("error" in read) return fileSkipped("unreadable");
  let parsed: Remembered;
  try {
    parsed = parseRememberedBytes(read.bytes);
  } catch {
    parsed = fileSkipped("notRules");
  }
  return { ...parsed, hash: hashOf(read.bytes) };
}

/** Whether the remembered file was skipped whole (another version, not rules, conflicted, unreadable): nothing of it to judge by. */
const skippedWhole = (r: Remembered) => r.skipped.some((s) => s.id === undefined);

/** A project's file rules and whether they apply, against its trust record; its remembered rules with them. */
export function projectRules(dir: string | undefined, trust: ProjectTrust | undefined): ProjectRules {
  if (dir === undefined) return NO_PROJECT_RULES;
  return { ...mainRules(dir, trust), remembered: { applies: trust !== undefined, ...readRemembered(dir) } };
}

function mainRules(dir: string, trust: ProjectTrust | undefined): Omit<ProjectRules, "remembered"> {
  const read = readProject(dir);
  if ("absent" in read) {
    // A trusted file since deleted is a change (its rules no longer apply), not "no file".
    const gone = trust !== undefined && trust.rulesHash !== NO_FILE;
    return gone ? { status: "changed", rules: [], ignored: [], rulesHash: NO_FILE, reason: "deleted" } : { status: "none", rules: [], ignored: [], rulesHash: NO_FILE };
  }
  if ("error" in read) return { status: trust === undefined ? "untrusted" : "changed", rules: [], ignored: [], reason: "unreadable" };
  const status: ProjectRulesStatus = trust === undefined ? "untrusted" : trust.rulesHash === read.hash ? "trusted" : "changed";
  const reason = read.rules === undefined ? { reason: "invalidRules" as const } : {};
  if (status === "trusted") return { status, rules: read.rules ?? [unreadable("project", RULES_FILE)], ignored: [], rulesHash: read.hash, ...reason };
  return { status, rules: [], ignored: read.rules ?? [], rulesHash: read.hash, ...reason };
}

/**
 * At every read of a project's rules (`LayeredRules.project`, #678 review): drops the records of
 * this server's remembered rules of `finisher.remembered.json` that it no longer holds as written,
 * whatever the rules file holds or whether it reads, so one taken out by hand and written back
 * after this read lifts nothing, with no trust step. A remembered file this server cannot read
 * whole (a newer version) drops nothing. Rules-file records are judged at trust only (module docs).
 */
export function pruneRemembered(store: RuleStore, projectId: string, p: ProjectRules, readAt?: number): void {
  // No folder on this server, or a remembered file this server cannot read whole: nothing to judge by.
  if ((p.status === "none" && p.rulesHash === undefined) || skippedWhole(p.remembered)) return;
  // `readAt`: when the file was read (a decision's snapshot); a record written since is kept (#530 re-check).
  store.keepRemembered(projectId, "remembered", p.remembered.rules, readAt);
  // A declined line goes with the line (#687 P2, `adopt.ts`).
  store.keepDeclined(projectId, p.remembered.rules);
}

/**
 * At trust: drops the records of the rules file's remembered rules it no longer holds as written,
 * and of the remembered file's (and its declined lines) when it reads whole (one this server cannot read keeps them).
 */
function keepRemembered(store: RuleStore, projectId: string, sibling: Remembered, main: readonly Rule[]): void {
  store.keepRemembered(projectId, "rules", main);
  if (skippedWhole(sibling)) return;
  store.keepRemembered(projectId, "remembered", sibling.rules);
  store.keepDeclined(projectId, sibling.rules);
}

/** What a trust did: the trust row, the rules file's rule count, the remembered allows adopted and the remembered file's hash. */
export interface Trusted {
  readonly trust: ProjectTrust;
  readonly rules: number;
  readonly adopted: readonly Rule[];
  readonly rememberedHash?: string;
}

/**
 * Trusts a project's rules file as the person saw it (a person's, `agent.project.trust`): its
 * hash, or `none` for no file, must be `expectedHash`, else `INVALID_REQUEST {field:
 * expectedHash, reason: changed}`. A file that does not read as rules is `INVALID_REQUEST`. With
 * `expectedRememberedHash` it also adopts the remembered file's adoptable allows, bound to that
 * hash (module docs). `also` runs in the same transaction (the prompts' and hooks' trust).
 * Nothing changes on a refusal.
 */
export function trustProject(
  store: RuleStore,
  projectId: string,
  dir: string,
  expectedHash: string,
  by: string,
  at: number,
  o: { readonly expectedRememberedHash?: string; readonly expectedAdopt?: readonly string[]; readonly expectedRootsHash?: string; readonly roots?: readonly MappedRoot[]; readonly also?: () => void } = {},
): Trusted {
  const read = readProject(dir);
  if ("error" in read) throw finError("INVALID_REQUEST", `${RULES_FILE} cannot be read`, { projectId, reason: "unreadable" }, `fix or remove ${RULES_FILE}, then trust the project again`);
  const hash = "absent" in read ? NO_FILE : read.hash;
  if (hash !== expectedHash) {
    throw finError("INVALID_REQUEST", `${RULES_FILE} changed since it was shown`, { projectId, field: "expectedHash", reason: "changed", rulesHash: hash }, "list the project's rules again and trust what they show now");
  }
  const main = "absent" in read ? [] : read.rules;
  if (main === undefined) {
    throw finError("INVALID_REQUEST", `${RULES_FILE} is not a rules file: ${"invalid" in read ? (read.invalid ?? "") : ""}`, { projectId, reason: "invalidRules" }, `a rules file is {"rules": [{"id", "effect", "command", "where"?}...]}`);
  }
  // The remembered file once: what is hashed is what is judged and adopted.
  const sibling = readRememberedOnce(dir);
  const expected = o.expectedRememberedHash;
  if (expected !== undefined && sibling.hash !== expected) {
    throw finError(
      "INVALID_REQUEST",
      `${REMEMBERED_FILE} changed since it was shown`,
      { projectId, field: "expectedRememberedHash", reason: "changed", ...(sibling.hash === undefined ? {} : { rememberedHash: sibling.hash }) },
      "list the project's rules again and trust what they show now",
    );
  }
  // The roots' mappings as listed (#687 P5): without the hash (an older client) no root line is adopted.
  const roots = o.roots ?? [];
  const rootsHash = rootsHashOf(sibling.rules, roots);
  if (o.expectedRootsHash !== undefined && o.expectedRootsHash !== rootsHash) {
    throw finError("INVALID_REQUEST", "a linked folder or library a remembered line names was mapped otherwise since it was shown", { projectId, field: "expectedRootsHash", reason: "changed", rootsHash }, "list the project's rules again and trust what they show now");
  }
  return store.atomically(() => {
    // What adoption takes is judged before the prune below, as the listing judged it (`adoptAll`).
    // Only lines the person was shown as adoptable (`expectedAdopt`), never more: fewer is fine (declined or adopted since).
    const shown = new Set(o.expectedAdopt ?? []);
    const chosen = expected === undefined || skippedWhole(sibling) ? undefined : new Set([...adoptionOf(store, projectId, sibling.rules, roots).adoptable].filter((r) => shown.has(r.id) && (o.expectedRootsHash !== undefined || !isRootCommand(r.command))));
    // A remembered rule neither file holds as written any more loses its record (`RuleStore`).
    keepRemembered(store, projectId, sibling, main);
    const trust = store.trust(projectId, hash, by, at);
    const adopted = chosen === undefined ? [] : adoptAll(store, projectId, sibling.rules, chosen, by, trust.trustedAt, roots);
    o.also?.();
    return { trust, rules: main.length, adopted, ...(sibling.hash === undefined ? {} : { rememberedHash: sibling.hash }) };
  });
}
