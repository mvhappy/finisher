// The customisation resolver's input and output (8I Task 5; plugins-first-class §4.2, §4.3, §4.7,
// §4.8). A `Snapshot` is everything the value resolver reads, already loaded and parsed: the
// resolver itself is pure, so the readers (Task 7), the project file's trust (Task 8) and the
// pins (Task 13) build it and cache it by file metadata and a digest of the plugin rows.

import type { CustomiseLayer } from "@finisher/contracts/errors";
import type { AliasKind, CustomiseDoc, KernelKey, ProfileContribution, ProjectCustomise, SettingContribution } from "@finisher/core-types";

/** Local names of named definitions, by alias kind (`bold` for `@a/captions:bold`). */
export type DefinitionsByKind = Readonly<Partial<Record<AliasKind, ReadonlyArray<string>>>>;

export type { CustomiseLayer };

/** The layers a pack's defaults can sit at. */
export type PackHome = Extract<CustomiseLayer, "bundled" | "plugin" | "server" | "user">;

/**
 * A pack the resolver reads: its own `settings` (their defaults, scopes and agent flags) and its
 * profiles. Where it came from is the snapshot builder's question (`plugins/provenance.ts`); the
 * resolver reads only the answer, `home`.
 */
export interface SnapshotPack {
  /** The pack's plugin id, `@publisher/name`. */
  readonly id: string;
  /**
   * The layer its settings defaults sit at: `bundled` or `plugin` for an installed pack, `server`
   * or `user` for a person's own (`@local/server`, `@local/user`).
   */
  readonly home: PackHome;
  /** A person's own pack (its `home` is `server` or `user`): its profiles apply at `home`, a pack's at `plugin`. */
  readonly person?: true;
  /**
   * fc §2.3 "A short name without an alias" (`plugins/provenance.ts` `shortName.flag`): a bare
   * name reaches this pack's definitions (a bundled pack's), step 5 of §4.4.
   */
  readonly shortName?: true;
  /** Its named definitions, by kind (Task 6). */
  readonly definitions?: DefinitionsByKind;
  /** Their titles' message keys, by kind and local name. */
  readonly titles?: Readonly<Partial<Record<AliasKind, Readonly<Record<string, string>>>>>;
  readonly settings: ReadonlyArray<SettingContribution>;
  readonly profiles: ReadonlyArray<ProfileContribution>;
  /** The contribution kinds its manifest contributes (ContributionKind keys; Task 11c's `forbid.kinds`). */
  readonly kinds?: ReadonlyArray<string>;
}

/** A profile switched on in `profiles.active` (§4.7), in the person's order: later entries win. */
export interface ActiveProfile {
  /** The qualified profile id, `@publisher/name:<profile>`. */
  readonly id: string;
  /** Where the person switched it on (`user` or `local`). */
  readonly layer: CustomiseLayer;
  /** The content hash it was pinned with (Task 13). */
  readonly sha256: string;
  /** Whether the definition still matches its pin; one that does not stops applying (`PROFILE_CHANGED`). */
  readonly current: boolean;
}

/** The project layer: the project file when it is trusted (`null` while untrusted or changed, Task 8). */
export interface SnapshotProject {
  readonly trusted: ProjectCustomise | null;
  /**
   * The project's own saved prompts (`prompts/*.json`, agent §6.4), by name, when trusted under
   * their own record (`project_trust.promptsHash`), whatever the project file's trust.
   */
  readonly prompts?: ReadonlyArray<string>;
}

/**
 * `managed` (agent §7.2): a ceiling, not a layer; a key it holds is locked to its value. It may
 * also forbid plugins, contribution kinds and profiles (§4.2; enablement reads it, Task 11a).
 */
