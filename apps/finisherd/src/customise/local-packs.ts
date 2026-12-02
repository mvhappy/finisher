// A person's own packs (8I Task 7, Decision C2; plugins-first-class §2.3, §4.2): `@local/server` in
// `<server-data>/server/pack/` and `@local/user` in `<server-data>/user/pack/`, ordinary unpacked
// content packs with no install, plan, switch or grants (8I Decision 3: not `plugins` rows).
//
// - **No link anywhere.** The folder and every entry under it are `lstat`ed: a symbolic link (or
//   anything but a file or a folder) leaves the pack out whole, reported, since the native
//   validator follows a linked folder and a file opened under one would come from outside the pack.
// - **What is validated is what is served.** The pack's files are read once into memory (each
//   never through a link, the folder walked again after to see it did not change meanwhile), a
//   staged copy of exactly those bytes is validated as the `local` source class (fin-node
//   `validateManifest(dir, "local")`, passed in), and styles, templates and titles are served from
//   those bytes; the folder is never opened again for them. The class admits exactly the two ids
//   and content only; the host checks both again (a code pack is refused, a folder holding the
//   other layer's id is left out), so a validator that ever answered otherwise changes nothing.
// - **Re-read on change by file identity**, as hook and rule files are (`agent/file-cache.ts`): the
//   key is every entry's `(path, ino, size, mtime, ctime)` under the folder, so editing a style,
//   not only the manifest, validates the pack again. A folder with an entry changed within
//   `RACY_MS` of the read is read and validated at every read until it settles, and its read is
//   marked `racy` (the snapshot is then not kept either). `digest` is the content of what was
//   validated: what a snapshot keys on.
// - **A pack that does not validate is left out whole** and reported (`packInvalid`, with the
//   validator's first refusal); no folder is no pack, not a problem.
// - **Served beside installed packs** (`content()`, for `plugin.content.get`): native `packStyle`
//   reads only the plugin store, so `local-content.ts` serves the validated bytes.

