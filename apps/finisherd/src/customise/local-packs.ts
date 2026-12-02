// A person's own packs (8I Task 7, Decision C2; plugins-first-class §2.3, §4.2): `@local/server` in
// `<server-data>/server/pack/` and `@local/user` in `<server-data>/user/pack/`, ordinary unpacked
// content packs with no install, plan, switch or grants (8I Decision 3: not `plugins` rows).
//
// - **Validated as the `local` source class** (fin-node `validateManifest(dir, "local")`, passed
//   in): every file checked as an install checks it. The class admits exactly the two ids and
//   content only; the host checks both again (a code pack is refused, a folder holding the other
//   layer's id is left out), so a validator that ever answered otherwise changes nothing.
// - **Re-read on change by file identity**, as hook and rule files are (`agent/file-cache.ts`): the
//   key is every entry's `(path, ino, size, mtime, ctime)` under the folder, so editing a style,
//   not only the manifest, validates the pack again. A folder with an entry changed within
//   `RACY_MS` of the read is validated at every read until it settles.
// - **A pack that does not validate is left out whole** and reported (`packInvalid`, with the
//   validator's first refusal); no folder is no pack, not a problem.
// - **Served beside installed packs** (`content()`, for `plugin.content.get`): a style or a format
//   template, read from the validated folder. Native `packStyle` reads only the plugin store, so
//   the files are read here, through `readBytesOnce` (never through a link).

import { lstatSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { FinError, type PluginContentGetRequest, type PluginContentResult, type PluginContentStyle } from "@finisher/contracts";
import type { AliasKind, FormatTemplate, Manifest, ProfileContribution, SettingContribution, ValidationReport } from "@finisher/core-types";
import { Effect } from "effect";
import { firstLine, RACY_MS, readBytesOnce } from "../agent/file-cache.ts";
import { finError } from "../errors.ts";
import type { LocalContent } from "../plugins/content.ts";
import type { InstalledFull } from "../plugins/tables.ts";
import { publisherScopes } from "../plugins/provenance.ts";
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
  readonly dir: string;
  readonly manifest: Manifest;
  readonly facts: PackFacts;
  /** The folder's identity when it was validated. */
  readonly key: string;
}

export type PackRead = { readonly absent: true } | { readonly pack: LoadedPack } | { readonly problem: LayerProblem };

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

type Walked = { readonly absent: true } | { readonly error: string } | { readonly key: string; readonly racy: boolean };

/** `dir`'s identity: every entry under it, never through a link. */
function walk(dir: string, now: number): Walked {
  const parts: string[] = [];
  let newest = 0;
  const visit = (path: string, rel: string, depth: number): string | undefined => {
    const st = lstatSync(path);
    parts.push(`${rel}\0${st.isDirectory() ? "d" : st.isFile() ? "f" : "o"}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`);
    newest = Math.max(newest, st.mtimeMs, st.ctimeMs);
    if (parts.length > PACK_ENTRIES_MAX) return `more than ${PACK_ENTRIES_MAX} entries`;
    if (!st.isDirectory()) return undefined;
    if (depth > PACK_DEPTH_MAX) return `deeper than ${PACK_DEPTH_MAX} folders`;
    for (const name of readdirSync(path).sort()) {
      const why = visit(join(path, name), rel === "" ? name : `${rel}/${name}`, depth + 1);
      if (why !== undefined) return why;
    }
    return undefined;
  };
  try {
    const root = lstatSync(dir);
    if (!root.isDirectory()) return { error: "not a folder" };
    const why = visit(dir, "", 0);
    return why === undefined ? { key: parts.join("\n"), racy: newest >= now - RACY_MS } : { error: why };
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? firstLine(e)) };
  }
}

/** The names of `m`'s format templates (each file's own `name`), read from the package in `dir`. */
export function templateNames(dir: string, m: Manifest): string[] {
  return (m.contributes?.formatTemplates ?? []).map((file) => String((readJson(dir, file) as { name?: unknown }).name));
}

/** A package file's JSON, read once and never through a link. */
function readJson(dir: string, file: string): unknown {
  const got = readBytesOnce(join(dir, file));
  if (!("bytes" in got)) throw new Error(`${file}: ${"absent" in got ? "missing" : got.error}`);
  return JSON.parse(got.bytes.toString("utf8")) as unknown;
}

export interface LocalPacksDeps {
  readonly dirs: Readonly<Record<PersonLayer, string>>;
  /** fin-node's `validateManifest(dir, "local")`, its report parsed. */
  readonly validate: (dir: string) => Promise<ValidationReport>;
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