export interface ManagedDoc {
  /** Its `locks`: each key locked to its value. */
  readonly values?: Readonly<Record<string, unknown>>;
  readonly forbid?: {
    readonly plugins?: ReadonlyArray<string>;
    readonly kinds?: ReadonlyArray<string>;
    readonly profiles?: ReadonlyArray<string>;
  };
  /**
   * The file does not read: it locks nothing, and `forbid.plugins` lists every installed plugin
   * that did not come with the app until it is fixed (fail closed, as `managed` rules deny).
   */
  readonly unreadable?: true;
}

/**
 * Everything the value resolver reads. `folder` is in the order (owner answer 3) but reserved:
 * nothing reads it, and an entry for it is ignored.
 */
export interface Snapshot {
  /** The kernel key table (`KERNEL_KEYS` unless a test passes another). */
  readonly kernel: ReadonlyArray<KernelKey>;
  /** Every pack in reach: bundled and installed plugins, and the person's own two. */
  readonly packs: ReadonlyArray<SnapshotPack>;
  readonly server: CustomiseDoc;
  readonly user: CustomiseDoc;
  readonly folder?: CustomiseDoc;
  readonly project?: SnapshotProject;
  readonly local?: CustomiseDoc;
  readonly managed: ManagedDoc;
  /** The kernel's own named definitions (bare, reserved), by kind. */
  readonly kernelNames?: DefinitionsByKind;
  /** The person's saved prompts in `settings.json` (`agents.savedPrompts`), by name. */
  readonly savedPrompts?: ReadonlyArray<string>;
  readonly activeProfiles: ReadonlyArray<ActiveProfile>;
  /**
   * The contribution kinds of installed plugins `packs` leaves out (switched off on the server, or
   * revoked), by id: `managed`'s kind terms name them too (Task 11c review). Read only while
   * `managed` forbids a kind; one whose facts do not read has none.
   */
  readonly offKinds?: Readonly<Record<string, ReadonlyArray<string>>>;
}

/**
 * Who the answer is for: `person` sees everything; `agent` (any caller that is not a person
 * present, decided by the RPC through `principal-is.ts`) only agent-visible keys and layer names.
 */
export type Audience = "person" | "agent";

export interface ResolveAsk {
  /** The project asked about; the project layer applies only when it is named. */
  readonly projectId?: string;
  /** Only these keys (kernel keys, `defaults.provider.<capability>` keys or `@plugin:key`); all when absent. */
  readonly keys?: ReadonlyArray<string>;
  readonly audience: Audience;
}

/** A value a stronger layer overrode. */
export interface Overridden {
  readonly layer: CustomiseLayer;
  readonly value: unknown;
}

/** A resolved value with its provenance (§4.8). For a non-human caller only `value` and `layer`. */
export interface Resolved {
  readonly value: unknown;
  readonly layer: CustomiseLayer;
  /** The profile that set it, when one did. */
  readonly profile?: string;
  /** The plugin whose own `settings` key it is. */
  readonly plugin?: string;
  /** Set when `managed` fixes it. */
  readonly locked?: true;
  /** The values it overrides, strongest first. */
  readonly overrides?: ReadonlyArray<Overridden>;
}

/** Why an entry of a layer did not apply. */
export type IgnoredReason =
  | "unknownKey"
  | "notProjectSettable"
  | "notInScope"
  | "pluginKeyFromProfile"
  | "pathValue"
  | "invalidValue"
  /** `profiles.active` under a layer's `values`: it lives only in its `profiles` key (`managed` locks it under `locks`). */
  | "misplacedKey"
  | "profileUnknown"
  | "profileChanged"
  /** Its JSON is longer than an answer carries (`CUSTOMISE_VALUE_JSON_MAX`): `customise.get` leaves it out. */
  | "tooLarge";

export interface Ignored {
  readonly layer: CustomiseLayer;
  readonly key?: string;
  readonly profile?: string;
  readonly reason: IgnoredReason;
}

export interface ResolvedValues {
  readonly values: Readonly<Record<string, Resolved>>;
  readonly ignored: ReadonlyArray<Ignored>;
}
