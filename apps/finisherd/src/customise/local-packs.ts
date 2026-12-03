// A person's own packs (8I Task 7, Decision C2; plugins-first-class §2.3, §4.2): `@local/server` in
// `<server-data>/server/pack/` and `@local/user` in `<server-data>/user/pack/`, ordinary unpacked
// content packs with no install, plan, switch or grants (8I Decision 3: not `plugins` rows).
//
// - **No link anywhere.** Every component from server data down to the pack (`user`, `user/pack`)
//   and every entry under the pack is `lstat`ed (`confined.ts`): a symbolic link, or anything but
//   a file or a folder, leaves the pack out whole, reported. The native validator follows a linked
//   folder, and an open checks only a path's last component.
// - **What is validated is what is served.** The pack's files are read once into memory (each
//   never through a link); the components above it and the folder are checked again after (each
//   entry's device and inode unchanged), so the bytes are the folder that was checked. A staged
//   copy of exactly those bytes, under `<server-data>/tmp/local-packs` (reached without a link),
//   is validated as the `local` source class (fin-node `validateManifest(dir, "local")`, passed
//   in). Styles and templates are then decoded from those bytes by the same native code installed
//   packs are served through (`Registry.canonicalStyle`, `canonicalTemplate`, passed in), so a
//   person's pack serves the same model (`"gap": "2/4"` is `"1/2"`); the folder is never opened
//   again for them. The class admits exactly the two ids and content only; the host checks both
//   again (a code pack is refused, a folder holding the other layer's id is left out).
// - **Re-read on change by file identity**, as hook and rule files are (`agent/file-cache.ts`): the
//   key is every entry's `(path, dev, ino, size, mtime, ctime)` under the folder, so editing a
//   style, not only the manifest, validates the pack again. A folder changed within `RACY_MS` of
//   the read, or while read, is read again at every read until it settles (`unsettled`: the
//   snapshot is not kept either). `digest` is the content validated: what a snapshot keys on.
// - **A pack that does not validate is left out whole** and reported (`packInvalid`, with the
//   validator's first refusal); no folder is no pack, not a problem. A pack past its size limits
//   is refused from its metadata alone, nothing read: settled until the folder changes. A failure
//   that is not the pack's (staging, the disk, the validator failing to run, a staged file it
//   reports missing: `lookupFailed`) is reported but never kept: the next read tries again. A
//   staged copy that cannot be removed is logged, never the result.
// - **Served beside installed packs** (`content()`, for `plugin.content.get`, `local-content.ts`).

import { createHash } from "node:crypto";
import { lstatSync, mkdtempSync, readdirSync, rmSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { AliasKind, FormatTemplate, Manifest, ProfileContribution, SettingContribution, ValidationReport } from "@finisher/core-types";
import { isPackagePath } from "../agent/definitions/bundled-files.ts";
import { firstLine, RACY_MS, readBytesOnce } from "../agent/file-cache.ts";
import type { LocalContent } from "../plugins/content.ts";
import type { InstalledFull } from "../plugins/tables.ts";
import { publisherScopes } from "../plugins/provenance.ts";
import { chainOf, stagingDir } from "./confined.ts";
import { jsonOf, localContent, messagesPath } from "./local-content.ts";
import { PACK_DIR, SERVER_LAYER_DIR, USER_LAYER_DIR } from "./paths.ts";
import type { CustomiseLayer, DefinitionsByKind } from "./types.ts";

/** The two layers a person's pack sits at. */
export type PersonLayer = "server" | "user";
export const PERSON_LAYERS: ReadonlyArray<PersonLayer> = ["server", "user"];
/** Each layer's pack folder, as components under server data. */
const PACK_PARTS: Readonly<Record<PersonLayer, ReadonlyArray<string>>> = { server: [SERVER_LAYER_DIR, PACK_DIR], user: [USER_LAYER_DIR, PACK_DIR] };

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
  /** Its caption styles by name, as installed packs serve theirs (the canonical model, no `id`). */
  readonly styles: ReadonlyMap<string, unknown>;
  /** Its format templates, in manifest order, canonical as installed packs serve theirs. */
  readonly templates: ReadonlyArray<FormatTemplate>;
  /** Its `en` messages, from the bytes validated. */
  readonly messages: Readonly<Record<string, unknown>>;
  /** The content validated: every package path and its bytes' hash. */
  readonly digest: string;
}

