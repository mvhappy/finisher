// The layer sources and the snapshot the resolvers read (8I Task 7; plugins-first-class §4.2, §4.6,
// §4.7, §4.8). `resolve.ts` and `names.ts` are pure over a `Snapshot`; this module reads what it
// holds and caches it.
//
// - **What is read.** `managed-settings.json`'s `customise` key (`{locks, forbid}`, the ceiling),
//   `server/customise.json` (the `server` layer), `settings.json`'s `customise` key (the `user`
//   layer), the project's `local` row in `control.db`, the installed plugins' settings, profiles
//   and definitions, and the person's two packs (`local-packs.ts`). Files are read through
//   `agent/file-cache.ts` (`readCached`: kept by file identity, never a racy write); the person's
//   saved prompts and a project's trusted ones come from `agent/saved-prompts.ts` (passed in).
// - **A file that does not read applies nothing from its layer** and is listed in `problems`
//   (`unreadable`), never half a layer. Except `managed`: an unreadable one locks nothing but
//   forbids every installed plugin that did not come with the app until it is fixed (fail closed,
//   as an unreadable `managed` rules layer denies). A pack that does not validate is left out
//   whole and listed (`packInvalid`).
// - **Provenance is asked here, never in the resolvers** (fc §2.4 gate 3): `plugins/provenance.ts`
//   says each installed pack's `home` (`bundled` when the app installs it, else `plugin`) and
//   whether a bare name reaches it (`shortName`); the person's packs are `home: server | user`,
//   `person: true`.
// - **The project layer** (`project.trusted`) is `finisher.customise.json` while the project is
//   trusted for it under `customiseHash` (`project-file.ts`, the `project` input; the hash covers
//   the profile it names, so it is decided over the packs built here); without the input a
//   project's layer is `null`, so nothing of a project file applies. A project's own prompts follow
//   their own trust (`promptsHash`), listed only when trusted.
// - **A kind `managed` forbids** (`forbid.kinds`, Task 11c) is served from no pack: a pack's
//   definitions of it reach no name (`servedFacts`), and a forbidden `profiles` kind applies no
//   pack's profile.
// - **Cached** per project by everything it was built from: the files' content hashes, the plugin
//   rows, the `local` row, the person's packs' identities, the prompts and the project input. An
//   unchanged input answers the same snapshot object; an installed pack's facts are kept by its
//   store folder (which names its version and tree hash).

import { lstatSync } from "node:fs";
import type { CustomiseDoc, KernelKey, ProjectCustomise } from "@finisher/core-types";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { type Read, readCached } from "../agent/file-cache.ts";
import { installedBy, shortName, whatItIs } from "../plugins/provenance.ts";
import { parseDoc, parseManaged } from "./doc.ts";
import { KERNEL_CAPTION_PRESETS } from "./kernel-names.ts";
import { type LayerProblem, type LocalPacks, type PackFacts, type PackRead, type PackRow, PERSON_LAYERS } from "./local-packs.ts";
import type { LayerFiles } from "./paths.ts";
import { kernelValueProblem, valueTooLarge } from "./values.ts";
import type { CustomiseStore } from "./store.ts";
import type { ActiveProfile, CustomiseLayer, DefinitionsByKind, ManagedDoc, Snapshot, SnapshotPack } from "./types.ts";
import type { AliasKind } from "@finisher/core-types";

/** Saved prompt names by where they come from (`SavedPrompts.list`): the person's, a trusted project's, the bundle's. */
export interface PromptNames {
  readonly settings: ReadonlyArray<string>;
  readonly project: ReadonlyArray<string>;
  readonly bundle: ReadonlyArray<string>;
}

/**
 * The project file's layer (Task 8, `project-file.ts` `ProjectFiles.layer`): `key` changes with the
 * file and its trust; `trusted` is the file when it applies over the snapshot's packs (the profile
 * it names is hashed from them), else `null`.
 */
export interface ProjectLayer {
  readonly key: string;
  readonly trusted: (packs: ReadonlyArray<SnapshotPack>) => ProjectCustomise | null;
}

