// `finisher.customise.json` and its trust (8I Task 8; plugins-first-class §4.3, §4.6, §4.7). The
// project file recommends and narrows; it never installs or enables, and it applies only while the
// project is trusted for it:
//
// - **Read as a rules file is** (`agent/rules-file.ts` `readRulesFile`; here through the pure
//   `agent/file-cache.ts` `readBytesOnce`, so the layer readers load without the native module):
//   `lstat`, then `O_NOFOLLOW | O_NONBLOCK`; a link, a folder or a FIFO is refused, never followed,
//   and so is a file past `CONFIG_FILE_MAX` (the rules file's cap). A file that does not parse or is not the shape (`parseProjectFile`) is
//   `unreadable` too (`invalidCustomise`): it has no hash, so it can be neither trusted nor applied.
// - **`customiseHash`** is `sha256:` over the file's bytes and, when its `profile` key names one, the
//   content hash of that profile's definition (`profileSha256`, RFC 8785 canonical JSON), so an
//   update of the pack that defines it makes the file `changed` (a profile not in reach hashes as
//   `missing`: installing it later changes the hash too). `none` for no file. It is checked
//   separately, as `promptsHash` is (`project_trust.customiseHash`, agent 0023): trusting a
//   project's rules alone leaves it as it was, and remembering a rule never touches it.
// - **Untrusted or changed, nothing applies**: values, aliases, `disable`, `recommend`, the profile.
//   Trusted, the file is the `project` layer (`sources.ts`), where the resolvers apply only
//   project-settable keys and aliases and never a path (`resolve.ts`, `names.ts`); the rest is
//   listed `ignored`, here for the trust screen (`listing`) as well.
// - **`recommend`** yields `plugin.suggest`-shaped suggestions labelled `projectFile`, never a plan.

import { createHash } from "node:crypto";
import { join } from "node:path";
import { ALIAS_KINDS, KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { KernelKey, ProfileContribution, ProjectCustomise } from "@finisher/core-types";
import { lstatSync } from "node:fs";
import { CONFIG_FILE_MAX, readBytesOnce } from "../agent/file-cache.ts";
import { finError } from "../errors.ts";
import { parseDoc } from "./doc.ts";
import { findProfile } from "./packs.ts";
import { aliasOk, refLooksLikePath } from "./refs.ts";
import { resolveValues } from "./resolve.ts";
import type { Snapshot, SnapshotPack } from "./types.ts";

export const PROJECT_CUSTOMISE_FILE = "finisher.customise.json";
/** The hash of no file. */
export const NO_FILE = "none";

/** A plugin id, as `plugin.suggest` takes one (`PluginIdSchema`). */
const PLUGIN_ID = /^@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}$/;
const RECOMMEND_REASON = `recommended by the project's ${PROJECT_CUSTOMISE_FILE}`;

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The file's shape (`ProjectCustomise`); anything else throws. A top-level key it does not know is skipped (a newer server's). */
export function parseProjectFile(json: unknown): ProjectCustomise {
  if (!isObject(json)) throw new Error(`${PROJECT_CUSTOMISE_FILE} is not an object`);
  const doc = parseDoc({ ...(json.values === undefined ? {} : { values: json.values }), ...(json.names === undefined ? {} : { names: json.names }) }, PROJECT_CUSTOMISE_FILE);
  const out: { -readonly [K in keyof ProjectCustomise]: ProjectCustomise[K] } = { ...doc };
  if (json.profile !== undefined) {
    if (typeof json.profile !== "string") throw new Error(`${PROJECT_CUSTOMISE_FILE}.profile is not a string`);
    out.profile = json.profile;
  }
  if (json.plugins !== undefined) {
    if (!isObject(json.plugins)) throw new Error(`${PROJECT_CUSTOMISE_FILE}.plugins is not an object`);
    const plugins: { recommend?: string[]; disable?: string[] } = {};
    for (const k of ["recommend", "disable"] as const) {
      const v = json.plugins[k];
      if (v === undefined) continue;
      if (!Array.isArray(v) || !v.every((x) => typeof x === "string")) throw new Error(`${PROJECT_CUSTOMISE_FILE}.plugins.${k} is not a list of strings`);
      plugins[k] = [...(v as string[])];
    }
    out.plugins = plugins;
  }
  return out;
}

