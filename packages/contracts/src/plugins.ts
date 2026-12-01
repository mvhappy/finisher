// Plugins and registries over RPC (sub-project 8A Task 9a; spec §3.7, §5). The reads and the
// registry administration; plans, installs and the lifecycle are `plugin-lifecycle.ts` (9b).
//
// What the Rust side computes (registry status, listings, package info, refresh reports) is a
// generated type of `@finisher/core-types`; the schemas below are the payloads and the rows
// `control.db` owns (installed plugins).
import type { Listing, PluginInfo, RefreshReport, RegistryList, RegistryStatus } from "@finisher/core-types";
import { Schema } from "effect";
import { ChallengeField } from "./auth.ts";
import * as G from "./generated/schemas.ts";
import { kept } from "./kept.ts";
import type { RefreshApplied } from "./plugin-lifecycle.ts";

export type { Listing, PluginInfo, RefreshReport, RegistryList, RegistryStatus } from "@finisher/core-types";

/** `[a-z0-9][a-z0-9-]{0,63}` (8A Decision 14's registry ids). */
export const RegistryIdSchema = Schema.String.check(Schema.isPattern(/^[a-z0-9][a-z0-9-]{0,63}$/));
const Sha256Schema = Schema.String.check(Schema.isPattern(/^[0-9a-fA-F]{64}$/));

export const RegistryIdPayload = Schema.Struct({ id: RegistryIdSchema });
/** `registry.remove` (owner): the console's challenge code rides along (5A Decision 30). */
export const RegistryRemovePayload = Schema.Struct({ id: RegistryIdSchema, challenge: ChallengeField });

/**
 * `registry.add`: the folder (`path`, absolute) and the root it is trusted through (Decision
 * 16): a root file of the folder (`file`, absolute path) or its SHA-256 (`sha256`: typed, or
 * shown by the console and typed back). Without one of them no registry is added.
 */
export const RegistryAddPayload = Schema.Struct({
  cfg: Schema.Struct({ id: RegistryIdSchema, path: Schema.String }),
  root: Schema.Union([
    Schema.Struct({ kind: Schema.Literal("file"), path: Schema.String }),
    Schema.Struct({ kind: Schema.Literal("sha256"), sha256: Sha256Schema }),
  ]),
  /** The console's challenge code (5A Decision 30). */
  challenge: ChallengeField,
});
export type RegistryAddRequest = typeof RegistryAddPayload.Type;

export const RegistryForgetPayload = Schema.Struct({ rootSha256: Sha256Schema, challenge: ChallengeField });

/** A permission as fin-plugin-api writes it (`{perm, ...}`), kept whole. */
const PermissionJsonSchema = Schema.Record(Schema.String, Schema.Unknown);
/**
 * What a version asks for beyond the installed one (fin-registry's `PermissionDiff` without
 * `removed`): permissions it adds, permissions it widens (the installed
 * version's grant, `granted`, and what the update asks for, `asked`: not `from`/`to`, which are
 * strings in every other output), and whether the risk rises.
 */
const AsksMoreFields = {
  added: Schema.Array(PermissionJsonSchema),
  widened: Schema.Array(Schema.Struct({ granted: PermissionJsonSchema, asked: PermissionJsonSchema })),
  riskUp: Schema.Boolean,
};
/**
 * An update a person's refresh found and did not install because it asks for more (owner
 * decision 2026-11-30, Gitea #877): the version, the registry, the diff, and when it was found
 * (ms). The installed version keeps running; only a person's plan and approval installs it.
 */
export const PendingUpdateSchema = Schema.Struct({ version: Schema.String, registryId: Schema.String, ...AsksMoreFields, foundAt: Schema.Number });
export type PendingUpdate = typeof PendingUpdateSchema.Type;
/** One pending update in a refresh's answer: the plugin and the installed version it would replace. */
export const PendingFoundSchema = Schema.Struct({ id: Schema.String, from: Schema.String, ...PendingUpdateSchema.fields });
export type PendingFound = typeof PendingFoundSchema.Type;
/**
 * A bundled plugin the app update replaced with a version that asks for more (owner decision
 * 2026-11-30 on Gitea #877, option (a)): installed, the app update being the acceptance; this is the
 * person's notice, in the status of the start that installed it only.
 */
export const BundledAsksMoreSchema = Schema.Struct({ from: Schema.String, ...AsksMoreFields });
export type BundledAsksMore = typeof BundledAsksMoreSchema.Type;

/** `registry.refresh`: one registry, or every added one without `id`. */
export const RegistryRefreshPayload = Schema.Struct({ id: Schema.optional(RegistryIdSchema) });