/**
 * Where a project is read from: the folder the chain captured and authorized
 * (`RuleFacts.projectDirs`), never looked up again. Without one, no project file and no project
 * prompts are read: the project layer is empty (fail closed).
 */
export interface BuildAt {
  readonly dir?: string;
}

export interface SourcesDeps {
  readonly files: LayerFiles;
  readonly store: CustomiseStore;
  readonly packs: Pick<LocalPacks, "read">;
  /** Every installed plugin. */
  readonly rows: () => ReadonlyArray<PackRow>;
  /** An installed pack's facts from its store folder; a throw leaves it out (`packInvalid`). */
  readonly factsOfRow: (row: PackRow) => Promise<PackFacts>;
  readonly prompts?: (projectId?: string, dir?: string) => PromptNames;
  /** The project file (`ProjectFiles.layer`, from `dir` when given); absent, a project's layer is `null`. */
  readonly project?: (projectId: string, dir?: string) => ProjectLayer;
  /** The kernel key table (`KERNEL_KEYS` unless a test passes another). */
  readonly kernel?: ReadonlyArray<KernelKey>;
}

export interface Built {
  readonly snapshot: Snapshot;
  readonly problems: ReadonlyArray<LayerProblem>;
}

/** Snapshots kept at most (one per project asked; past it the cache starts again). */
const SNAPSHOTS_MAX = 256;
const EMPTY: CustomiseDoc = Object.freeze({});

/** What a layer file read as: its document (or `undefined` for none), its cache key, and why it does not apply. */
interface LayerRead<T> {
  readonly value?: T;
  readonly key: string;
  readonly problem?: LayerProblem;
}

function layerOf<T>(read: Read<T | undefined>, layer: CustomiseLayer, path: string): LayerRead<T> {
  if ("absent" in read) return { key: "absent" };
  if ("error" in read) return { key: `error:${read.error}`, problem: { layer, reason: "unreadable", message: `${path}: ${read.error}` } };
  if (read.invalid !== undefined) return { key: read.hash, problem: { layer, reason: "unreadable", message: `${path}: ${read.invalid}` } };
  return read.value === undefined ? { key: read.hash } : { key: read.hash, value: read.value };
}

/** The `customise` key of a settings file, if it has one; a document that is not an object does not read (as `agent/trust.ts` refuses one). */
function customiseKey(json: unknown, file: string): unknown {
  if (typeof json !== "object" || json === null || Array.isArray(json)) throw new Error(`${file} is not an object`);
  return (json as { customise?: unknown }).customise;
}

/**
 * `managed` fails closed: a path that reads as absent but is there (a dangling link: `open` says
 * `ENOENT`) does not read. Only for `managed`; the other layers' readers are unchanged.
 */
function managedOf(read: LayerRead<ManagedDoc>, path: string): LayerRead<ManagedDoc> {
  if (read.key !== "absent") return read;
  try {
    lstatSync(path);
  } catch {
    return read;
  }
  return { key: "present-unreadable", problem: { layer: "managed", reason: "unreadable", message: `${path}: not a regular file that can be read` } };
}

/** What a person's pack read produced: its validated content's digest, not its files' identity. */
const packKey = (r: PackRead): string => ("absent" in r ? "absent" : "problem" in r ? `problem:${r.problem.message}` : r.pack.digest);

/** The id list `managed` locks `profiles.active` to, if it locks it (a value that is no list of ids switches none on). */
function lockedProfiles(managed: ManagedDoc): ReadonlyArray<string> | undefined {
  const values = managed.values;
  if (values === undefined || !Object.hasOwn(values, PROFILES_ACTIVE)) return undefined;
  const v = values[PROFILES_ACTIVE];
  return activeListOk(v) ? (v as string[]) : [];
}

/**
 * A `profiles.active` list as the resolver admits one (`values.ts`: refs, each once, no longer than
 * an answer carries); another switches none on, so the snapshot applies what `get` reports.
 */
