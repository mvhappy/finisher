/**
 * Where a plugin came from, asked in one place (fc §2.3, §2.4 gate 3).
 *
 * A plugin's source (`bundled | registry | dev`) may change how much the host trusts it and
 * nothing else; the closed table of fc §2.3 lists every difference. Host code outside this
 * module never reads a plugin row's `source`, its derived `bundled` flag or a publisher scope:
 * it calls the export named for the §2.3 row the question belongs to (`check-private-door.mjs`
 * refuses anything else). A question that fits no row is a design change that amends §2.3 first
 * (Decision P2).
 */
import type { Asker } from "./registries.ts";

/** Anything that carries a plugin's source: an installed row, a plan row, a placed install. */
interface Sourced {
  readonly source: string;
}

/** Where a plugin came from, as a person is shown it. */
export type Described = { readonly registry: string } | { readonly source: string };

const described = (source: string, registryId: string | null | undefined): Described => (source === "registry" && registryId != null ? { registry: registryId } : { source });

/** fc §2.3 "What it is": shipped in the app, installed from a registry, or one folder for one run. */
export const whatItIs = {
  /** The source a developer plugin's row is written with. */
  dev: "dev" as const,
  /** The tree hash a developer plugin's row is written with: its files are read live, never hashed. */
  devTreeHash: "dev",
  /** Whether the plugin's files sit in the plugin store (a developer plugin's stay in its own folder). */
  hasStoreFolder: (r: Sourced): boolean => r.source !== "dev",
  /** Whether the row lives for one server run only, run from its own folder (`--plugin-dir`). */
  oneRun: (r: Sourced): boolean => r.source === "dev",
  /** For display: the registry an installed row came from, or its source's name. */
  ofRow: (r: Sourced & { readonly registryId?: string | undefined }): Described => described(r.source, r.registryId),
  /** For display: the registry a plan installs from, or its source's name. */
  ofPlan: (p: { readonly source: { readonly kind: string; readonly registryId?: string | null | undefined } }): Described => described(p.source.kind, p.source.registryId),
  /**
   * The source class the native validator decides on (fc §2.3 "Publisher scopes" and "Licence
   * refusals" are decided in Rust, `fin-plugin-api::provenance`); passed through, never compared.
   */
  validateClass: <S extends string>(r: { readonly source: S }): S => r.source,
  /** The source class a person's own packs (`@local/user`, `@local/server`) validate as: content only. */
  personClass: "local" as const,
} as const;

/** fc §2.3 "Verified by": compiled-in tree hashes, TUF under a pinned root, or nothing. */
export const verifiedBy = {
  /** Whether the row is checked against the hashes compiled into this build. */
  compiledHash: (r: Sourced): boolean => r.source === "bundled",
  /** Whether the row was verified under a registry's pinned root. */
  registryRoot: (r: Sourced): boolean => r.source === "registry",
  /** The bundled plugins' integrity checks a `plugin.list` result carries (none from an older server). */
  shippedChecks: <T>(list: { readonly bundled?: { readonly plugins: ReadonlyArray<T> } | undefined }): ReadonlyArray<T> => list.bundled?.plugins ?? [],
} as const;

/** Who installs the plugins that come with Finisher (`system:bundled`, audited `auto: true`). */
const APP: Asker = { kind: "system", id: "bundled", human: false, present: false };

/** A plugin's installed version, and whether the app restores its files at start (`storeMissing` fixes). */
export interface InstallFacts {
  readonly version: string;
  readonly bundled: boolean;
}

/** fc §2.3 "Installed and updated by": the app without a plan, a person's plan, or the console. */
export const installedBy = {
  /** The asker the app installs and updates its own plugins as. */
  app: APP,
  /** Whether `by` is the app installing its own plugin. */
  isApp: (by: Asker): boolean => by === APP,
  /** Whether the app installs and updates the row (its owner's switch is all a person changes). */
  byApp: (r: Sourced): boolean => r.source === "bundled",
  /** Whether the row is updated from a registry (only registry content updates by itself). */
  byRegistry: (r: Sourced): boolean => r.source === "registry",
  /** The plan source the app installs one of its plugins from. */
  appPlanSource: (root: string): { readonly kind: "bundled"; readonly root: string } => ({ kind: "bundled", root }),
  /** The plan row fields of an install the app makes. */
  appPlanRow: { source: "bundled", byKind: APP.kind, byId: APP.id, human: false } as const,
  /** What a fix for missing plugin files needs to know of `r`. */
  facts: (r: Sourced & { readonly version: string }): InstallFacts => ({ version: r.version, bundled: r.source === "bundled" }),
  /** Whether the app restores the plugin's files at start (so a restart is the fix). */
  restoredAtStart: (f: InstallFacts | undefined): boolean => f?.bundled === true,
  /** Whether the app installs an analyzer row's plugin, so its default library stages are the system's (`library/stage-enablers.ts`). */
  appAnalyzer: (p: AnalyzerPlugin): boolean => p.bundled,
} as const;