/** RFC 8785 canonical JSON of what a manifest holds (strings, finite numbers, booleans, null, arrays, objects). */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (isObject(v)) {
    const keys = Object.keys(v).filter((k) => v[k] !== undefined).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(",")}}`;
  }
  return JSON.stringify(v ?? null);
}

const sha256 = (data: string | Buffer): string => createHash("sha256").update(data).digest("hex");

/** A profile definition's content hash: `sha256:` over its canonical JSON. */
export const profileSha256 = (def: ProfileContribution): string => `sha256:${sha256(canonical(def))}`;

/** `customiseHash`: the file's bytes, and the content of the profile it names (`missing` when none is in reach). */
export function customiseHashOf(bytes: Buffer, profile?: { readonly id: string; readonly sha256: string | undefined }): string {
  const file = sha256(bytes);
  return profile === undefined ? `sha256:${file}` : `sha256:${sha256(`${file}\nprofile\0${profile.id}\0${profile.sha256 ?? "missing"}`)}`;
}

/** The file as read: none, refused (`reason`), or its bytes and document. */
export type ProjectFileRead =
  | { readonly kind: "none" }
  | { readonly kind: "unreadable"; readonly reason: "notRegular" | "fileFull" | "unreadable" | "invalidCustomise"; readonly message: string }
  | { readonly kind: "file"; readonly bytes: Buffer; readonly doc: ProjectCustomise };

export function readProjectFile(dir: string): ProjectFileRead {
  const path = join(dir, PROJECT_CUSTOMISE_FILE);
  const refused = (reason: "notRegular" | "fileFull" | "unreadable", message: string): ProjectFileRead => ({ kind: "unreadable", reason, message: `${PROJECT_CUSTOMISE_FILE}: ${message}` });
  try {
    if (!lstatSync(path).isFile()) return refused("notRegular", "not a regular file (a link, a folder or a FIFO)");
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? { kind: "none" } : refused("unreadable", String(code ?? e));
  }
  const read = readBytesOnce(path, CONFIG_FILE_MAX);
  // Gone between the two calls: as none. A link put there meanwhile: `ELOOP`, refused.
  if ("absent" in read) return { kind: "none" };
  if ("error" in read) {
    const reason = read.error === "ELOOP" || read.error === "not a regular file" ? "notRegular" : read.error.startsWith("larger than") ? "fileFull" : "unreadable";
    return refused(reason, read.error);
  }
  try {
    return { kind: "file", bytes: read.bytes, doc: parseProjectFile(JSON.parse(read.bytes.toString("utf8")) as unknown) };
  } catch (e) {
    return { kind: "unreadable", reason: "invalidCustomise", message: e instanceof Error ? e.message : String(e) };
  }
}

export type ProjectFileStatus = "none" | "untrusted" | "trusted" | "changed" | "unreadable";

/** The file against its trust record, with the packs in reach (for the profile it names). */
export interface ProjectFileState {
  readonly status: ProjectFileStatus;
  /** The hash now (`none` without a file); absent when the file is refused. */
  readonly customiseHash?: string;
  /** Why it is `unreadable`. */
  readonly reason?: string;
  readonly message?: string;
  /** The file as written, and as read. */
  readonly text?: string;
  readonly doc?: ProjectCustomise;
  /** The profile its `profile` key names: its content hash and definition when in reach. */
  readonly profile?: { readonly id: string; readonly sha256?: string; readonly def?: ProfileContribution };
  /** The file when it applies (trusted as it is now), else `null`. */
  readonly trusted: ProjectCustomise | null;
}

export function projectFileState(read: ProjectFileRead, trustedHash: string | undefined, packs: ReadonlyArray<SnapshotPack>): ProjectFileState {
  if (read.kind === "none") return { status: trustedHash !== undefined && trustedHash !== NO_FILE ? "changed" : "none", customiseHash: NO_FILE, trusted: null };
  if (read.kind === "unreadable") return { status: "unreadable", reason: read.reason, message: read.message, trusted: null };
  const named = read.doc.profile;
  const found = named === undefined ? undefined : findProfile(packs, named);
  const profile = named === undefined ? undefined : { id: named, ...(found === undefined ? {} : { sha256: profileSha256(found.def), def: found.def }) };
  const hash = customiseHashOf(read.bytes, profile === undefined ? undefined : { id: profile.id, sha256: profile.sha256 });
  const status: ProjectFileStatus = trustedHash === undefined ? "untrusted" : trustedHash === hash ? "trusted" : "changed";
  return { status, customiseHash: hash, text: read.bytes.toString("utf8"), doc: read.doc, ...(profile === undefined ? {} : { profile }), trusted: status === "trusted" ? read.doc : null };
}

/** A `plugin.suggest`-shaped suggestion the trusted file's `recommend` makes. */
export interface ProjectSuggestion {
  readonly id: string;
  readonly projectId: string;
  readonly reason: string;
  readonly from: "projectFile";
}

/** An entry of the file (or of the profile it names) that does not apply. */
export interface ProjectIgnored {
  readonly key?: string;
  readonly kind?: string;
  readonly name?: string;
  /** The profile the entry comes from (the one the file names). */
  readonly fromProfile?: string;
  readonly reason: string;
}

/** What the trust screen shows (`agent.rules.list`'s `projectCustomise`). */
export interface ProjectCustomiseListing {
  readonly status: ProjectFileStatus;
  readonly customiseHash?: string;
  readonly reason?: string;
  /** The file as written. */
  readonly fileText?: string;
  readonly namedProfile?: { readonly id: string; readonly sha256?: string; readonly definitionJson?: string };
  /** The plugin settings (`@pub/name:<key>`) it sets that apply, each value as JSON. */
  readonly pluginSettings?: ReadonlyArray<{ readonly key: string; readonly valueJson: string }>;
  readonly ignored?: ReadonlyArray<ProjectIgnored>;
  readonly suggestions?: ReadonlyArray<ProjectSuggestion>;
}

/** Aliases of `names` that a project may not set: of a kind not project-settable or unknown, or to a target that is no ref of the kind. */
function ignoredAliases(names: ProjectCustomise["names"], profile?: string): ProjectIgnored[] {
  const out: ProjectIgnored[] = [];
  for (const [kind, map] of Object.entries(names ?? {})) {
    const row = ALIAS_KINDS.find((k) => k.kind === kind);
    for (const [name, target] of Object.entries(map)) {
      const reason = row === undefined ? "unknownKind" : !row.projectSettable ? "notProjectSettable" : aliasOk(row.kind, name, target) ? undefined : typeof target === "string" && refLooksLikePath(target) ? "pathValue" : "invalidValue";
      if (reason !== undefined) out.push({ ...(profile === undefined ? {} : { fromProfile: profile }), kind, name, reason });
    }
  }
  return out;
}

/** The file's entries the resolvers would not apply at `project`, were it trusted. */
function ignoredOf(state: ProjectFileState, packs: ReadonlyArray<SnapshotPack>, kernel: ReadonlyArray<KernelKey>): ProjectIgnored[] {
  if (state.doc === undefined) return [];
  const s: Snapshot = { kernel, packs, server: {}, user: {}, managed: {}, activeProfiles: [], project: { trusted: state.doc } };
  // The project layer applies only to a read that names a project; the listing is about this one.
  const values = resolveValues(s, { audience: "person", projectId: "listed" })
    .ignored.filter((i) => i.layer === "project")
    .map(({ layer: _, profile, ...rest }) => ({ ...rest, ...(profile === undefined ? {} : { fromProfile: profile }) }));
  const def = state.profile?.def;
  return [...values, ...ignoredAliases(state.doc.names), ...(def === undefined ? [] : ignoredAliases(def.names, state.profile?.id))];
}

export interface ProjectFilesDeps {
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  readonly trustOf: (projectId: string) => { readonly customiseHash?: string } | undefined;
  readonly kernel?: ReadonlyArray<KernelKey>;
}

/** The project file of each project, against `project_trust.customiseHash`. */
export class ProjectFiles {
  readonly #d: ProjectFilesDeps;

  constructor(d: ProjectFilesDeps) {
    this.#d = d;
  }

  #read(projectId: string, at?: string): ProjectFileRead {
    const dir = at ?? this.#d.dirOf(projectId);
    return dir === undefined ? { kind: "none" } : readProjectFile(dir);
  }

  /** The file (read from `at` when given, else the project's folder) against its trust. */
  state(projectId: string, packs: ReadonlyArray<SnapshotPack>, at?: string): ProjectFileState {
    return projectFileState(this.#read(projectId, at), this.#d.trustOf(projectId)?.customiseHash, packs);
  }

  /** The hash the project is trusted for now, when the file applies as it is (else `undefined`). */
  trustedHash(projectId: string, packs: ReadonlyArray<SnapshotPack>, at?: string): string | undefined {
    const s = this.state(projectId, packs, at);
    return s.status === "trusted" ? s.customiseHash : undefined;
  }

  /**
   * The snapshot's `project` input (`sources.ts`): `key` changes with the file's bytes and its trust
   * record (the packs a profile comes from are the snapshot's own key), `trusted` is the file when
   * it applies with those packs.
   */
  layer(projectId: string, dir?: string): { readonly key: string; readonly trusted: (packs: ReadonlyArray<SnapshotPack>) => ProjectCustomise | null } {
    const read = this.#read(projectId, dir);
    const trustedHash = this.#d.trustOf(projectId)?.customiseHash;
    const file = read.kind === "file" ? sha256(read.bytes) : read.kind === "unreadable" ? `${read.reason}:${read.message}` : NO_FILE;
    return { key: JSON.stringify([read.kind, file, trustedHash ?? null]), trusted: (packs) => projectFileState(read, trustedHash, packs).trusted };
  }

  /** The trusted file's `recommend`, as suggestions labelled `projectFile` (none while it does not apply). */
  suggestions(projectId: string, packs: ReadonlyArray<SnapshotPack>): ProjectSuggestion[] {
    return suggestionsOf(projectId, this.state(projectId, packs).trusted);
  }

  /** What the trust screen prints: the file, its profile expanded, the plugin settings it sets, what does not apply. */
  listing(projectId: string, packs: ReadonlyArray<SnapshotPack>): ProjectCustomiseListing {
    const state = this.state(projectId, packs);
    const ignored = ignoredOf(state, packs, this.#d.kernel ?? KERNEL_KEYS);
    const skipped = new Set(ignored.filter((i) => i.fromProfile === undefined && i.key !== undefined).map((i) => i.key));
    const settings = Object.entries(state.doc?.values ?? {})
      .filter(([k]) => k.startsWith("@") && !skipped.has(k))
      .map(([key, value]) => ({ key, valueJson: JSON.stringify(value) }));
    const p = state.profile;
    const suggestions = suggestionsOf(projectId, state.trusted);
    return {
      status: state.status,
      ...(state.customiseHash === undefined ? {} : { customiseHash: state.customiseHash }),
      ...(state.reason === undefined ? {} : { reason: state.reason }),
      ...(state.text === undefined ? {} : { fileText: state.text }),
      ...(p === undefined ? {} : { namedProfile: { id: p.id, ...(p.sha256 === undefined ? {} : { sha256: p.sha256 }), ...(p.def === undefined ? {} : { definitionJson: JSON.stringify(p.def, null, 2) }) } }),
      ...(settings.length === 0 ? {} : { pluginSettings: settings }),
      ...(ignored.length === 0 ? {} : { ignored }),
      ...(suggestions.length === 0 ? {} : { suggestions }),
    };
  }

  /**
   * What `agent.project.trust` checks before it changes anything when it carries
   * `expectedCustomiseHash`: the file must read and hash to what the person saw. Answers the hash
   * to record.
   */
  check(projectId: string, expected: string, packs: ReadonlyArray<SnapshotPack>): string {
    const state = projectFileState(this.#read(projectId), undefined, packs);
    if (state.customiseHash === undefined) {
      throw finError("INVALID_REQUEST", `${PROJECT_CUSTOMISE_FILE} cannot be read: ${state.message ?? state.reason}`, { projectId, field: "expectedCustomiseHash", reason: state.reason ?? "unreadable" }, `fix or remove ${PROJECT_CUSTOMISE_FILE}, then trust the project again`);
    }
    if (state.customiseHash !== expected) {
      throw finError("INVALID_REQUEST", `${PROJECT_CUSTOMISE_FILE} changed since it was shown`, { projectId, field: "expectedCustomiseHash", reason: "changed", customiseHash: state.customiseHash }, "list the project again and trust what it shows now");
    }
    return state.customiseHash;
  }
}

function suggestionsOf(projectId: string, trusted: ProjectCustomise | null): ProjectSuggestion[] {
  const ids = [...new Set(trusted?.plugins?.recommend ?? [])].filter((id) => PLUGIN_ID.test(id));
  return ids.map((id) => ({ id, projectId, reason: RECOMMEND_REASON, from: "projectFile" as const }));
}