function activeListOk(v: unknown): boolean {
  const row = KERNEL_KEYS.find((k) => k.name === PROFILES_ACTIVE);
  return row !== undefined && kernelValueProblem(row, PROFILES_ACTIVE, v) === undefined && !valueTooLarge(v);
}

const PROFILES_ACTIVE = "profiles.active";

/** The contribution kind (`forbid.kinds`) an alias kind's definitions come from. */
const KIND_OF_ALIAS: Readonly<Record<AliasKind, string>> = {
  captionStyle: "captionStyles",
  formatTemplate: "formatTemplates",
  exportPreset: "exportPresets",
  editPreset: "editPresets",
  theme: "ui.themes",
  layout: "ui.layouts",
  role: "roles",
  prompt: "prompts",
  skill: "skills",
  rubric: "rubrics",
  qaProfile: "qaProfiles",
  keymap: "ui.keymaps",
  provider: "providers",
  profile: "profiles",
};

/**
 * A pack's facts as served under `managed`'s `forbid.kinds` (Task 11c): no definition or title of
 * a forbidden kind, and no profile when `profiles` is; the same object when nothing is forbidden.
 */
export function servedFacts<T extends Pick<SnapshotPack, "definitions" | "titles" | "profiles">>(facts: T, managed: ManagedDoc): T {
  const kinds = managed.unreadable === true ? undefined : managed.forbid?.kinds;
  if (kinds === undefined || kinds.length === 0) return facts;
  const keep = <V>(by: Readonly<Partial<Record<AliasKind, V>>> | undefined) =>
    by === undefined ? undefined : (Object.fromEntries(Object.entries(by).filter(([k]) => !kinds.includes(KIND_OF_ALIAS[k as AliasKind]))) as Partial<Record<AliasKind, V>>);
  const definitions = keep(facts.definitions) as DefinitionsByKind | undefined;
  const titles = keep(facts.titles);
  return {
    ...facts,
    ...(definitions === undefined ? {} : { definitions }),
    ...(titles === undefined ? {} : { titles }),
    ...(kinds.includes("profiles") ? { profiles: [] } : {}),
  };
}

export class LayerSources {
  readonly #d: SourcesDeps;
  readonly #kernel: ReadonlyArray<KernelKey>;
  readonly #built = new Map<string, { readonly key: string; readonly built: Built }>();
  readonly #facts = new Map<string, PackFacts>();

  constructor(d: SourcesDeps) {
    this.#d = d;
    this.#kernel = d.kernel ?? KERNEL_KEYS;
  }