/**
 * `RegistryStatus` of fin-registry (the generated type) plus what `control.db` knows of it. The
 * folder's `path` is shown to people only (`console`, `local`): an `agent` or `mcp` principal
 * holding `plugin.read` never learns where a registry lives.
 */
/**
 * A registry: fin-registry's `RegistryStatus` (its `path` shown to people only) and what
 * `control.db` knows of it: who added it and when, and its last refresh.
 */
export const RegistryEntrySchema = Schema.Struct({
  ...G.RegistryStatusSchema.fields,
  path: Schema.optionalKey(G.RegistryStatusSchema.fields.path),
  addedBy: Schema.String,
  addedAt: Schema.Number,
  lastRefresh: Schema.optionalKey(Schema.Struct({ endedAt: Schema.Number, by: Schema.String, byHuman: Schema.Boolean, ok: Schema.Boolean, code: Schema.optionalKey(Schema.String) })),
});
export const RegistryStatusSuccess = kept(RegistryEntrySchema);
export const RegistryListSuccess = kept(Schema.Struct({ registries: Schema.Array(RegistryEntrySchema), problems: G.RegistryListSchema.fields.problems }));
/** `registry.refresh`: each registry's refresh, tagged by `kind` (#571 item 31), and what they changed. */
export const RegistryRefreshSuccess = kept(
  Schema.Struct({
    byHuman: Schema.Boolean,
    results: Schema.Array(
      Schema.Union([
        Schema.Struct({ id: Schema.String, kind: Schema.Literal("refreshed"), registryView: RegistryEntrySchema, report: G.RefreshReportSchema }),
        Schema.Struct({
          id: Schema.String,
          kind: Schema.Literal("failed"),
          error: Schema.Struct({ code: Schema.String, message: Schema.String, details: Schema.optionalKey(Schema.Record(Schema.String, Schema.Unknown)), fix: Schema.optionalKey(Schema.String) }),
        }),
      ]),
    ),
    applied: Schema.Struct({
      revocations: Schema.Array(Schema.Struct({ id: Schema.String, version: Schema.String, advisory: Schema.String })),
      updates: Schema.Array(Schema.Struct({ id: Schema.String, from: Schema.String, to: Schema.String })),
      pending: Schema.Array(PendingFoundSchema),
    }),
  }),
);

export type RegistryEntry = Omit<RegistryStatus, "path"> & {
  readonly path?: string;
  readonly addedBy: string;
  readonly addedAt: number;
  /** The last refresh this server made of it, whoever asked. */
  readonly lastRefresh?: {
    readonly endedAt: number;
    readonly by: string;
    readonly byHuman: boolean;
    readonly ok: boolean;
    readonly code?: string;
  };
};
export interface RegistryListResult {
  readonly registries: ReadonlyArray<RegistryEntry>;
  readonly problems: RegistryList["problems"];
}

/** One registry's refresh, tagged by `kind` (#571 item 31): the registry now and what the
 * refresh found, or why it failed. */
export type RefreshResult =
  | { readonly id: string; readonly kind: "refreshed"; readonly registryView: RegistryEntry; readonly report: RefreshReport }
  | { readonly id: string; readonly kind: "failed"; readonly error: { readonly code: string; readonly message: string; readonly details?: { readonly [k: string]: unknown }; readonly fix?: string } };
export interface RegistryRefreshResult {
  /** A person asked: only then may anything install from what was found (Task 9b). */
  readonly byHuman: boolean;
  readonly results: ReadonlyArray<RefreshResult>;
  /** What the refreshes changed in the installed plugins. */
  readonly applied: RefreshApplied;
}

export const PluginSourceSchema = Schema.Literals(["bundled", "registry", "dev"]);
export const PluginStateSchema = Schema.Literals(["active", "disabled", "revoked", "crashLoop"]);
export const PluginKindSchema = Schema.Literals(["content", "code"]);
/**
 * Who disabled an installed plugin (8I Task 9, first-class spec §4.6 part 3): a person (their
 * disable, or a code plugin never enabled), a signed advisory's revocation (`advisory`: its
 * blocking hooks keep failing closed until a person disables it or reinstalls), or the start, for
 * a plugin without guards whose store folder is gone (`storeMissing`).
 */
export const PluginDisabledBySchema = Schema.Literals(["person", "advisory", "storeMissing"]);

/** A crash loop in one project (`projectId`) or one library (`libraryId`), not the server's (8J Task 1). */
export const CrashLoopProblemSchema = Schema.Struct({
  code: Schema.Literal("PLUGIN_CRASH_LOOP"),
  projectId: Schema.optional(Schema.String),
  libraryId: Schema.optional(Schema.String),
  startedAt: Schema.Number,
});
export type CrashLoopProblem = typeof CrashLoopProblemSchema.Type;