/**
 * A person's pack as read now. `unsettled`: neither kept here nor in a snapshot, so the next read
 * tries again (a folder changed within the racy window or while read, or a failure that was not
 * the pack's: staging, the disk).
 */
export type PackRead =
  | { readonly absent: true }
  | { readonly pack: LoadedPack; readonly unsettled?: true }
  | { readonly problem: LayerProblem; readonly unsettled?: true };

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

/** The size limits a pack is held to (these two by default; a test lowers them). */
export interface PackLimits {
  readonly fileMax: number;
  readonly bytesMax: number;
}
const LIMITS: PackLimits = { fileMax: PACK_FILE_MAX, bytesMax: PACK_BYTES_MAX };

type Walked =
  | { readonly absent: true }
  | { readonly error: string }
  | { readonly key: string; readonly racy: boolean; readonly files: ReadonlyArray<string> };

/** `dir`'s identity and its files' package paths; a link, or anything but a file or a folder, anywhere is an error. */
function walk(dir: string, now: number, limits: PackLimits): Walked {
  const parts: string[] = [];
  const files: string[] = [];
  let newest = 0;
  let total = 0;
  const visit = (path: string, rel: string, depth: number): string | undefined => {
    const st = lstatSync(path);
    const what = rel === "" ? "the folder" : rel;
    if (st.isSymbolicLink()) return `${what} is a link: a person's pack holds files and folders only`;
    if (!st.isDirectory() && !st.isFile()) return `${what} is not a file or a folder`;
    parts.push(`${rel}\0${st.isDirectory() ? "d" : "f"}\0${st.dev}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`);
    newest = Math.max(newest, st.mtimeMs, st.ctimeMs);
    if (parts.length > PACK_ENTRIES_MAX) return `more than ${PACK_ENTRIES_MAX} entries`;
    if (st.isFile()) {
      // Past the limits by its metadata alone: the pack is left out, nothing read (a settled
      // refusal, the same at every read until the folder changes).
      if (st.size > limits.fileMax) return `${rel} is larger than ${limits.fileMax} bytes`;
      total += st.size;
      if (total > limits.bytesMax) return `more than ${limits.bytesMax} bytes`;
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
function readAll(dir: string, paths: ReadonlyArray<string>, limits: PackLimits, readFile: typeof readBytesOnce): Map<string, Buffer> | string {
  const out = new Map<string, Buffer>();
  let total = 0;
  for (const rel of paths) {
    const got = readFile(join(dir, rel), limits.fileMax);
    if (!("bytes" in got)) return `${rel}: ${"absent" in got ? "removed while read" : got.error}`;
    total += got.bytes.length;
    if (total > limits.bytesMax) return `more than ${limits.bytesMax} bytes`;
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

/**
 * The names of `m`'s format templates (each file's own `name`), from the package in `dir` (an
 * installed pack's store folder). Each listed file is a package path, read through no link: the
 * pack's folder and every folder on the way are `lstat`ed before the read and found unchanged
 * after it, and the file itself is opened without following one (as the panel files are,
 * `plugins/ui/panel/assets.ts`). Anything else throws: the pack's facts are not read.
 */
export function templateNames(dir: string, m: Manifest): string[] {
  return (m.contributes?.formatTemplates ?? []).map((file) => {
    if (!isPackagePath(file)) throw new Error(`${JSON.stringify(file)} is not a package path`);
    const parts = file.split("/");
    const folders = () => {
      const top = (() => {
        try {
          return lstatSync(dir);
        } catch (e) {
          throw new Error(`${dir}: ${String((e as { code?: unknown }).code ?? firstLine(e))}`);
        }
      })();
      if (top.isSymbolicLink() || !top.isDirectory()) throw new Error(`the pack folder is a link or not a folder`);
      const chain = chainOf(dir, parts.slice(0, -1));
      if (!("ids" in chain)) throw new Error(`${file}: ${"absent" in chain ? "missing" : chain.error}`);
      return `${top.dev}:${top.ino}/${chain.ids}`;
    };
    const before = folders();
    const got = readBytesOnce(join(dir, ...parts));
    if (!("bytes" in got)) throw new Error(`${file}: ${"absent" in got ? "missing" : got.error}`);
    if (folders() !== before) throw new Error(`${file}: a folder on the way changed while read`);
    return String((JSON.parse(got.bytes.toString("utf8")) as { name?: unknown }).name);
  });
}

/** The native decoders installed packs are served through (fin-node `Registry.canonicalStyle`, `canonicalTemplate`): each throws on bytes that do not parse. */
export interface Canonical {
  readonly style: (bytes: Buffer) => unknown;
  readonly template: (bytes: Buffer) => FormatTemplate;
}

export interface LocalPacksDeps {
  /** The server data the packs and the staging folder sit in (canonical). */
  readonly serverData: string;
  /** fin-node's `validateManifest(dir, "local")`, its report parsed. */
  readonly validate: (dir: string) => Promise<ValidationReport>;
  readonly canonical: Canonical;
  /** A staged copy that could not be removed, and the like: never the read's result. */
  readonly log?: (message: string) => void;
  /** Removes a staged copy (`rmSync` recursive; a test makes it fail). */
  readonly remove?: (dir: string) => void;
  readonly limits?: PackLimits;
  /** Reads one of the pack's files (`readBytesOnce`; a test counts the reads). */
  readonly readFile?: typeof readBytesOnce;
  /** The clock the racy window is judged by. */
  readonly now?: () => number;
}

/** The manifest's name in a package (fin-plugin-api `MANIFEST_FILE`). */
const MANIFEST_FILE = "finisher-plugin.json";

/**
 * Whether the validator's refusal `x` says a file we staged is not there: the staged copy is
 * written from the bytes held, so that is a lookup that failed (an `EIO` while it listed a folder,
 * fin-registry `is_exact_file`), not the pack's fault, and the read is not kept. These are
 * `fileMissing` (fin-plugin-api `validate/files.rs`: `details.file`, a contribution's package path,
 * other than the manifest naming itself) and `missing` (no manifest, which is always staged). Every
 * other refusal naming a file (`formatTemplate`, `formatTemplateSize`, `duplicateTemplate`, a
 * style's or catalog's content check) is decided from bytes the validator read, and a file it could
 * not read is skipped there, never refused, so those stand.
 */
function lookupFailed(x: { readonly details?: unknown }, staged: ReadonlyMap<string, Buffer>): boolean {
  const d = (x.details ?? {}) as { readonly reason?: unknown; readonly file?: unknown };
  if (d.reason === "missing") return staged.has(MANIFEST_FILE);
  return d.reason === "fileMissing" && typeof d.file === "string" && d.file !== MANIFEST_FILE && staged.has(d.file);
}

const removeStaged = (dir: string): void => rmSync(dir, { recursive: true, force: true });

export class LocalPacks {
  readonly #d: LocalPacksDeps;
  readonly #now: () => number;
  readonly #kept = new Map<PersonLayer, { readonly key: string; readonly read: PackRead }>();

  constructor(d: LocalPacksDeps) {
    this.#d = d;
    this.#now = d.now ?? Date.now;
  }

  /** The pack folder of `layer`. */
  dirOf(layer: PersonLayer): string {
    return join(this.#d.serverData, ...PACK_PARTS[layer]);
  }

  /** The person's pack at `layer`: read and validated again only when its files changed. */
  async read(layer: PersonLayer): Promise<PackRead> {
    const dir = this.dirOf(layer);
    const refused = (message: string, unsettled = false): PackRead => ({ problem: { layer, reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message }, ...(unsettled ? { unsettled: true as const } : {}) });
    const above = chainOf(this.#d.serverData, PACK_PARTS[layer].slice(0, -1));
    if ("error" in above) {
      this.#kept.delete(layer);
      return refused(`${dir}: ${above.error}`);
    }
    if ("absent" in above) {
      this.#kept.delete(layer);
      return above;
    }
    const walked = walk(dir, this.#now(), this.#d.limits ?? LIMITS);
    if ("absent" in walked) {
      this.#kept.delete(layer);
      return walked;
    }
    if ("error" in walked) {
      this.#kept.delete(layer);
      return refused(`${dir}: ${walked.error}`);
    }
    const key = `${above.ids}\n${walked.key}`;
    const hit = this.#kept.get(layer);
    if (hit?.key === key && !walked.racy) return hit.read;
    const files = readAll(dir, walked.files, this.#d.limits ?? LIMITS, this.#d.readFile ?? readBytesOnce);
    // The same folders after the read (each component's and entry's device and inode): else the
    // bytes may not be the folder that was checked. Nothing is kept; the next read tries again.
    const aboveAfter = chainOf(this.#d.serverData, PACK_PARTS[layer].slice(0, -1));
    const after = walk(dir, this.#now(), this.#d.limits ?? LIMITS);
    if (typeof files === "string" || !("ids" in aboveAfter) || aboveAfter.ids !== above.ids || !("key" in after) || after.key !== walked.key) {
      this.#kept.delete(layer);
      return refused(`${dir}: ${typeof files === "string" ? files : "changed while it was read"}`, true);
    }
    const read = await this.#load(layer, files);
    if (walked.racy || "unsettled" in read) {
      this.#kept.delete(layer);
      return { ...read, unsettled: true } as PackRead;
    }
    this.#kept.set(layer, { key, read });
    return read;
  }

  /** `files` validated as a staged copy (exactly those bytes), and what they contribute. */
  async #load(layer: PersonLayer, files: ReadonlyMap<string, Buffer>): Promise<PackRead> {
    const refused = (code: string, message: string): PackRead => ({ problem: { layer, reason: "packInvalid", code, message } });
    // Not the pack's fault: reported, never kept.
    const failed = (message: string): PackRead => ({ problem: { layer, reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message }, unsettled: true });
    const stage = stagingDir(this.#d.serverData);
    if ("error" in stage) return failed(`${this.dirOf(layer)} cannot be checked: ${stage.error}`);
    let report: ValidationReport;
    let staged: string | undefined;
    try {
      staged = mkdtempSync(join(stage.dir, `${layer}-`));
      for (const [rel, bytes] of files) {
        mkdirSync(dirname(join(staged, rel)), { recursive: true });
        writeFileSync(join(staged, rel), bytes, { mode: 0o600, flag: "wx" });
      }
      report = await this.#d.validate(staged);
    } catch (e) {
      return failed(`${this.dirOf(layer)} cannot be checked: ${firstLine(e)}`);
    } finally {
      if (staged !== undefined) {
        try {
          (this.#d.remove ?? removeStaged)(staged);
        } catch (e) {
          this.#d.log?.(`finisherd: a staged copy of ${publisherScopes.personPack(layer)} could not be removed (${staged}): ${firstLine(e)}`);
        }
      }
    }
    const errors = report.errors ?? [];
    if (!report.ok || report.manifest == null) {
      const lost = errors.find((x) => lookupFailed(x, files));
      if (lost !== undefined) return failed(`${this.dirOf(layer)} cannot be checked: ${lost.message}`);
      const first = errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ?? errors[0];
      return refused(first?.code ?? "PLUGIN_MANIFEST_INVALID", first?.message ?? `${this.dirOf(layer)}: the pack does not validate`);
    }
    const m = report.manifest;
    const expected = publisherScopes.personPack(layer);
    if (m.kind !== "content") return refused("PLUGIN_MANIFEST_INVALID", `${expected} is content only; code needs developer mode (--plugin-dir)`);
    if (String(m.id) !== expected) return refused("PLUGIN_MANIFEST_INVALID", `${this.dirOf(layer)} holds ${String(m.id)}; this folder holds ${expected} only`);
    try {
      const bytesOf = (rel: string): Buffer => {
        const b = files.get(rel);
        if (b === undefined) throw new Error(`${rel}: not in the pack`);
        return b;
      };
      const styles = new Map((m.contributes?.captionStyles ?? []).map((s) => [s.name, this.#d.canonical.style(bytesOf(s.file))] as const));
      const templates = (m.contributes?.formatTemplates ?? []).map((file) => this.#d.canonical.template(bytesOf(file)));
      const catalogue = m.messages === undefined || !files.has(messagesPath(m.messages)) ? {} : jsonOf(files, messagesPath(m.messages));
      const messages = typeof catalogue === "object" && catalogue !== null && !Array.isArray(catalogue) ? (catalogue as Record<string, unknown>) : {};
      return { pack: { id: expected, version: String(m.version), manifest: m, facts: factsOf(m, templates.map((t) => t.name)), styles, templates, messages, digest: digestOf(files) } };
    } catch (e) {
      return refused("PLUGIN_MANIFEST_INVALID", `${expected}: ${firstLine(e)}`);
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