  /** The person's pack at `layer`: validated again only when its files changed. */
  async read(layer: PersonLayer): Promise<PackRead> {
    const dir = this.#d.dirs[layer];
    const walked = walk(dir, this.#now());
    if ("absent" in walked) {
      this.#kept.delete(layer);
      return walked;
    }
    if ("error" in walked) return { problem: { layer, reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: `${dir}: ${walked.error}` } };
    const hit = this.#kept.get(layer);
    if (hit?.key === walked.key) return hit.read;
    const read = await this.#load(layer, dir, walked.key);
    if (walked.racy) this.#kept.delete(layer);
    else this.#kept.set(layer, { key: walked.key, read });
    return read;
  }

  async #load(layer: PersonLayer, dir: string, key: string): Promise<PackRead> {
    const refused = (code: string, message: string): PackRead => ({ problem: { layer, reason: "packInvalid", code, message } });
    let report: ValidationReport;
    try {
      report = await this.#d.validate(dir);
    } catch (e) {
      const err = e as { code?: unknown };
      return refused(typeof err.code === "string" ? err.code : "PLUGIN_MANIFEST_INVALID", firstLine(e));
    }
    const errors = report.errors ?? [];
    if (!report.ok || report.manifest == null) {
      const first = errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ?? errors[0];
      return refused(first?.code ?? "PLUGIN_MANIFEST_INVALID", first?.message ?? `${dir}: the pack does not validate`);
    }
    const m = report.manifest;
    const expected = publisherScopes.personPack(layer);
    if (m.kind !== "content") return refused("PLUGIN_MANIFEST_INVALID", `${expected} is content only; code needs developer mode (--plugin-dir)`);
    if (String(m.id) !== expected) return refused("PLUGIN_MANIFEST_INVALID", `${dir} holds ${String(m.id)}; this folder holds ${expected} only`);
    try {
      return { pack: { id: expected, version: String(m.version), dir, manifest: m, facts: factsOf(m, templateNames(dir, m)), key } };
    } catch (e) {
      return refused("PLUGIN_MANIFEST_INVALID", firstLine(e));
    }
  }

  /** The person's packs as `plugin.content.get` serves them, beside installed packs. */
  content(): LocalContent {
    return { get: (req) => Effect.flatMap(Effect.promise(() => this.#packOf(req.id)), (pack) => (pack === undefined ? Effect.succeed(undefined) : serve(pack, req))) };
  }

  /** The pack `id` names, if it is a person's pack that is there; one that does not validate fails. */
  async #packOf(id: string): Promise<LoadedPack | FinError | undefined> {
    const layer = PERSON_LAYERS.find((l) => publisherScopes.personPack(l) === id);
    if (layer === undefined) return undefined;
    const read = await this.read(layer);
    if ("absent" in read) return undefined;
    if ("problem" in read) return finError("PLUGIN_MANIFEST_INVALID", read.problem.message, { path: "", reason: "localPack" }, "Fix the pack's files; it is read again when they change.");
    return read.pack;
  }
}

const notFound = (req: PluginContentGetRequest, what: string, available: ReadonlyArray<string>) =>
  finError("NOT_FOUND", `${req.id} has no ${what} ${req.name}`, { kind: req.kind, id: req.id, name: req.name, available: [...available] }, "Name one of the pack's own.");

/** One style or template of a validated person's pack. */
function serve(pack: LoadedPack | FinError, req: PluginContentGetRequest): Effect.Effect<PluginContentResult, FinError> {
  if (pack instanceof FinError) return Effect.fail(pack);
  return Effect.try({
    try: (): PluginContentResult => {
      const c = pack.manifest.contributes;
      if (req.kind === "formatTemplate") {
        const templates = (c?.formatTemplates ?? []).map((file) => readJson(pack.dir, file) as FormatTemplate);
        const found = templates.find((t) => t.name === req.name);
        if (found === undefined) throw notFound(req, "format template", templates.map((t) => t.name));
        return { id: pack.id, version: pack.version, kind: "formatTemplate", name: found.name, ref: `${pack.id}:${found.name}`, template: found };
      }
      const styles = c?.captionStyles ?? [];
      const entry = styles.find((s) => s.name === req.name);
      if (entry === undefined) throw notFound(req, "caption style", styles.map((s) => s.name));
      const { id: _id, ...style } = readJson(pack.dir, entry.file) as Record<string, unknown>;
      const title = entry.title === undefined ? undefined : titleOf(pack, entry.title);
      return { id: pack.id, version: pack.version, kind: "captionStyle", name: entry.name, ...(title === undefined ? {} : { title }), style: style as PluginContentStyle["style"] };
    },
    catch: (e) => (e instanceof FinError ? e : finError("PLUGIN_MANIFEST_INVALID", `${pack.id}: ${firstLine(e)}`, { path: "", reason: "localPack" }, "Fix the pack's files; it is read again when they change.")),
  });
}

/** A message key's English text from the pack's own catalogue, else the key (as fin-node's `title`). */
function titleOf(pack: LoadedPack, key: string): string {
  const messages = pack.manifest.messages;
  if (messages === undefined) return key;
  try {
    const text = (readJson(pack.dir, `${messages}/en.json`) as Record<string, unknown>)[key];
    return typeof text === "string" ? text : key;
  } catch {
    return key;
  }
}
