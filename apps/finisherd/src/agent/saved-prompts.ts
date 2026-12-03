// Saved prompts (sub-project 7B Task 10, Decision 15; spec §6.4): data a person starts, never an
// agent. `{name, title, role, mode, template, params, budget?}`; the server expands one into
// `agent.session.start` plus a first prompt.
//
// - **Sources and clashes.** The bundle (`prompts/*.json`), the owner's `agents.savedPrompts`
//   in `<server-data>/settings.json` and a project's `prompts/*.json` beside
//   `finisher.project.json`. A name in two sources resolves owner settings over project over
//   bundle, so a project folder (which an agent could edit) can never shadow what the owner
//   wrote. A bundled prompt that does not load fails the server's start (as a role does); a
//   settings or project prompt that does not load is left out and reported (`invalid`), never
//   silently, and never the whole list.
// - **Where the schema lives** (8J Task 7): in Rust, `fin_plugin_api::definitions`
//   (`SavedPrompt`, generated into `@finisher/core-types` and the contracts), reached through
//   fin-node's `parseSavedPrompt`: the shape, the parameters and the template's slots are checked
//   there (a refusal is `INVALID_REQUEST {source, field, reason, problem}`, `problem` the crate's
//   stable word); the role and the mode against its ceiling are checked here.
// - **Templates are data.** `{{name}}` names a declared parameter and nothing else: no
//   expressions, no code. A `{{` that is not exactly a declared name's slot is refused at load.
//   Substitution is one pass over the template, so a value holding `{{x}}` is not expanded.
// - **Parameters** are `int` (optional `min`/`max`), `string` or `enum` (one of `values`); one
//   with a `default` is optional. A value is validated at each run (`AGENT_ARGS`, `details.field`
//   the parameter); an `int` may arrive as digits (the console sends text).
// - **Project trust.** A project's prompt files load only after a person trusted them, the trust
//   of project rules (`trust.ts`) but kept as its own hash: `project_trust.promptsHash`, the
//   combined hash of every `prompts/*.json` (sha256 over `<file>\0<file hash>` lines in name
//   order; `none` without any). Trusting binds what the person saw (`expectedPromptsHash`); a
//   rules-only trust leaves the prompt files untrusted. Any file added, edited or removed changes
//   the combined hash, and all the project's prompts stop (`changed`) until trusted again; an
//   untrusted or changed project's prompts are listed nowhere and cannot run. They are separate
//   from `rulesHash` because remembering a rule rewrites the rules file and refreshes that hash
//   alone, which must never trust prompt files.
import { closeSync, constants, fstatSync, lstatSync, openSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { AGENT_TEXT_MAX, type ErrorDetails, type ListedSavedPrompt, type ProjectRulesStatus, PROMPT_STRING_MAX, type SavedPrompt, type SavedPromptParam, type SavedPromptSource } from "@finisher/contracts";
import { parseSavedPrompt } from "@finisher/fin-node";
import { finError } from "../errors.ts";
import { bundledAgentsPack } from "../plugins/bundled-packs.ts";
import { NO_PACK_CONTENT, type PackContent } from "./definitions/pack-content.ts";
import { packOf } from "./definitions/names.ts";
import { isQualified, packPromptEntries, type PromptProblem, promptRefusal, type PromptRoleOf, roleProblem, type Viewer } from "./definitions/prompts.ts";
import { readAgentSettings } from "./settings.ts";
import type { Role } from "./roles.ts";
import type { ProjectTrust } from "./rule-store.ts";
import type { PromptRecord } from "./store-rows.ts";
import { hashOf, NO_FILE } from "./trust.ts";

export const PROMPTS_DIR = "prompts";
/** The most prompt files read from a project, and the largest one (bytes). */
export const PROMPT_FILES_MAX = 64;
export const PROMPT_FILE_MAX = 64 * 1024;

const NONBLOCK = constants.O_NONBLOCK ?? 0;
const NOFOLLOW = constants.O_NOFOLLOW ?? 0;
const SLOT = /\{\{([a-z][A-Za-z0-9]{0,31})\}\}/g;
const firstLine = (e: unknown) => (e instanceof Error ? e.message : String(e)).split("\n")[0]!.replace(/\s+/g, " ").trim();

function invalid(source: string, field: string, reason: string, problem?: string): never {
  throw promptRefusal({ source, field, reason, ...(problem === undefined ? {} : { problem }) });
}

/** A prompt decoded and checked (shape, parameters and template slots in Rust; its role and mode here), with its RFC 8785 hash. */
function loadPromptWithHash(raw: unknown, source: string, roles: ReadonlyMap<string, Role>): { readonly prompt: SavedPrompt; readonly sha256: string } {
  const parsed = parseSavedPrompt(JSON.stringify(raw) ?? "null");
  if (!parsed.ok) return invalid(source, parsed.field, parsed.message, parsed.reason);
  const p = parsed.definition as SavedPrompt;
  const bad = roleProblem(p, source, roles.get(p.role));
  if (bad !== undefined) throw promptRefusal(bad);
  return { prompt: p, sha256: parsed.sha256 };
}

/** A prompt decoded and checked (shape, parameters and template slots in Rust; its role and mode here); `INVALID_REQUEST` otherwise. */
export function loadPrompt(raw: unknown, source: string, roles: ReadonlyMap<string, Role>): SavedPrompt {
  return loadPromptWithHash(raw, source, roles).prompt;
}

/** `value` as the parameter's typed string, or throws a reason (`required`, `notInt`, `outOfRange`, ...). */
function coerce(q: SavedPromptParam, value: unknown): string {
  if (q.type === "int") {
    const n = typeof value === "number" ? value : typeof value === "string" && /^-?\d{1,15}$/.test(value) ? Number(value) : Number.NaN;
    if (!Number.isSafeInteger(n)) throw new Error("notInt");
    if ((q.min !== undefined && n < q.min) || (q.max !== undefined && n > q.max)) throw new Error("outOfRange");
    return String(n);
  }
  const s = typeof value === "string" ? value : typeof value === "number" ? String(value) : undefined;
  if (s === undefined) throw new Error("notString");
  if (q.type === "enum") {
    if (!(q.values ?? []).includes(s)) throw new Error("notInValues");
    return s;
  }
  if (s.length > PROMPT_STRING_MAX) throw new Error("tooLong");
  return s;
}

/** The first prompt for a run: the template with each slot's typed value; `AGENT_ARGS` naming the field. */
export function expand(p: Pick<SavedPrompt, "name" | "template"> & { readonly params: readonly SavedPromptParam[] }, given: Readonly<Record<string, unknown>>): string {
  const args = (field: string, reason: string, extra: Partial<ErrorDetails["AGENT_ARGS"]> = {}) =>
    finError("AGENT_ARGS", `saved prompt ${p.name}: parameter ${field}: ${reason}`, { prompt: p.name, field, reason, ...extra }, `give ${field} as the prompt's parameter list says (finisherd agent prompts)`);
  const known = new Map(p.params.map((q) => [q.name, q]));
  for (const k of Object.keys(given)) if (!known.has(k)) throw args(k, "unknown", { params: [...known.keys()] });
  const values = new Map<string, string>();
  for (const q of p.params) {
    const v = (Object.hasOwn(given, q.name) ? given[q.name] : undefined) ?? q.default;
    if (v === undefined) throw args(q.name, "required");
    try {
      values.set(q.name, coerce(q, v));
    } catch (e) {
      throw args(q.name, (e as Error).message, { ...(q.min === undefined ? {} : { min: q.min }), ...(q.max === undefined ? {} : { max: q.max }), ...(q.values === undefined ? {} : { values: [...q.values] }) });
    }
  }
  const text = p.template.replace(SLOT, (_, n: string) => values.get(n)!);
  if (text.length > AGENT_TEXT_MAX) throw args("template", "tooLong", { max: AGENT_TEXT_MAX });
  return text;
}

// Files ---------------------------------------------------------------------------------------

/** `dir`'s `*.json`, each read once (regular file, not a link, size-capped); the one buffer is what is hashed and parsed. */
type FileRead = { readonly file: string; readonly hash: string; readonly json?: unknown; readonly invalid?: string };
const refusal = (m: string) => Object.assign(new Error(m), { refusal: true });
/** A reason that shows the person what is wrong without the server's absolute path (a system error names it). */
const reasonOf = (e: unknown) => ((e as { refusal?: boolean }).refusal === true ? firstLine(e) : `cannot be read (${String((e as { code?: unknown }).code ?? "error")})`);

function readJsonDir(dir: string): { readonly files: readonly FileRead[]; readonly error?: string } | "absent" {
  let names: string[];
  try {
    if (lstatSync(dir).isSymbolicLink()) return { files: [], error: "is a symbolic link" };
    names = readdirSync(dir).filter((n) => n.endsWith(".json")).sort();
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? "absent" : { files: [], error: `cannot be read (${String(code ?? "error")})` };
  }
  const files: FileRead[] = [];
  for (const file of names.slice(0, PROMPT_FILES_MAX)) {
    let fd: number | undefined;
    try {
      // lstat first: Windows has no O_NOFOLLOW, and a FIFO must not be opened to find out.
      if (!lstatSync(join(dir, file)).isFile()) throw refusal("not a regular file (a link, a folder or a FIFO)");
      fd = openSync(join(dir, file), constants.O_RDONLY | NONBLOCK | NOFOLLOW);
      const st = fstatSync(fd);
      if (!st.isFile() || st.size > PROMPT_FILE_MAX) throw refusal(st.isFile() ? `larger than ${PROMPT_FILE_MAX} bytes` : "not a regular file");
      const bytes = readFileSync(fd);
      if (bytes.length > PROMPT_FILE_MAX) throw refusal(`larger than ${PROMPT_FILE_MAX} bytes`);
      try {
        files.push({ file, hash: hashOf(bytes), json: JSON.parse(bytes.toString("utf8")) as unknown });
      } catch (e) {
        files.push({ file, hash: hashOf(bytes), invalid: `not JSON: ${firstLine(e)}` });
      }
    } catch (e) {
      files.push({ file, hash: "unreadable", invalid: reasonOf(e) });
    } finally {
      if (fd !== undefined) closeSync(fd);
    }
  }
  const tooMany = names.length > PROMPT_FILES_MAX ? { error: `more than ${PROMPT_FILES_MAX} prompt files` } : {};
  return { files, ...tooMany };
}

const manifestHash = (files: readonly FileRead[]) => (files.length === 0 ? NO_FILE : hashOf(Buffer.from(files.map((f) => `${f.file}\0${f.hash}`).join("\n"))));

/** A file's prompt: it must read, load, and be named for its file. */
function loadFileWithHash(f: FileRead, source: string, roles: ReadonlyMap<string, Role>): { readonly prompt: SavedPrompt; readonly sha256: string } {
  if (f.json === undefined) invalid(source, "", f.invalid ?? "unreadable");
  const loaded = loadPromptWithHash(f.json, source, roles);
  if (f.file !== `${loaded.prompt.name}.json`) invalid(source, "name", `must match the file name (${loaded.prompt.name}.json)`, "nameMismatch");
  return loaded;
}

function loadFile(f: FileRead, source: string, roles: ReadonlyMap<string, Role>): SavedPrompt {
  return loadFileWithHash(f, source, roles).prompt;
}

export const BUNDLED_DIR = new URL("./prompts/", import.meta.url);

function loadBundledWithHash(roles: ReadonlyMap<string, Role>, dir: URL = BUNDLED_DIR): ReadonlyMap<string, { readonly prompt: SavedPrompt; readonly sha256: string }> {
  const out = new Map<string, { readonly prompt: SavedPrompt; readonly sha256: string }>();
  const read = readJsonDir(fileURLToPath(dir));
  for (const f of read === "absent" ? [] : read.files) {
    const loaded = loadFileWithHash(f, `bundle ${f.file}`, roles);
    out.set(loaded.prompt.name, loaded);
  }
  return out;
}

/** The bundled prompts, by name; a bad one fails the start (a build error, as a role file). */
export function loadBundled(roles: ReadonlyMap<string, Role>, dir: URL = BUNDLED_DIR): ReadonlyMap<string, SavedPrompt> {
  const out = new Map<string, SavedPrompt>();
  for (const [name, loaded] of loadBundledWithHash(roles, dir)) out.set(name, loaded.prompt);
  return out;
}

// The layered view -----------------------------------------------------------------------------

export interface PromptListing {
  readonly prompts: readonly ListedSavedPrompt[];
  /** A project's valid prompts that do not apply (untrusted, changed). */
  readonly ignored: readonly ListedSavedPrompt[];
  readonly invalid: ReadonlyArray<{ readonly source: string; readonly name?: string; readonly reason: string }>;
  /** A trusted project's prompts an owner's of the same name hides. */
  readonly shadowed?: ReadonlyArray<{ readonly name: string; readonly source: SavedPromptSource; readonly by: SavedPromptSource }>;
  readonly projectPrompts?: ProjectRulesStatus;
  readonly promptsHash?: string;
}

/** The alias kind `NAME_UNQUALIFIED` names for a saved prompt (fc §9). */
export const PROMPT_KIND = "savedPrompt";

export interface SavedPromptsDeps {
  readonly serverData: string;
  readonly roles: ReadonlyMap<string, Role>;
  /** The enabled packs' content (8J Task 10): none until a manifest-backed one is handed over. */
  readonly packs?: PackContent;
  /** The role a prompt names (default: the bundled `roles` by name; the server's is `RoleCatalogue.promptRoleOf`). */
  readonly roleOf?: PromptRoleOf;
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  readonly trustOf: (projectId: string) => ProjectTrust | undefined;
}

/** A project's prompt files against its trust record (`project`: what loads, only once trusted). */
export interface ProjectPrompts {
  readonly status: ProjectRulesStatus;
  /** The combined hash now (`none` without files); absent when the folder cannot be read. */
  readonly promptsHash?: string;
  readonly files: readonly FileRead[];
  /** Why the folder as a whole is not read (a link, past the file cap, unreadable). */
  readonly error?: string;
}

export function projectPrompts(dir: string | undefined, trust: ProjectTrust | undefined): ProjectPrompts {
  const gone = (): ProjectPrompts => ({ status: trust?.promptsHash !== undefined && trust.promptsHash !== NO_FILE ? "changed" : "none", promptsHash: NO_FILE, files: [] });
  if (dir === undefined) return { status: "none", files: [] };
  const read = readJsonDir(join(dir, PROMPTS_DIR));
  if (read === "absent" || (read.files.length === 0 && read.error === undefined)) return gone();
  // A folder that cannot be listed whole (unreadable, or past the file cap) trusts and loads nothing.
  if (read.error !== undefined) return { status: trust?.promptsHash === undefined ? "untrusted" : "changed", files: [], error: read.error };
  const hash = manifestHash(read.files);
  const status: ProjectRulesStatus = trust?.promptsHash === undefined ? "untrusted" : trust.promptsHash === hash ? "trusted" : "changed";
  return { status, promptsHash: hash, files: read.files };
}

/** What a name or an id means: a prompt that runs, or the problem that keeps it from running. */
type Hit = ListedSavedPrompt | { readonly problem: PromptProblem };

/** The view of one project: the list, and what each short name and each id means. */
interface Resolved {
  readonly listing: PromptListing;
  readonly names: ReadonlyMap<string, Hit>;
  readonly ids: ReadonlyMap<string, Hit>;
  /** Each prompt's RFC 8785 canonical JSON SHA-256, keyed by its `id` (8J Task 12). */
  readonly hashes: ReadonlyMap<string, string>;
  /** Pack prompts no short name reaches (a registry or developer pack's, or a clash), for `NAME_UNQUALIFIED`. */
  readonly unreached: readonly ListedSavedPrompt[];
}

/** A listing's prompt names by where they come from: the owner's settings, a trusted project's (shadowed ones included), the bundle's (8I Task 7). */
export function promptNames(listed: PromptListing): { readonly settings: string[]; readonly project: string[]; readonly bundle: string[] } {
  const from = (source: SavedPromptSource) => listed.prompts.filter((p) => p.source === source).map((p) => p.name);
  return { settings: from("settings"), project: [...from("project"), ...(listed.shadowed ?? []).filter((x) => x.source === "project").map((x) => x.name)], bundle: from("bundle") };
}

export class SavedPrompts {
  readonly #d: SavedPromptsDeps;
  readonly #bundled: ReadonlyMap<string, { readonly prompt: SavedPrompt; readonly sha256: string }>;
  readonly #packs: PackContent;
  readonly #roleOf: PromptRoleOf;

  constructor(d: SavedPromptsDeps) {
    this.#d = d;
    this.#bundled = loadBundledWithHash(d.roles);
    this.#packs = d.packs ?? NO_PACK_CONTENT;
    this.#roleOf = d.roleOf ?? ((_pack, name) => d.roles.get(name));
  }

  /** The prompts `projectId` can run, owner settings over a trusted project's over the bundle (the host's files and the bundled packs'); a pack's by its id as well. */
  list(projectId?: string, viewer?: Viewer): PromptListing {
    return this.#resolve(projectId, viewer).listing;
  }

  #resolve(projectId?: string, viewer?: Viewer): Resolved {
    const bad: Array<{ source: string; name?: string; reason: string }> = [];
    const ignored: ListedSavedPrompt[] = [];
    const by = new Map<string, ListedSavedPrompt>();
    const hashes = new Map<string, string>();
    const shadowed: Array<{ name: string; source: SavedPromptSource; by: SavedPromptSource }> = [];
    const add = (p: SavedPrompt, sha256: string, source: SavedPromptSource) => {
      const held = by.get(p.name);
      if (held === undefined) {
        by.set(p.name, { ...p, id: p.name, source });
        hashes.set(p.name, sha256);
      } else if (source === "project") shadowed.push({ name: p.name, source, by: held.source });
    };
    const { settings, error } = readAgentSettings(this.#d.serverData);
    if (error?.includes("savedPrompts") === true) bad.push({ source: "settings.json", reason: error });
    (settings.savedPrompts ?? []).forEach((raw, i) => {
      const name = typeof raw === "object" && raw !== null && typeof (raw as { name?: unknown }).name === "string" ? (raw as { name: string }).name.slice(0, 64) : undefined;
      try {
        const { prompt: p, sha256 } = loadPromptWithHash(raw, `settings.json agents.savedPrompts[${i}]`, this.#d.roles);
        add(p, sha256, "settings");
      } catch (e) {
        bad.push({ source: `settings.json agents.savedPrompts[${i}]`, ...(name === undefined ? {} : { name }), reason: firstLine((e as { details?: { reason?: string } }).details?.reason ?? e) });
      }
    });
    const project = projectId === undefined ? undefined : projectPrompts(this.#d.dirOf(projectId), this.#d.trustOf(projectId));
    if (project?.error !== undefined) bad.push({ source: `${PROMPTS_DIR}/`, reason: project.error });
    for (const f of project?.files ?? []) {
      const source = `${PROMPTS_DIR}/${f.file}`;
      try {
        const { prompt: p, sha256 } = loadFileWithHash(f, source, this.#d.roles);
        if (project?.status === "trusted") add(p, sha256, "project");
        else ignored.push({ ...p, id: p.name, source: "project" });
      } catch (e) {
        bad.push({ source, reason: firstLine((e as { details?: { reason?: string } }).details?.reason ?? e) });
      }
    }
    // The bundle: the host's files and the bundled packs' prompts (§4.4 step 5). Two of them with
    // one local name reach no short name (a build error that never silently picks one).
    const packs = packPromptEntries(this.#packs, this.#roleOf, viewer);
    const bundle = new Map<string, Array<{ listed: ListedSavedPrompt; problem?: PromptProblem }>>();
    const inBundle = (name: string, e: { listed: ListedSavedPrompt; problem?: PromptProblem }) => bundle.set(name, [...(bundle.get(name) ?? []), e]);
    const ids = new Map<string, Hit>();
    for (const { prompt: p, sha256 } of this.#bundled.values()) {
      const listed: ListedSavedPrompt = { ...p, id: `${bundledAgentsPack()}:${p.name}`, source: "bundle" };
      inBundle(p.name, { listed });
      ids.set(listed.id, listed);
      hashes.set(listed.id, sha256);
    }
    for (const e of packs) {
      ids.set(e.listed.id, e.problem === undefined ? e.listed : { problem: e.problem });
      hashes.set(e.listed.id, e.sha256);
      if (e.short) inBundle(e.listed.name, e);
    }
    const names = new Map<string, Hit>(by);
    const unreached: ListedSavedPrompt[] = packs.filter((e) => !e.short).map((e) => e.listed);
    for (const [name, entries] of bundle) {
      if (entries.length > 1) {
        bad.push({ source: name, name, reason: `${entries.map((e) => e.listed.id).join(" and ")} share the name; name one by its id` });
        unreached.push(...entries.map((e) => e.listed));
      } else if (by.has(name)) {
        // The owner's or the project's holds the short name; the bundle's stays by its id.
        if (entries[0]!.listed.source === "pack") unreached.push(entries[0]!.listed);
      } else {
        const e = entries[0]!;
        names.set(name, e.problem === undefined ? e.listed : { problem: e.problem });
        if (e.problem === undefined) by.set(name, e.listed);
      }
    }
    // A pack prompt that cannot run is reported, never listed; one that can is listed by its id.
    for (const e of packs) {
      if (e.problem !== undefined) bad.push({ source: e.listed.id, name: e.listed.name, reason: e.problem.reason });
    }
    const listed = new Map<string, ListedSavedPrompt>();
    for (const p of [...by.values(), ...unreached]) {
      const unavailable = ids.get(p.id);
      if (unavailable !== undefined && "problem" in unavailable) continue;
      listed.set(p.id, p);
    }
    return {
      listing: {
        prompts: [...listed.values()].sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id)),
        ignored,
        invalid: bad,
        ...(shadowed.length === 0 ? {} : { shadowed }),
        ...(project === undefined ? {} : { projectPrompts: project.status, ...(project.promptsHash === undefined ? {} : { promptsHash: project.promptsHash }) }),
      },
      names,
      ids,
      hashes,
      unreached,
    };
  }

  /**
   * The role a run of `p` starts with: a pack prompt's by its qualified id (its own pack's role
   * first, `PromptRoleOf`), so its local name never reaches another pack's or the bundle's; a
   * host or a person's prompt's, its local name.
   */
  roleRefOf(p: ListedSavedPrompt, viewer?: Viewer): string {
    if (p.source !== "pack") return p.role;
    return this.#roleOf(packOf(p.id), p.role, viewer)?.id ?? p.role;
  }

  /**
   * The prompt `name` for `projectId`, with its `{id, sha256}` record for the session (agent 0025,
   * 8J Task 12): a short name by the clash order, or a pack's qualified id.
   */
  findRecord(projectId: string, name: string, viewer?: Viewer): { readonly prompt: ListedSavedPrompt; readonly record: PromptRecord } {
    const r = this.#resolve(projectId, viewer);
    const hit = isQualified(name) ? r.ids.get(name) : r.names.get(name);
    if (hit !== undefined) {
      if ("problem" in hit) throw promptRefusal(hit.problem);
      return { prompt: hit, record: { id: hit.id, sha256: r.hashes.get(hit.id)! } };
    }
    const candidates = isQualified(name) ? [] : r.unreached.filter((p) => p.name === name).map((p) => p.id).sort();
    if (candidates.length > 0) {
      throw finError("NAME_UNQUALIFIED", `no saved prompt is named ${name} without its pack`, { kind: PROMPT_KIND, name, candidates }, `name the prompt by its id: ${candidates.join(", ")}`);
    }
    const known = r.listing.prompts.map((x) => (x.source === "pack" ? x.id : x.name));
    throw finError("SAVED_PROMPT_UNKNOWN", `no saved prompt named ${name}`, { name, prompts: known }, "list them with `finisherd agent prompts`; a project's own load once a person trusts the project");
  }

  find(projectId: string, name: string, viewer?: Viewer): ListedSavedPrompt {
    return this.findRecord(projectId, name, viewer).prompt;
  }
}

/**
 * What `agent.project.trust` checks before it changes anything when it carries
 * `expectedPromptsHash`: the folder's combined hash must be what the person saw, and every file
 * must load. Answers the hash to record.
 */
export function checkTrustedPrompts(dir: string, projectId: string, expected: string, roles: ReadonlyMap<string, Role>): string {
  const now = projectPrompts(dir, undefined);
  if (now.promptsHash === undefined) {
    throw finError("INVALID_REQUEST", `${PROMPTS_DIR}/ cannot be read`, { projectId, reason: "unreadable" }, `fix or remove ${PROMPTS_DIR}/, then trust the project again`);
  }
  if (now.promptsHash !== expected) {
    throw finError("INVALID_REQUEST", `${PROMPTS_DIR}/ changed since it was shown`, { projectId, field: "expectedPromptsHash", reason: "changed", promptsHash: now.promptsHash }, "list the project's saved prompts again and trust what they show now");
  }
  for (const f of now.files) {
    if (f.json === undefined) throw finError("INVALID_REQUEST", `${PROMPTS_DIR}/${f.file}: ${f.invalid ?? "unreadable"}`, { projectId, reason: "invalidPrompt", file: f.file }, "fix or remove the file, then trust the project again");
    loadFile(f, `${PROMPTS_DIR}/${f.file}`, roles);
  }
  return now.promptsHash;
}