/** fc §2.3 "Removable": a bundled plugin can only be disabled; a developer one is gone at server stop. */
export const removable = {
  /** Whether a person may only disable the row, never remove it. */
  disableOnly: (r: Sourced): boolean => r.source === "bundled",
  /** Whether the row is dropped when the server stops. */
  goneAtStop: (r: Sourced): boolean => r.source === "dev",
} as const;

/**
 * The person's own scope (fin-plugin-api `LOCAL_PUBLISHER`): its two packs are named by the layer
 * each sits at, `@local/<layer>` (`LOCAL_SERVER_PACK`, `LOCAL_USER_PACK`; fc §4.2, 8I Decided here
 * 1), so their ids are derived here, never written out as pack ids in host code.
 */
const LOCAL_PUBLISHER = "local";
type PersonLayer = "server" | "user";

/** The publisher scope developer mode loads (`--plugin-dir`). */
const DEV_SCOPE = "@dev/";

/** fc §2.3 "Publisher scopes": reserved scopes for bundled plugins, `@dev` for developer mode. */
export const publisherScopes = {
  /** Whether `id` is in the scope developer mode loads. */
  devId: (id: string): boolean => id.startsWith(DEV_SCOPE),
  /** Whether an installed row holds a bundled plugin's id from another source. */
  heldElsewhere: (r: Sourced): boolean => r.source !== "bundled",
  /** The id of the person's own pack at `layer`: the only ids the `local` source class admits. */
  personPack: (layer: PersonLayer): string => `@${LOCAL_PUBLISHER}/${layer}`,
} as const;

/** fc §2.3 "Named in diagnostics": bundled plugins by name, every other one by a keyed hash. */
export const diagnostics = {
  /** Whether `r` (an installed row, if any) is named in the clear. */
  inClear: (r: Sourced | undefined): boolean => r?.source === "bundled",
  /** Whether the log names `id` in the clear, by the deps' own answer (`makePluginLog`). */
  logsInClear: (d: { readonly bundled?: (id: string) => boolean }, id: string): boolean => d.bundled?.(id) === true,
} as const;

/** fc §2.3 "Visible to `agent` and `mcp` principals": every source but developer plugins. */
export const agentVisible = {
  /** Whether agents may see or reach the row at all. */
  toAgents: (r: Sourced): boolean => r.source !== "dev",
} as const;

/** fc §2.3 "Default agent rule for plugins that can send data out" (§6.3, §14.0 answer 10). */
export const egressDefault = {
  /** Whether "agents may call this plugin unasked" may be offered for the row at all (never for a developer plugin). */
  offered: (r: Sourced): boolean => r.source !== "dev",
  /** Whether the tick is pre-set for an analyzer row's plugin (a bundled one: its origins ship and are reviewed with the app), so agents may turn on its library stages. */
  preset: (p: AnalyzerPlugin): boolean => p.bundled,
} as const;

/** An analyzer row's plugin, as the analysis rows carry it. */
interface AnalyzerPlugin {
  readonly bundled: boolean;
}

/** fc §2.3 "A short name without an alias" (§4.4): a bare name reaches a bundled plugin's only. */
export const shortName = {
  /** The flag an analyzer row's plugin carries, computed once from its installed row. */
  flag: (r: Sourced): boolean => r.source === "bundled",
  /** Whether a bare contribution name may resolve to this plugin's analyzer. */
  reaches: (p: AnalyzerPlugin): boolean => p.bundled,
} as const;

/** fc §2.3 "Fallback when a capability has several providers and no default is set" (§4.5). */
export const fallback = {
  /** Whether this plugin's analyzer is the one picked when nothing names one. */
  provides: (p: AnalyzerPlugin): boolean => p.bundled,
} as const;
