// Types of `registry.js`: the plugin store and registries class, and the offline manifest check.

/**
 * A server's plugin store (`<serverData>/plugins`): install plans, commits, removals and the
 * staging sweep. Every call runs on the registry's worker thread, one at a time. Values are
 * JSON strings of the generated `@finisher/core-types` types. Nothing a package ships runs.
 */
export declare class Registry {
  private constructor();
  static open(serverData: string): Registry;
  /**
   * Makes a plan from `{ id, source: { kind: "registry", registry, version? }, update?,
   * allowDowngrade?, installed?: InstalledPlugin, knownIds? }` JSON; resolves to the
   * `InstallPlan` JSON. A registry source is resolved in the registry's trusted metadata and
   * fetched with its signed length and SHA-256 checked (`REGISTRY_NOT_FOUND`,
   * `PLUGIN_NOT_FOUND`, `TUF_TARGET_MISMATCH`); `{ kind: "bundled", root }` plans the
   * compiled-in plugin `id` from `<root>/<name>` (the app's resources) against the hash built
   * into this binary (`PLUGIN_BUNDLED_MISMATCH`, `PLUGIN_NOT_FOUND`) and installs only the
   * compiled-in version; test builds also take `{ kind: "package",
   * archive, registryId, staleDays?, yanked? }` and `testAgentFacing`.
   */
  plan(reqJson: string): Promise<string>;
  /**
   * Installs the plan with its digest (`Accept` JSON: `{ copyleft?, thirdPartyCode? }`;
   * `checksJson`: `{ installedDirs? }`, the installed plugins' package directories, whose font
   * catalog ids must still be free); resolves to the `InstalledPlugin` JSON or rejects with
   * `PLAN_EXPIRED`, `PLAN_MISMATCH` (`reason: installed` when an id was taken since),
   * `COPYLEFT_NOT_ACCEPTED` or `THIRD_PARTY_CODE_NOT_ACCEPTED`.
   */
  commit(planId: string, digest: string, acceptJson?: string, checksJson?: string): Promise<string>;
  /** The staged `InstallPlan` JSON; rejects with `PLAN_EXPIRED` once it is gone. */
  stagedPlan(planId: string): Promise<string>;
  /** Deletes a plan and its staged files; resolves to whether there was one. */
  discardPlan(planId: string): Promise<boolean>;
  /**
   * The installed versions (`[{ id, version }]` JSON) a `disable` advisory of registry `id`
   * applies to: `[{ id, version, advisory }]` JSON.
   */
  revocations(id: string, installedJson: string): Promise<string>;
  /**
   * Deletes the one store folder `dir` (as `control.db` records it) when it is a folder of `id`
   * `version` holding the tree `treeHash` (the raw full tree hash), and nothing else: another
   * folder of the same tree or another tree of the version stays (8H Task 8). The plugin's data
   * goes too with `purgeData`. Rejects with `PLUGIN_NOT_INSTALLED` when `dir` is no such folder
   * and `purgeData` is false; with `purgeData` it resolves, the data deleted, even when the
   * folder is gone. A `version` that does not parse (empty, as `installedDirs` lists a folder
   * whose version it could not read) removes only a full-hash-named folder, whose name carries
   * `treeHash`; with `dir` empty too, `purgeData` purges the data alone.
   */
  removeTree(id: string, version: string, treeHash: string, dir: string, purgeData: boolean): Promise<void>;
  /** Deletes expired and broken plans; resolves to how many. */
  sweep(): Promise<number>;
  /**
   * Every version directory in the store, readable or not: `[{ id, version, treeHash, dir }]`
   * JSON, with `dir` as `control.db` records it (`store/@<publisher>/<name>/<version>-<treeHash>`,
   * or `-<hash12>` for a tree installed before 8H) and `treeHash` the tree's full hash (`null`
   * when an old-style directory's files cannot be read).
   */
  installedDirs(): Promise<string>;
  /**
   * Whether plugin `id` has data a purge would delete (a removal that failed half way left it);
   * rejects with `IO_ERROR` when that cannot be told (a folder on the way cannot be searched).
   */
  pluginDataExists(id: string): Promise<boolean>;
  /**
   * The contributions of the installed content pack in `dir` (as `control.db` records it):
   * `{ id, version, fontCatalogs: [text], captionStyles: [{ name, title?, style }] }` JSON,
   * every file validated again as at install (`PLUGIN_MANIFEST_INVALID {reason:
   * contentInvalid}` when one no longer is).
   */
  packContent(dir: string): Promise<string>;
  /**
   * One caption style of the installed content pack in `dir`: `{ id, version, available:
   * [name], found?: { name, title?, style } }` JSON. Only that style's file is read and
   * validated (`plugin.content.get` serves one style, not the pack).
   */
  packStyle(dir: string, name: string): Promise<string>;
  /**
   * The format templates of the installed content pack in `dir` (6E Task 2b): `{ id, version,
   * templates: [FormatTemplate] }` JSON, every file parsed by the host's template parser again
   * (`PLUGIN_MANIFEST_INVALID {reason: contentInvalid, file}` when one no longer parses).
   */
  packTemplates(dir: string): Promise<string>;
  /**
   * The format template `name` (the file's own `name`) of the installed content pack in `dir`:
   * `{ id, version, available: [name], found?: FormatTemplate }` JSON.
   */
  packTemplate(dir: string, name: string): Promise<string>;
  /**
   * The theme and layout for a `UiSelectionRequest` JSON (8K Task 4): the `ui.theme` and
   * `ui.layout` values 8I's value resolver answered, resolved against the `ui.themes` and
   * `ui.layouts` of the content packs in `packs` (store folders); resolves to the `UiSelection`
   * JSON, each half naming the contribution it selected or why it fell back.
   */
  uiSelection(requestJson: string): Promise<string>;
  /**
   * Parses `@<publisher>/<pack>:<name>` with `fin_plugin_api::content_ref` (the parser `fin`
   * uses): `{ id, name }` JSON; throws `INVALID_OP {reason, ref}` (`refShape` for a bare name,
   * which always means first-party content; `refName`; or the id's reason).
   */
  static parseContentRef(text: string): string;
  /**
   * A caption style file's bytes (a person's own pack's, 8I Task 7) as an installed pack's style
   * is served: parsed and validated by fin-core, the `CaptionStyle` JSON without `id`; throws
   * `PLUGIN_MANIFEST_INVALID {reason: contentInvalid}` when it does not parse.
   */
  static canonicalStyle(bytes: Uint8Array): string;
  /** A format template file's bytes as an installed pack's template is served: the `FormatTemplate` JSON; throws as `canonicalStyle`. */
  static canonicalTemplate(bytes: Uint8Array): string;
  /**
   * The bundled plugins compiled into this binary: `[{ id, version, treeHash?, restHash? }]`
   * JSON (a native package has `restHash`, its platform-free hash, and `treeHash` only when the
   * build covered its executables; 8C Decision 18).
   */
  bundledList(): string;
  /**
   * What `newJson` asks for beyond `oldJson` (each a JSON list of permissions): fin-plugin-api's
   * `PermissionDiff` JSON. For a bundled rebuild of the installed version, whose plan diffs
   * against nothing (#877).
   */
  permissionDiff(oldJson: string, newJson: string): string;
  /**
   * The digest a registry signs for a version's permissions (`permissionsDigest` of a
   * `VersionInfo`), of `permsJson`, a JSON list of permissions: a refresh compares an update's
   * digest with the installed grants' (#877).
   */
  permissionsDigest(permsJson: string): string;
  /** `verified` when the compiled-in hashes cover the bundled executables, else `unverified` (a dev or test build). */
  bundledExecutables(): "verified" | "unverified";
  /**
   * Re-hashes each bundled plugin's tree under `root` and compares it with the compiled-in
   * hashes: `[{ id, version, treeHash, ok, code?, reason?, omitted? }]` JSON (`code` is
   * `PLUGIN_BUNDLED_MISMATCH`; `reason` is `missing`, `unreadable`, `treeHash` or
   * `executable`; `omitted`: an unverified build's native package with no executable for this
   * platform, left out).
   */
  bundledVerify(root: string): Promise<string>;
  /** Test builds only: replaces the compiled-in list for this `Registry`; `null` restores it. */
  setBundledForTest(listJson: string | null): void;
  /**
   * Every added registry's `RegistryStatus` as a `RegistryList` JSON (`{ registries,
   * problems }`): a registry that cannot be opened is a problem and hides no other.
   */
  registryList(): Promise<string>;
  /** One registry's `RegistryStatus` JSON; rejects with `REGISTRY_NOT_FOUND`. */
  registryStatus(id: string): Promise<string>;
  /**
   * Adds the local-folder registry `{ id, path }` (JSON) trusted through `rootJson`:
   * `{ kind: "file", path }` (a root file of the folder) or `{ kind: "sha256", sha256 }`.
   * Resolves to its `RegistryStatus` JSON; rejects with `REGISTRY_INVALID`,
   * `REGISTRY_EXISTS` or `REGISTRY_UNTRUSTED` (the root is none of the folder's; nothing is
   * written). Nothing is fetched: refresh next.
   */
  registryAdd(cfgJson: string, rootJson: string): Promise<string>;
  /** Deletes the registry's config; its trusted metadata stays (Decision 14). */
  registryRemove(id: string): Promise<void>;
  /** Deletes the trusted metadata of a root no registry uses. */
  registryForget(rootSha256: string): Promise<void>;
  /**
   * Refreshes the registry from its folder; resolves to `{ status, report }` JSON
   * (`RegistryStatus`, `RefreshReport`) or rejects with `TUF_*`, `CLOCK_SUSPECT`,
   * `REGISTRY_INVALID`. Journals `registry.refresh` with `byHuman`.
   */
  registryRefresh(id: string, byHuman: boolean): Promise<string>;
  /**
   * Plugins the registries list: `{ text?, kind?, registry? }` JSON; resolves to a `Listing`
   * array JSON.
   */
  search(queryJson: string): Promise<string>;
  /** What each registry signs about plugin `id`: a `PluginInfo` array JSON (empty when none). */
  info(id: string): Promise<string>;
}

/**
 * Validates the unpacked plugin in `dir` offline (`source`: `registry`, the default,
 * `bundled`, `dev` or `local`, a person's own pack; optional `serverData` to include installed
 * packs' font catalogs, matching `Registry.plan`); resolves to the `ValidationReport` JSON (no
 * manifest file: a report `{reason: missing}`). Rejects with `IO_ERROR` when the manifest is there
 * but cannot be read, so a transient error is never reported as a missing manifest. The package
 * is read through no link below `dir`: a linked manifest is `{reason: link}`, and a file the
 * manifest names that is reached through a link is `fileMissing` with `details.link`, the linked
 * part (build or copy it into the package); a link the manifest never names is left alone.
 */
export declare function validateManifest(
  dir: string,
  source?: "registry" | "bundled" | "dev" | "local",
  serverData?: string,
): Promise<string>;