  /** `managed-settings.json`'s `customise` key as it reads now (cached by file identity). */
  #managed(): LayerRead<ManagedDoc> {
    const { files } = this.#d;
    return managedOf(
      layerOf(
        readCached(files.managed, "customise.managed", (j) => {
          const c = customiseKey(j, "managed-settings.json");
          return c === undefined ? undefined : parseManaged(c);
        }),
        "managed",
        files.managed,
      ),
      files.managed,
    );
  }

  /**
   * `managed` alone, synchronously (the hook stops read it at every handler's run, Task 11b): the
   * file as it reads, or `{unreadable: true}` (no plugin list: the stops never act on one).
   */
  managedNow(): ManagedDoc {
    const managed = this.#managed();
    return managed.problem !== undefined ? { unreadable: true } : (managed.value ?? {});
  }

  /** The snapshot for `projectId` (server-wide without one), and what did not apply. */
  async build(projectId?: string, at: BuildAt = {}): Promise<Built> {
    const { files } = this.#d;
    const managed = this.#managed();
    const server = layerOf(readCached(files.server, "customise.server", (j) => parseDoc(j, "server")), "server", files.server);
    const user = layerOf(
      readCached(files.settings, "customise.user", (j) => {
        const c = customiseKey(j, "settings.json");
        return c === undefined ? undefined : parseDoc(c, "customise");
      }),
      "user",
      files.settings,
    );
    const localRow = projectId === undefined ? undefined : this.#d.store.local(projectId);
    const local: LayerRead<CustomiseDoc> =
      localRow === undefined ? { key: "absent" } : "invalid" in localRow ? { key: localRow.text, problem: { layer: "local", reason: "unreadable", message: `local: ${localRow.invalid}` } } : { key: localRow.text, value: localRow.doc };
    const rows = [...this.#d.rows()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    const personal = await Promise.all(PERSON_LAYERS.map((l) => this.#d.packs.read(l)));
    // No captured folder: no project read at all (its prompts and its file), never a lookup.
    const folder = projectId === undefined ? undefined : at.dir;
    const prompts = this.#d.prompts?.(folder === undefined ? undefined : projectId, folder);
    const project = projectId === undefined || folder === undefined ? undefined : this.#d.project?.(projectId, folder);

    const key = JSON.stringify([
      managed.key,
      server.key,
      user.key,
      local.key,
      rows.map((r) => [r.id, r.version, r.dir, r.kind, r.enabled, r.state, r.source]),
      personal.map(packKey),
      prompts ?? null,
      project?.key ?? null,
      at.dir ?? null,
    ]);
    const slot = projectId ?? "";
    const hit = this.#built.get(slot);
    // Not kept, and never reused: a snapshot holding a developer plugin (its files are read live)
    // or a person's pack read that is not settled (racy, changed while read, a transient failure).
    const unsettled = rows.some((r) => whatItIs.oneRun(r)) || personal.some((r) => "unsettled" in r && r.unsettled === true);
    if (hit?.key === key && !unsettled) return hit.built;

    const problems: LayerProblem[] = [];
    let failed = false;
    // What the packs are served under (`servedFacts`): the file as read, nothing from an unreadable one.
    const managedNow: ManagedDoc = managed.problem !== undefined ? { unreadable: true } : (managed.value ?? {});
    for (const l of [managed, server, user, local]) if (l.problem !== undefined) problems.push(l.problem);
    const packs: SnapshotPack[] = [];
    for (const r of rows.filter((x) => x.enabled && x.state !== "revoked")) {
      const home = installedBy.byApp(r) ? "bundled" : "plugin";
      const facts = await this.#factsOf(r, home, problems);
      // A pack that did not read now may read at the next build, with its row unchanged.
      if (facts === undefined) failed = true;
      if (facts !== undefined) packs.push(servedFacts({ id: r.id, home, ...(shortName.flag(r) ? { shortName: true as const } : {}), ...facts }, managedNow));
    }
    // The kinds of a plugin switched off or revoked, while `managed` forbids a kind: its terms list them.
    const offKinds: Record<string, ReadonlyArray<string>> = {};
    if ((managedNow.forbid?.kinds?.length ?? 0) > 0 && managedNow.unreadable !== true) {
      for (const r of rows.filter((x) => !x.enabled || x.state === "revoked")) {
        const facts = await this.#factsOf(r, installedBy.byApp(r) ? "bundled" : "plugin", []);
        // Not read now: this snapshot is not kept, so the next build reads it again (as a pack above).
        if (facts === undefined) failed = true;
        if (facts?.kinds !== undefined) offKinds[r.id] = facts.kinds;
      }
    }
    personal.forEach((read, i) => {
      if ("problem" in read) problems.push(read.problem);
      else if ("pack" in read) packs.push(servedFacts({ id: read.pack.id, home: PERSON_LAYERS[i]!, person: true, ...read.pack.facts }, managedNow));
    });

    const managedDoc: ManagedDoc = managed.problem !== undefined ? { forbid: { plugins: rows.filter((r) => !installedBy.byApp(r)).map((r) => r.id) }, unreadable: true } : (managed.value ?? {});
    const docs = { server: server.problem === undefined ? (server.value ?? EMPTY) : EMPTY, user: user.problem === undefined ? (user.value ?? EMPTY) : EMPTY, local: local.problem === undefined ? local.value : undefined };
    const snapshot: Snapshot = {
      kernel: this.#kernel,
      packs,
      server: docs.server,
      user: docs.user,
      ...(docs.local === undefined ? {} : { local: docs.local }),
      ...(projectId === undefined ? {} : { project: { trusted: project?.trusted(packs) ?? null, ...(prompts === undefined ? {} : { prompts: [...prompts.project] }) } }),
      managed: managedDoc,
      ...(prompts === undefined ? {} : { savedPrompts: [...prompts.settings] }),
      kernelNames: { captionStyle: KERNEL_CAPTION_PRESETS, ...(prompts === undefined || prompts.bundle.length === 0 ? {} : { prompt: [...prompts.bundle] }) },
      activeProfiles: activeProfiles(docs, managedDoc),
      ...(Object.keys(offKinds).length === 0 ? {} : { offKinds }),
    };
    const built: Built = { snapshot, problems };
    if (this.#built.size >= SNAPSHOTS_MAX) this.#built.clear();
    if (unsettled || failed) this.#built.delete(slot);
    else this.#built.set(slot, { key, built });
    return built;
  }

  /**
   * The settings every installed plugin declares, a switched-off or revoked one's too (`customise.set`,
   * Task 10 review: a person edits or removes the keys of a plugin still installed whatever its
   * switch); one whose facts do not read declares none. The snapshot's packs are only the enabled.
   */
  async declared(): Promise<ReadonlyArray<Pick<SnapshotPack, "id" | "settings">>> {
    const out: Array<Pick<SnapshotPack, "id" | "settings">> = [];
    for (const r of this.#d.rows()) {
      const facts = await this.#factsOf(r, installedBy.byApp(r) ? "bundled" : "plugin", []);
      if (facts !== undefined) out.push({ id: r.id, settings: facts.settings });
    }
    return out;
  }

  /**
   * An installed pack's facts, kept by its store folder (a developer plugin's folder is read live,
   * never kept); one that does not read is left out and listed.
   */
  async #factsOf(r: PackRow, home: CustomiseLayer, problems: LayerProblem[]): Promise<PackFacts | undefined> {
    const keep = !whatItIs.oneRun(r);
    const kept = keep ? this.#facts.get(r.dir) : undefined;
    if (kept !== undefined) return kept;
    try {
      const facts = await this.#d.factsOfRow(r);
      if (this.#facts.size >= SNAPSHOTS_MAX) this.#facts.clear();
      if (keep) this.#facts.set(r.dir, facts);
      return facts;
    } catch (e) {
      const err = e as { code?: unknown; message?: unknown };
      problems.push({ layer: home, reason: "packInvalid", code: typeof err.code === "string" ? err.code : "PLUGIN_MANIFEST_INVALID", message: `${r.id}: ${String(err.message ?? e)}` });
      return undefined;
    }
  }
}

/**
 * The profiles switched on: what `managed` locks `profiles.active` to, else the strongest person
 * layer's list, in its order (a layer's list replaces a weaker one's, as any value), so the
 * resolvers apply exactly the value they report. Pins are Task 13's: until then every entry
 * applies (`current`) and carries no hash.
 */
function activeProfiles(docs: { readonly server: CustomiseDoc; readonly user: CustomiseDoc; readonly local: CustomiseDoc | undefined }, managed: ManagedDoc): ActiveProfile[] {
  const locked = lockedProfiles(managed);
  if (locked !== undefined) return locked.map((id) => ({ id, layer: "managed", sha256: "", current: true }));
  // `user` and `local` only (fc §4.7): a `server` file's list switches nothing on (the resolver lists it `notInScope`).
  const layers: ReadonlyArray<readonly [CustomiseLayer, CustomiseDoc | undefined]> = [
    ["local", docs.local],
    ["user", docs.user],
  ];
  // The strongest layer whose list the resolver admits, as it reports `profiles.active`.
  const strongest = layers.find(([, d]) => d?.profiles !== undefined && activeListOk(d.profiles.active));
  if (strongest === undefined) return [];
  const [layer, doc] = strongest;
  return (doc?.profiles?.active ?? []).map((id) => ({ id, layer, sha256: "", current: true }));
}