import { createHash } from "node:crypto";
import { lstatSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { AliasKind, Manifest, ProfileContribution, SettingContribution, ValidationReport } from "@finisher/core-types";
import { firstLine, RACY_MS, readBytesOnce } from "../agent/file-cache.ts";
import type { LocalContent } from "../plugins/content.ts";
import type { InstalledFull } from "../plugins/tables.ts";
import { publisherScopes } from "../plugins/provenance.ts";
import { jsonOf, localContent } from "./local-content.ts";
import type { CustomiseLayer, DefinitionsByKind } from "./types.ts";

/** The two layers a person's pack sits at. */
export type PersonLayer = "server" | "user";
export const PERSON_LAYERS: ReadonlyArray<PersonLayer> = ["server", "user"];

/** An installed plugin as the snapshot reads it (a `plugins` row; `dir` as `control.db` records it). */
export interface PackRow {
  readonly id: string;
  readonly version: string;
  readonly dir: string;
  readonly kind: string;
  readonly enabled: boolean;
  readonly state: string;
  readonly source: InstalledFull["source"];
}

/** What a pack contributes to customisation: its settings, profiles and named definitions. */
export interface PackFacts {
  readonly settings: ReadonlyArray<SettingContribution>;
  readonly profiles: ReadonlyArray<ProfileContribution>;
  readonly definitions: DefinitionsByKind;
  readonly titles: Readonly<Partial<Record<AliasKind, Readonly<Record<string, string>>>>>;
}

/** Why a layer, or a person's pack, applies nothing (listed in `problems`). */
export interface LayerProblem {
  readonly layer: CustomiseLayer;
  readonly reason: "unreadable" | "packInvalid";
  readonly code?: string;
  readonly message: string;
}

export interface LoadedPack {
  readonly id: string;
  readonly version: string;
  readonly manifest: Manifest;
  readonly facts: PackFacts;
  /** The bytes validated, by package path (`styles/bold.json`): all that is ever served. */
  readonly files: ReadonlyMap<string, Buffer>;
  /** The content validated: every package path and its bytes' hash. */
  readonly digest: string;
}

/** A person's pack as read now; `racy`: its folder changed within the racy window (nothing kept). */
export type PackRead =
  | { readonly absent: true }
  | { readonly pack: LoadedPack; readonly racy?: true }
  | { readonly problem: LayerProblem; readonly racy?: true };

/** The kinds `settings` and `profiles`, which the generated `Contributes` lists once a host consumes them (Tasks 12, 13). */
interface CustomiseContributes {
  readonly settings?: ReadonlyArray<SettingContribution>;
  readonly profiles?: ReadonlyArray<ProfileContribution>;
}

/** A pack's facts from its validated manifest and its format templates' names. */
export function factsOf(m: Manifest, templateNames: ReadonlyArray<string>): PackFacts {
  const c = m.contributes;
  const own = (c ?? {}) as CustomiseContributes;
  const definitions: Partial<Record<AliasKind, string[]>> = {};
  const titles: Partial<Record<AliasKind, Record<string, string>>> = {};
  const add = (kind: AliasKind, name: string, title?: string) => {
    (definitions[kind] ??= []).push(name);
    if (title !== undefined) (titles[kind] ??= {})[name] = title;
  };
  for (const s of c?.captionStyles ?? []) add("captionStyle", s.name, s.title);
  for (const t of templateNames) add("formatTemplate", t);
  for (const p of own.profiles ?? []) add("profile", p.name, p.title);
  return { settings: own.settings ?? [], profiles: own.profiles ?? [], definitions, titles };
}


/** The largest number of entries a person's pack folder may hold; past it the pack is left out. */
const PACK_ENTRIES_MAX = 1024;
const PACK_DEPTH_MAX = 8;
/** The largest file, and the most bytes in all, a person's pack may hold (it is held in memory). */
const PACK_FILE_MAX = 4 * 1024 * 1024;
const PACK_BYTES_MAX = 32 * 1024 * 1024;

type Walked =
  | { readonly absent: true }
  | { readonly error: string }
  | { readonly key: string; readonly racy: boolean; readonly files: ReadonlyArray<string> };

/** `dir`'s identity and its files' package paths; a link, or anything but a file or a folder, anywhere is an error. */
function walk(dir: string, now: number): Walked {
  const parts: string[] = [];
  const files: string[] = [];
  let newest = 0;
  const visit = (path: string, rel: string, depth: number): string | undefined => {
    const st = lstatSync(path);
    const what = rel === "" ? "the folder" : rel;
    if (st.isSymbolicLink()) return `${what} is a link: a person's pack holds files and folders only`;
    if (!st.isDirectory() && !st.isFile()) return `${what} is not a file or a folder`;
    parts.push(`${rel}\0${st.isDirectory() ? "d" : "f"}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`);
    newest = Math.max(newest, st.mtimeMs, st.ctimeMs);
    if (parts.length > PACK_ENTRIES_MAX) return `more than ${PACK_ENTRIES_MAX} entries`;
    if (st.isFile()) {
      files.push(rel);
      return undefined;
    }
    if (depth > PACK_DEPTH_MAX) return `deeper than ${PACK_DEPTH_MAX} folders`;
    for (const name of readdirSync(path).sort()) {
      const why = visit(join(path, name), rel === "" ? name : `${rel}/${name}`, depth + 1);
      if (why !== undefined) return why;
    }
    return undefined;
  };
  try {
    const why = visit(dir, "", 0);
    return why === undefined ? { key: parts.join("\n"), racy: newest >= now - RACY_MS, files } : { error: why };
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return parts.length === 0 && (code === "ENOENT" || code === "ENOTDIR") ? { absent: true } : { error: String(code ?? firstLine(e)) };
  }
}

/** Every file of `paths` under `dir`, read once and never through a link. */
function readAll(dir: string, paths: ReadonlyArray<string>): Map<string, Buffer> | string {
  const out = new Map<string, Buffer>();
  let total = 0;
  for (const rel of paths) {
    const got = readBytesOnce(join(dir, rel), PACK_FILE_MAX);
    if (!("bytes" in got)) return `${rel}: ${"absent" in got ? "removed while read" : got.error}`;
    total += got.bytes.length;
    if (total > PACK_BYTES_MAX) return `more than ${PACK_BYTES_MAX} bytes`;
    out.set(rel, got.bytes);
  }
  return out;
}

/** What `files` hold: each package path with its bytes' hash. */
function digestOf(files: ReadonlyMap<string, Buffer>): string {
  const h = createHash("sha256");
  for (const [rel, bytes] of [...files].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) h.update(`${rel}\0${createHash("sha256").update(bytes).digest("hex")}\n`);
  return `sha256:${h.digest("hex")}`;
}

/** The names of `m`'s format templates (each file's own `name`), from the package in `dir` (an installed pack's store folder). */
export function templateNames(dir: string, m: Manifest): string[] {
  return (m.contributes?.formatTemplates ?? []).map((file) => {
    const got = readBytesOnce(join(dir, file));
    if (!("bytes" in got)) throw new Error(`${file}: ${"absent" in got ? "missing" : got.error}`);
    return String((JSON.parse(got.bytes.toString("utf8")) as { name?: unknown }).name);
  });
}

export interface LocalPacksDeps {
  readonly dirs: Readonly<Record<PersonLayer, string>>;
  /** fin-node's `validateManifest(dir, "local")`, its report parsed. */
  readonly validate: (dir: string) => Promise<ValidationReport>;
  /** A private folder the read bytes are staged in for the validator (each stage is removed after). */
  readonly stage: string;
  /** The clock the racy window is judged by. */
  readonly now?: () => number;
}

export class LocalPacks {
  readonly #d: LocalPacksDeps;
  readonly #now: () => number;
  readonly #kept = new Map<PersonLayer, { readonly key: string; readonly read: PackRead }>();

  constructor(d: LocalPacksDeps) {
    this.#d = d;
    this.#now = d.now ?? Date.now;
  }

  /** The person's pack at `layer`: read and validated again only when its files changed. */
  async read(layer: PersonLayer): Promise<PackRead> {
    const dir = this.#d.dirs[layer];
    const refused = (message: string, racy = false): PackRead => ({ problem: { layer, reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message }, ...(racy ? { racy: true as const } : {}) });
    const walked = walk(dir, this.#now());
    if ("absent" in walked) {
      this.#kept.delete(layer);
      return walked;
    }
    if ("error" in walked) {
      this.#kept.delete(layer);
      return refused(`${dir}: ${walked.error}`);
    }
    const hit = this.#kept.get(layer);
    if (hit?.key === walked.key && !walked.racy) return hit.read;
    const files = readAll(dir, walked.files);
    const after = walk(dir, this.#now());
    // Changed while read: nothing is kept, the next read tries again.
    if (typeof files === "string" || !("key" in after) || after.key !== walked.key) {
      this.#kept.delete(layer);
      return refused(`${dir}: ${typeof files === "string" ? files : "changed while it was read"}`, true);
    }
    const read = await this.#load(layer, files);
    if (walked.racy) {
      this.#kept.delete(layer);
      return { ...read, racy: true } as PackRead;
    }
    this.#kept.set(layer, { key: walked.key, read });
    return read;
  }

  /** `files` validated as a staged copy (exactly those bytes), and what they contribute. */
  async #load(layer: PersonLayer, files: ReadonlyMap<string, Buffer>): Promise<PackRead> {
    const refused = (code: string, message: string): PackRead => ({ problem: { layer, reason: "packInvalid", code, message } });
    let report: ValidationReport;
    let staged: string | undefined;
    try {
      mkdirSync(this.#d.stage, { recursive: true, mode: 0o700 });
      staged = mkdtempSync(join(this.#d.stage, `${layer}-`));
      for (const [rel, bytes] of files) {
        mkdirSync(dirname(join(staged, rel)), { recursive: true });
        writeFileSync(join(staged, rel), bytes, { mode: 0o600 });
      }
      report = await this.#d.validate(staged);
    } catch (e) {
      const err = e as { code?: unknown };
      return refused(typeof err.code === "string" ? err.code : "PLUGIN_MANIFEST_INVALID", firstLine(e));
    } finally {
      if (staged !== undefined) rmSync(staged, { recursive: true, force: true });
    }
    const errors = report.errors ?? [];
    if (!report.ok || report.manifest == null) {
      const first = errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ?? errors[0];
      return refused(first?.code ?? "PLUGIN_MANIFEST_INVALID", first?.message ?? `${this.#d.dirs[layer]}: the pack does not validate`);
    }
    const m = report.manifest;
    const expected = publisherScopes.personPack(layer);
    if (m.kind !== "content") return refused("PLUGIN_MANIFEST_INVALID", `${expected} is content only; code needs developer mode (--plugin-dir)`);
    if (String(m.id) !== expected) return refused("PLUGIN_MANIFEST_INVALID", `${this.#d.dirs[layer]} holds ${String(m.id)}; this folder holds ${expected} only`);
    try {
      const names = (m.contributes?.formatTemplates ?? []).map((file) => String((jsonOf(files, file) as { name?: unknown }).name));
      return { pack: { id: expected, version: String(m.version), manifest: m, facts: factsOf(m, names), files, digest: digestOf(files) } };
    } catch (e) {
      return refused("PLUGIN_MANIFEST_INVALID", firstLine(e));
    }
  }

  /** The person's packs as `plugin.content.get` serves them, beside installed packs. */
  content(): LocalContent {
    return localContent((id) => {
      const layer = PERSON_LAYERS.find((l) => publisherScopes.personPack(l) === id);
      return layer === undefined ? Promise.resolve(undefined) : this.read(layer);
    });
  }
}