/** An installed plugin (a `plugins` row; spec §5.1). */
export const InstalledRowSchema = Schema.Struct({
  id: Schema.String,
  version: Schema.String,
  source: PluginSourceSchema,
  registryId: Schema.optional(Schema.String),
  kind: PluginKindSchema,
  enabled: Schema.Boolean,
  state: PluginStateSchema,
  autoUpdate: Schema.Boolean,
  installedBy: Schema.String,
  installedAt: Schema.Number,
  /** Whole days its registry's metadata is past its expiry; absent while fresh or for other sources. */
  registryStaleDays: Schema.optional(Schema.Number),
  /** Why a code plugin does not run (sp8b Task 5): an error code such as `PLUGIN_CRASH_LOOP`. */
  problem: Schema.optional(Schema.String),
  /** Code plugins in `plugin.list`: whether its processes start under 7C's `plugin` profile (false until it is enforced). */
  confined: Schema.optional(Schema.Boolean),
  /**
   * "Agents may call this plugin unasked" (8J Task 2): `true` unasked, `false` ask; absent is not
   * unasked. The grants decide whether the question arises (`net` or `secrets`), not this field:
   * a row installed before the record existed has none yet.
   */
  agentsUnasked: Schema.optional(Schema.Boolean),
  /** Who disabled it (`PluginDisabledBySchema`); absent while it is enabled. */
  disabledBy: Schema.optional(PluginDisabledBySchema),
  /**
   * In `plugin.list` and `plugin.info`: the plugin's crash loops in one project or one library
   * (8J Task 1), `startedAt` when each began (ms); the server-wide one is `state: crashLoop`.
   */
  problems: Schema.optional(Schema.Array(CrashLoopProblemSchema)),
  /** In `plugin.list` and `plugin.info`: an update that waits for a person because it asks for more. */
  pendingUpdate: Schema.optional(PendingUpdateSchema),
});
export type InstalledRow = typeof InstalledRowSchema.Type;

export const PluginListPayload = Schema.Struct({});
export const PluginListSuccess = Schema.Struct({
  plugins: Schema.Array(InstalledRowSchema),
  /**
   * The plugins that come with the app (8A Task 10): whether their files match the hashes built
   * into it (`ok`; else `code: PLUGIN_BUNDLED_MISMATCH`), and how far that is trusted:
   * `hashesOnly` until sub-project 11 verifies the app's code signature (`signed`).
   */
  bundled: Schema.optional(
    Schema.Struct({
      integrity: Schema.Literals(["hashesOnly", "signed"]),
      plugins: Schema.Array(Schema.Struct({ id: Schema.String, version: Schema.String, ok: Schema.Boolean, code: Schema.optional(Schema.String), asksMore: Schema.optional(BundledAsksMoreSchema) })),
    }),
  ),
  /**
   * Installed rows whose package folder is missing from the store (`storeMissing`: disabled at
   * start, except an enabled plugin granted a blocking hook, which stays enabled and fails closed), and content packs whose files no longer validate (`contentInvalid`) or whose font
   * catalogs the server left out (`fontCatalogRejected`: an entry id taken, a file listed
   * twice; `code` says which), so their contributions are not in use.
   */
  problems: Schema.optional(
    Schema.Array(Schema.Struct({ id: Schema.String, version: Schema.String, reason: Schema.Literals(["storeMissing", "contentInvalid", "fontCatalogRejected"]), code: Schema.optional(Schema.String) })),
  ),
});

/** `plugin.search`: plugins the registries list; `registry` limits it to one. */
export const PluginSearchPayload = Schema.Struct({
  text: Schema.optional(Schema.String),
  kind: Schema.optional(PluginKindSchema),
  registry: Schema.optional(RegistryIdSchema),
});
export type PluginSearchRequest = typeof PluginSearchPayload.Type;
/** `plugin.search`: the registries' `Listing`s. */
export const PluginSearchSuccess = kept(Schema.Array(G.ListingSchema));
export type PluginSearchResult = ReadonlyArray<Listing>;

export const PluginInfoPayload = Schema.Struct({ id: Schema.String });
/** What each registry signs about the plugin, and the installed row, if any. */
export interface PluginInfoResult {
  readonly id: string;
  readonly installed?: InstalledRow;
  readonly registries: ReadonlyArray<PluginInfo>;
}
/** `plugin.info`: the installed row, if any, and what each registry lists of it (`PluginInfo`). */
export const PluginInfoSuccess = kept(Schema.Struct({ id: Schema.String, installed: Schema.optionalKey(InstalledRowSchema), registries: Schema.Array(G.PluginInfoSchema) }));

