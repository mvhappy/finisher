/* eslint-disable */
/**
 * Generated from fin-errors' rows (crates/fin-errors/src/codes/) by
 * packages/core-types/scripts/generate-errors.mjs. Do not edit by hand: change the rows and run
 * `pnpm --filter @finisher/core-types generate:errors`.
 */

import { Schema, SchemaTransformation } from "effect";

export { ERROR_CLASS, type ErrorClass, type ErrorCode } from "./error-class.ts";

/**
 * Whether a changed original refreshes on its own (`auto`), once a person confirms it
 * (`confirm`, `fin asset refresh`) or not at all (`no`: the new file is not one `asset.update`
 * takes).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "Refreshable".
 */
export type Refreshable = "auto" | "confirm" | "no";
/**
 * An entry of `CAPTIONS_UNMEASURED`'s `items`: a caption item's id (the preflight, a skip) or,
 * in a render frame's refusal, a refusing skip.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportCaptionItem".
 */
export type ExportCaptionItem = string | ExportSkipRow;
/**
 * Exact rational seconds in canonical form: "n/d" in lowest terms with d > 1, or "n" when d is 1; no leading zeros, no "+", no "-0". The pattern checks the shape; lowest terms is checked by the parser.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "Rational".
 */
export type Rational = string;
/**
 * A customisation layer (owner answer 3): the value order `kernel < bundled < plugin < server <
 * user < folder < project < local`, with `managed` as the ceiling; `folder` is reserved (in the
 * order, never read). The spec body's `workspace` is `server`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseLayer".
 */
export type CustomiseLayer =
  "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
/**
 * Who holds a locked key: only the `managed` ceiling does.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseLockedBy".
 */
export type CustomiseLockedBy = "managed";
/**
 * One of `FONT_UNPINNED.items`: a caption id (the status warning) or a refusing skip (an
 * export's render failure).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontUnpinnedItem".
 */
export type FontUnpinnedItem = string | SkipOfFrame;
/**
 * Why `INGEST_PLACE_REFUSED`: `symlink` (`sources` or an ancestor is a link, junction or
 * reparse point), `notAFolder` (`sources` is a file), `outsideRoot` (the project folder is
 * outside the device's roots), `rootMoved` (its identity changed since begin), `name` (the
 * name sanitises to nothing, or both content names are held by other bytes).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestPlaceReason".
 */
export type IngestPlaceReason = "symlink" | "notAFolder" | "outsideRoot" | "rootMoved" | "name";
/**
 * Which limit `INGEST_QUOTA` hit: `file`, `device` and `server` are byte caps (none are set by
 * default, owner decision 3: headroom only); `disk` is the free-space headroom of the staging
 * or the destination volume.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestQuotaReason".
 */
export type IngestQuotaReason = "file" | "device" | "server" | "disk";
/**
 * The kinds of entity a patch upserts or removes, in the order a patch lists them.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PatchKind".
 */
export type PatchKind = "asset" | "bin" | "style" | "timeline" | "track" | "item";
/**
 * Why `NAME_UNQUALIFIED` has no `name`: a command that needs a definition was given none and
 * no default resolves (fc §2.5).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameUnqualifiedReason".
 */
export type NameUnqualifiedReason = "noDefault";
/**
 * `dropped`: a spelling of a command that lives on is gone; `retiredEarly`: a name or live
 * alias turned retired without a higher major version (0.x: minor); `revived`: a retired
 * alias runs again; `noAlias`: a command went with all its names while a new one came, and
 * its removal was not declared; `removedEarly`: a command went with all its names without a
 * higher major version (0.x: minor; #747); `notRemoved`: a command declared removed
 * (`--removes`) did not go.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameChangeReason".
 */
export type NameChangeReason = "dropped" | "retiredEarly" | "revived" | "noAlias" | "removedEarly" | "notRemoved";
/**
 * Which term of per-project enablement (fc §4.6) keeps plugin `plugin` out of a project, in the
 * order they are checked: the server's switch, `managed`, the active profile's lists,
 * `finisher.customise.json`, the person's own `plugin.project.set`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginNotEnabledBy".
 */
export type PluginNotEnabledBy = "server" | "managed" | "profile" | "projectFile" | "person";
/**
 * Why `SANDBOX_NETWORK_UNFILTERED` was raised.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NetworkUnfilteredReason".
 */
export type NetworkUnfilteredReason = "filterMissing" | "statusUnreadable";
/**
 * What a `mismatch` is about.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiActionRefField".
 */
export type UiActionRefField = "connection" | "command" | "target";
/**
 * Why a reference is refused.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiActionRefReason".
 */
export type UiActionRefReason = "missing" | "unknown" | "ended" | "mismatch";
/**
 * Why a token is refused.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiConfirmationReason".
 */
export type UiConfirmationReason = "expired" | "unknown" | "mismatch";
/**
 * Why a surface that exists is refused (`UI_SURFACE_UNKNOWN`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiSurfaceReason".
 */
export type UiSurfaceReason = "notRevealable";
/**
 * What [`PendingFull`] counts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PendingFullWhat".
 */
export type PendingFullWhat = "transactions" | "bytes" | "records" | "overlays";
/**
 * What [`TransientTooLarge`] counts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TransientTooLargeWhat".
 */
export type TransientTooLargeWhat = "ops" | "bytes";
/**
 * Who a surface write comes from: a person, or an agent (a reveal it raised, a card on its result).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiActionOrigin".
 */
export type UiActionOrigin = "person" | "agent";

/**
 * Each code's details, by code (an untyped code's are any object).
 */
export interface ErrorDetails {
  ACCOUNT_CONFIRM_STALE: AccountConfirmStale;
  AGENT_ARGS: AgentArgs;
  ALREADY_EXISTS: AlreadyExists;
  ALREADY_LINKED: AlreadyLinked;
  ANALYSIS_FAILED: AnalysisFailed;
  ANALYSIS_LANGUAGE_NOT_CHOSEN: AnalysisLanguageNotChosen;
  ANALYSIS_LANGUAGE_UNSUPPORTED: AnalysisLanguageUnsupported;
  ANALYZER_NOT_FOUND: AnalyzerNotFound;
  APPLY_INVALID: ApplyInvalid;
  APPROVAL_DENIED: ApprovalDenied;
  APPROVAL_EXPIRED: ApprovalExpired;
  APPROVAL_LIMIT: ApprovalLimit;
  APPROVAL_NOT_FOUND: ApprovalNotFound;
  APPROVAL_PENDING: ApprovalPending;
  APPROVAL_REQUIRED: ApprovalRequired;
  ARTIFACT_NOT_FOUND: ArtifactNotFound;
  ARTIFACT_STALE: ArtifactStale;
  ASSET_CHANGED: AssetChanged;
  ASSET_HASH_MISSING: AssetHashMissing;
  ASSET_IN_USE: AssetInUse;
  ASSET_NOT_FOUND: AssetNotFound;
  ASSET_ROOT_UNMAPPED: AssetRootUnmapped;
  ASSET_TOO_LARGE: AssetTooLarge;
  ASSET_TYPE_UNSUPPORTED: AssetTypeUnsupported;
  ASSET_UNREADABLE: AssetUnreadable;
  ASSET_UPDATE_INVALID: AssetUpdateInvalid;
  AUDIO_EFFECT_UNAVAILABLE: AudioEffectUnavailable;
  AUDIO_NON_FINITE: AudioNonFinite;
  AUDIO_STRETCH_EXTREME: AudioStretchExtreme;
  AUTO_MERGE_UNAVAILABLE: {
    [k: string]: unknown;
  };
  BASE_REV_AHEAD: BaseRevAhead;
  BINDINGS_MISMATCH: BindingsMismatch;
  BIN_CYCLE: BinCycle;
  BIN_NOT_EMPTY: BinNotEmpty;
  BRANCH_AMBIGUOUS: BranchAmbiguous;
  BRANCH_ARCHIVED: BranchArchived;
  BRANCH_IN_USE: BranchInUse;
  BRANCH_NOT_ALLOWED: BranchNotAllowed;
  BRANCH_NOT_FOUND: BranchNotFound;
  BRANCH_PROTECTED: BranchProtected;
  BRANCH_RECORDS_IGNORED: {
    [k: string]: unknown;
  };
  BUDGET_EXCEEDED: BudgetExceeded;
  CACHE_IO: CacheIo;
  CALL_LIMIT: CallLimit;
  CALL_TOO_LARGE: CallTooLarge;
  CANCELLED: Cancelled;
  CAPTIONS_UNMEASURED: CaptionsUnmeasured;
  CAPTION_OVERFLOW: CaptionOverflow;
  CAPTION_TOO_LONG: CaptionTooLong;
  CATALOGUE_INVALID: CatalogueInvalid;
  CATALOG_ARGS_INVALID: CatalogArgsInvalid;
  CATALOG_ARG_NOT_CLONEABLE: CatalogArgNotCloneable;
  CATALOG_EXTENSION_UNKNOWN: CatalogExtensionUnknown;
  CATALOG_NOT_OPEN: CatalogNotOpen;
  CATALOG_OP_FAILED: CatalogOpFailed;
  CATALOG_OP_UNKNOWN: CatalogOpUnknown;
  CATALOG_RESULT_NOT_CLONEABLE: CatalogResultNotCloneable;
  CATALOG_TEST_FAULT: CatalogTestFault;
  CATALOG_THREAD_EXITED: CatalogThreadExited;
  CATALOG_THREAD_FAILED: CatalogThreadFailed;
  CATALOG_TOO_NEW: CatalogTooNew;
  CATALOG_UNAVAILABLE: {
    [k: string]: unknown;
  };
  CHECKPOINT_TOO_LARGE: CheckpointTooLarge;
  CLIP_EMPTY: ClipEmpty;
  CLIP_NEGATIVE: ClipNegative;
  CLIP_OVERLAP: ClipOverlap;
  CLOCK_IGNORES_SLEEP: {
    [k: string]: unknown;
  };
  CLOCK_SUSPECT: ClockSuspect;
  CODEC_UNAVAILABLE: CodecUnavailable;
  COLOUR_PROFILE_UNSUPPORTED: ColourProfileUnsupported;
  COMMAND_RETIRED: CommandRetired;
  COMPACTION_ABANDONED: {
    [k: string]: unknown;
  };
  CONFIRMATION_REQUIRED: ConfirmationRequired;
  CONFLICT: ConflictDetails;
  CONSENT_UI_ONLY: ConsentUiOnly;
  CONSOLE_NEEDS_TTY: ConsoleNeedsTty;
  CONTROL_DB_BUSY: ControlDbBusy;
  CONTROL_DB_TOO_NEW: ControlDbTooNew;
  COPYLEFT_NOT_ACCEPTED: CopyleftNotAccepted;
  CREDENTIAL_EXPIRED: CredentialExpired;
  CREDENTIAL_LIMIT: CredentialLimit;
  CREDENTIAL_REVOKED: CredentialRevoked;
  CURSOR_EXPIRED: {
    [k: string]: unknown;
  };
  CURSOR_INVALID: CursorInvalid;
  CUSTOMISE_EDITED: CustomiseEdited;
  CUSTOMISE_KEY_UNKNOWN: CustomiseKeyUnknown;
  CUSTOMISE_LOCKED: CustomiseLocked;
  CUSTOMISE_NOT_PROJECT_SETTABLE: CustomiseNotProjectSettable;
  CUSTOMISE_VALUE_TOO_LARGE: CustomiseValueTooLarge;
  DB_CORRUPT: DbCorrupt;
  DB_ERROR: DbError;
  DB_IN_USE: DbInUse;
  DB_REBUILT: {
    [k: string]: unknown;
  };
  DB_TOO_NEW: DbTooNew;
  DECODER_HUNG: DecoderHung;
  DECODE_FAILED: DecodeFailed;
  DEFECT: {
    [k: string]: unknown;
  };
  DEPTH_EXCEEDED: DepthExceeded;
  DEVICE_LIMIT: DeviceLimit;
  DEVICE_REVOKED: {
    [k: string]: unknown;
  };
  DEVICE_TAG_COLLISION: DeviceTagCollision;
  DIR_EMPTY_SUSPECT: DirEmptySuspect;
  DPOP_INVALID: DpopInvalid;
  DPOP_NONCE: DpopNonce;
  DUPLICATE_ID: DuplicateId;
  DUPLICATE_PLACEHOLDER: DuplicatePlaceholder;
  EDIT_TOO_NEW: EditTooNew;
  EGRESS_DENIED: {
    [k: string]: unknown;
  };
  EGRESS_NOT_HTTPS: {
    [k: string]: unknown;
  };
  EGRESS_PRIVATE_ADDRESS: {
    [k: string]: unknown;
  };
  EGRESS_RATE_LIMITED: {
    [k: string]: unknown;
  };
  EGRESS_TIMEOUT: {
    [k: string]: unknown;
  };
  EGRESS_TOO_LARGE: {
    [k: string]: unknown;
  };
  EGRESS_UNREACHABLE: {
    [k: string]: unknown;
  };
  ENCODER_HUNG: EncoderHung;
  ENCODE_FAILED: {
    [k: string]: unknown;
  };
  ENGINE_BUSY: EngineBusy;
  ENGINE_CLOSED: EngineClosed;
  ENUMERATION_FALLBACK: {
    [k: string]: unknown;
  };
  ENV_MOVED: {
    [k: string]: unknown;
  };
  ERROR_BROKEN_PIPE: {
    [k: string]: unknown;
  };
  EVENT_INVALID: EventInvalid;
  EVENT_KIND_UNKNOWN: EventKindUnknown;
  EVENT_TOO_LARGE: EventTooLarge;
  EXPORT_ASPECT_FIT: ExportAspectFit;
  EXPORT_DESTINATION: ExportDestination;
  EXPORT_QUALITY_LOW: ExportQualityLow;
  EXPORT_TEMPLATE_UNSUPPORTED: ExportTemplateUnsupported;
  FILE_CHANGED: FileChanged;
  FILE_CLOUD_ONLY: FileCloudOnly;
  FILE_INPUT_TOO_LARGE: FileInputTooLarge;
  FILE_NOT_FOUND: FileNotFound;
  FILE_NOT_LISTED: FileNotListed;
  FILE_OUTPUT_INVALID: FileOutputInvalid;
  FILE_TOO_LARGE: FileTooLarge;
  FILE_TYPE_REFUSED: FileTypeRefused;
  FONTS_DAMAGED: FontsDamaged;
  FONT_CATALOG_INVALID: FontCatalogInvalid;
  FONT_FETCH_FAILED: FontFetchFailed;
  FONT_INVALID: {
    [k: string]: unknown;
  };
  FONT_IN_USE: FontInUse;
  FONT_MISSING: FontMissing;
  FONT_NOT_IN_CATALOG: FontNotInCatalog;
  FONT_PINNED: FontPinned;
  FONT_UNPINNED: FontUnpinned;
  FOREIGN_FILES: {
    [k: string]: unknown;
  };
  FORMAT_TEMPLATE_INVALID: FormatTemplateInvalid;
  FRAME_TOO_LARGE: FrameTooLarge;
  GENESIS_MISMATCH: GenesisMismatch;
  GPU_DEVICE_LOST: GpuDeviceLost;
  GPU_OUT_OF_MEMORY: GpuOutOfMemory;
  GPU_UNAVAILABLE: GpuUnavailable;
  GUIDE_TOPIC_UNKNOWN: GuideTopicUnknown;
  HARNESS_UNKNOWN: HarnessUnknown;
  HELPER_FAILED: HelperFailed;
  HISTORY_REWOUND: HistoryRewound;
  HOOK_BLOCKED: HookBlocked;
  HOOK_TIMEOUT: HookTimeout;
  HOST_GONE: HostGone;
  HOST_REFUSED: {
    [k: string]: unknown;
  };
  HUMAN_ONLY: HumanOnly;
  IDEM_KEY_REUSED: IdemKeyReused;
  IDENTITY_MISMATCH: IdentityMismatch;
  INCOMPLETE_FILES: {
    [k: string]: unknown;
  };
  INGEST_BUSY: IngestBusy;
  INGEST_CHUNK_HASH: IngestChunkHash;
  INGEST_EXPIRED: IngestExpired;
  INGEST_HASH_MISMATCH: IngestHashMismatch;
  INGEST_NOT_FOUND: IngestNotFound;
  INGEST_OFFSET: IngestOffset;
  INGEST_PAUSED: IngestPaused;
  INGEST_PLACE_REFUSED: IngestPlaceRefused;
  INGEST_QUOTA: IngestQuota;
  INGEST_TOO_MANY: IngestTooMany;
  INSERT_INSIDE_CLIP: InsertInsideClip;
  INTERNAL: {
    [k: string]: unknown;
  };
  INVALID_ARGS: InvalidArgs;
  INVALID_ARGUMENT: InvalidArgument;
  INVALID_FORMAT: InvalidFormat;
  INVALID_ID: InvalidId;
  INVALID_NAME: InvalidName;
  INVALID_OP: InvalidOp;
  INVALID_PATCH: InvalidPatch;
  INVALID_PATH: InvalidPath;
  INVALID_RANGE: {
    [k: string]: unknown;
  };
  INVALID_REQUEST: {
    [k: string]: unknown;
  };
  INVALID_SID: {
    [k: string]: unknown;
  };
  INVALID_TIME: InvalidTime;
  INVALID_TX: {
    [k: string]: unknown;
  };
  IO_ERROR: IoError;
  JOBHOST_STATE: JobhostState;
  JOB_CANCELLED: JobCancelled;
  JOB_ENDED: JobEnded;
  JOB_FAILED: JobFailed;
  JOB_FILE_MISSING: {
    [k: string]: unknown;
  };
  JOB_INPUT_INVALID: JobInputInvalid;
  JOB_INTERRUPTED: JobInterrupted;
  JOB_ITEM_INVALID: {
    [k: string]: unknown;
  };
  JOB_KIND_UNKNOWN: JobKindUnknown;
  JOB_NOT_FOUND: JobNotFound;
  JOB_PARAMS_INVALID: JobParamsInvalid;
  JOB_QUEUE_FULL: JobQueueFull;
  JOB_STALLED: JobStalled;
  JOB_TIMEOUT: JobTimeout;
  JOURNAL_BUSY: {
    [k: string]: unknown;
  };
  JOURNAL_TIMEOUT: JournalTimeout;
  JOURNAL_UNAVAILABLE: JournalUnavailable;
  KEYFRAME_EXISTS: KeyframeExists;
  KEY_FILE_INVALID: KeyFileInvalid;
  LAYER_UNAVAILABLE: LayerUnavailable;
  LEASE_CHECK: {
    [k: string]: unknown;
  };
  LEASE_LOST: LeaseLost;
  LEASE_TAKEOVER_REFUSED: LeaseTakeoverRefused;
  LEVEL_RAISED: LevelRaised;
  LIBRARY_BATCH_INVALID: LibraryBatchInvalid;
  LIBRARY_BATCH_REFUSED: LibraryBatchRefused;
  LIBRARY_ID_TAKEN: LibraryIdTaken;
  LIBRARY_METADATA_ONLY: LibraryMetadataOnly;
  LIBRARY_NAME_TAKEN: LibraryNameTaken;
  LIBRARY_NOT_FOUND: LibraryNotFound;
  LIBRARY_OFFLINE: LibraryOffline;
  LIBRARY_OVERLAP: LibraryOverlap;
  LIBRARY_PAUSED: LibraryPaused;
  LIBRARY_ROOT_INVALID: LibraryRootInvalid;
  LIBRARY_ROOT_SUSPECT: LibraryRootSuspect;
  LIBRARY_ROOT_UNREADABLE: LibraryRootUnreadable;
  LINK_LEGS_OVERLAP: LinkLegsOverlap;
  LISTEN_NEEDS_TLS: ListenNeedsTls;
  LOCAL_ENDPOINT_UNENCRYPTED: LocalEndpointUnencrypted;
  LOCKED_FILES: {
    [k: string]: unknown;
  };
  LOGIN_PATH_UNREAD: LoginPathUnread;
  LOUDNESS_TARGET_UNREACHABLE: LoudnessTargetUnreachable;
  LUT_INVALID: LutInvalid;
  MANIFEST_TOO_LARGE: ManifestTooLarge;
  MASK_CYCLE: MaskCycle;
  MASK_SOURCE_IN_USE: MaskSourceInUse;
  MATTE_MISSING: MatteMissing;
  MATTE_PRODUCER_UNAVAILABLE: MatteProducerUnavailable;
  MEDIA_BUSY: MediaBusy;
  MEDIA_CORRUPT: MediaCorrupt;
  MEDIA_FETCH_FAILED: MediaFetchFailed;
  MEDIA_LIMIT: MediaLimit;
  MISSING_FROM_FOLDER: {
    [k: string]: unknown;
  };
  MODELS_FETCHING: ModelsFetching;
  MODEL_CONTEXT_EXCEEDED: ModelContextExceeded;
  MODEL_DOWNLOAD_FAILED: ModelDownloadFailed;
  MODEL_HASH_MISMATCH: ModelHashMismatch;
  MODEL_IN_USE: ModelInUse;
  MODEL_LICENCE_REFUSED: ModelLicenceRefused;
  MODEL_MISSING: ModelMissing;
  MODEL_UNKNOWN: ModelUnknown;
  MODE_FORBIDS: ModeForbids;
  MODE_INVALID: ModeInvalid;
  MOUNT_CACHE_UNSAFE: MountCacheUnsafe;
  MOVE_INTO_ITSELF: MoveIntoItself;
  NAMESPACE_UNCLAIMED: {
    [k: string]: unknown;
  };
  NAME_COLLISION: NameCollision;
  NAME_TAKEN: NameTaken;
  NAME_UNQUALIFIED: NameUnqualified;
  NEIGHBOURS_GONE: {
    [k: string]: unknown;
  };
  NESTED_CYCLE: NestedCycle;
  NESTED_TOO_LARGE: NestedTooLarge;
  NEWER_FORMAT: NewerFormat;
  NOTHING_TO_REDO: NothingToRedo;
  NOTHING_TO_UNDO: NothingToUndo;
  NOT_ADJACENT: NotAdjacent;
  NOT_A_PROJECT_DB: NotAProjectDb;
  NOT_FOUND: NotFoundDetails;
  ORIGINALS_MISSING: OriginalsMissing;
  ORIGIN_REFUSED: {
    [k: string]: unknown;
  };
  OVERWRITE_SPLITS_ITEM: OverwriteSplitsItem;
  PACKAGE_TOO_LARGE: PackageTooLarge;
  PACKAGE_UNSAFE: PackageUnsafe;
  PAIRING_EXPIRED: {
    [k: string]: unknown;
  };
  PAIRING_RATE_LIMITED: PairingRateLimited;
  PAIRING_REJECTED: {
    [k: string]: unknown;
  };
  PAIRING_USED: {
    [k: string]: unknown;
  };
  PARAM_ANIMATED: ParamAnimated;
  PARAM_NOT_ANIMATABLE: ParamNotAnimatable;
  PARAM_TYPE: ParamWrongType;
  PARAM_UNKNOWN: ParamUnknown;
  PATH_AMBIGUOUS: PathAmbiguous;
  PATH_NOT_ALLOWED: PathNotAllowed;
  PENDING_DROPPED: PendingDropped;
  PENDING_FULL: PendingFull;
  PIPE_BUSY: {
    [k: string]: unknown;
  };
  PIPE_NOT_FOUND: {
    [k: string]: unknown;
  };
  PIPE_SQUATTED: PipeSquatted;
  PIPE_UNSUPPORTED: PipeUnsupported;
  PLAN_EXPIRED: PlanExpired;
  PLAN_MISMATCH: PlanMismatch;
  PLUGINS_UNCONFINED: PluginsUnconfined;
  PLUGIN_ALREADY_INSTALLED: PluginAlreadyInstalled;
  PLUGIN_AUTHORITY_RETIRED: PluginAuthorityRetired;
  PLUGIN_BUNDLED: PluginBundled;
  PLUGIN_BUNDLED_MISMATCH: PluginBundledMismatch;
  PLUGIN_COMMAND_ARGS: {
    [k: string]: unknown;
  };
  PLUGIN_COMMAND_FAILED: {
    [k: string]: unknown;
  };
  PLUGIN_COMMAND_RENAMED: PluginCommandRenamed;
  PLUGIN_COMMAND_REPOINTED: PluginCommandRepointed;
  PLUGIN_CONTRIBUTION_UNSUPPORTED: PluginContributionUnsupported;
  PLUGIN_CRASHED: PluginCrashed;
  PLUGIN_CRASH_LOOP: PluginCrashLoop;
  PLUGIN_DISABLED: PluginDisabled;
  PLUGIN_DOWNGRADE_REFUSED: PluginDowngradeRefused;
  PLUGIN_HOST_API: PluginHostApi;
  PLUGIN_HOST_TOO_OLD: PluginHostTooOld;
  PLUGIN_MANIFEST_INVALID: PluginManifestInvalid;
  PLUGIN_NODE_VERSION: PluginNodeVersion;
  PLUGIN_NOT_ENABLED_FOR_PROJECT: PluginNotEnabledForProject;
  PLUGIN_NOT_FOUND: PluginNotFound;
  PLUGIN_NOT_INSTALLED: PluginNotInstalled;
  PLUGIN_OUTPUT_INVALID: {
    [k: string]: unknown;
  };
  PLUGIN_PERMISSION_DENIED: {
    [k: string]: unknown;
  };
  PLUGIN_PLATFORM: PluginPlatform;
  PLUGIN_PROTOCOL: {
    [k: string]: unknown;
  };
  PLUGIN_REVOKED: PluginRevoked;
  PLUGIN_RUNTIME_UNAVAILABLE: PluginRuntimeUnavailable;
  PLUGIN_TIMEOUT: PluginTimeout;
  PLUGIN_TX_INVALID: PluginTxInvalid;
  POISON_ITEM: PoisonItem;
  POLICY_BUSY: PolicyBusy;
  PREVIEW_SESSION_CLOSED: {
    [k: string]: unknown;
  };
  PREVIEW_STALLED: PreviewStalled;
  PREVIEW_UNSUPPORTED: PreviewUnsupported;
  PRICING_UNKNOWN: PricingUnknown;
  PRIVATE_FILE_UNSAFE: PrivateFileUnsafe;
  PROFILE_CHANGED: ProfileChanged;
  PROFILE_UNKNOWN: ProfileUnknown;
  PROJECT_COPY: ProjectCopy;
  PROJECT_DB_MISMATCH: ProjectDbMismatch;
  PROJECT_DB_MISSING: ProjectDbMissing;
  PROJECT_DIR_UNWRITABLE: ProjectDirUnwritable;
  PROJECT_EXISTS: ProjectExists;
  PROJECT_FILE_CONFLICT: {
    [k: string]: unknown;
  };
  PROJECT_HOOKS_UNTRUSTED: ProjectHooksUntrusted;
  PROJECT_INVALID: ProjectInvalid;
  PROJECT_NOT_FOUND: ProjectNotFound;
  PROJECT_ORIGINAL_UNREACHABLE: ProjectOriginalUnreachable;
  PROJECT_READ_ONLY: ProjectReadOnly;
  PROTOCOL_ERROR: ProtocolError;
  PROTOCOL_MISMATCH: ProtocolMismatch;
  PROVIDER_ACCOUNT_CHANGED: ProviderAccountChanged;
  PROVIDER_AMBIGUOUS: ProviderAmbiguous;
  PROVIDER_AUTH: ProviderAuth;
  PROVIDER_EXITED: ProviderExited;
  PROVIDER_OVERLOADED: ProviderOverloaded;
  PROVIDER_PROTOCOL: ProviderProtocol;
  PROVIDER_RATE_LIMITED: ProviderRateLimited;
  PROVIDER_UNAVAILABLE: ProviderUnavailable;
  PROVIDER_VERSION: ProviderVersion;
  PROXY_UNAVAILABLE: ProxyUnavailable;
  QUARANTINE: {
    [k: string]: unknown;
  };
  REBUILD_CANCELLED: {
    [k: string]: unknown;
  };
  REBUILD_DEFERRED: RebuildDeferred;
  REBUILD_WOULD_LOSE: RebuildWouldLose;
  RECORD_TOO_LARGE: RecordTooLarge;
  REGISTRY_AMBIGUOUS: RegistryAmbiguous;
  REGISTRY_EXISTS: RegistryExists;
  REGISTRY_INVALID: RegistryInvalid;
  REGISTRY_NOT_FOUND: RegistryNotFound;
  REGISTRY_STALE: RegistryStale;
  REGISTRY_UNREACHABLE: RegistryUnreachable;
  REGISTRY_UNTRUSTED: RegistryUntrusted;
  REPLAY_FAILED: ReplayFailed;
  RESOURCE_STUCK: ResourceStuck;
  RESULT_TOO_LARGE: ResultTooLarge;
  REVIEW_CLOSED: ReviewClosed;
  REVIEW_HAS_CONFLICTS: ReviewHasConflicts;
  REVIEW_LIMIT: ReviewLimit;
  REVIEW_NOT_FOUND: ReviewNotFound;
  REVIEW_STALE: ReviewStale;
  REVIEW_UNDECIDED: ReviewUndecided;
  REV_GAP: RevGap;
  REV_UNAVAILABLE: RevUnavailable;
  REWOUND: {
    [k: string]: unknown;
  };
  ROLE_INVALID: RoleInvalid;
  ROLE_UNKNOWN: RoleUnknown;
  ROLLBACK_INCOMPLETE: RollbackIncomplete;
  ROOT_DROP_SUSPECT: RootDropSuspect;
  ROOT_EMPTY_SUSPECT: {
    [k: string]: unknown;
  };
  ROOT_TIMEOUT: {
    [k: string]: unknown;
  };
  ROOT_UNMOUNTED: RootUnmounted;
  ROOT_UNREACHABLE: {
    [k: string]: unknown;
  };
  ROOT_VOLUME_CHANGED: RootVolumeChanged;
  RULE_DENIED: RuleDenied;
  SALVAGE_INCOMPLETE: {
    [k: string]: unknown;
  };
  SANDBOX_DISABLED: SandboxDisabled;
  SANDBOX_ENV: SandboxEnv;
  SANDBOX_NETWORK_UNFILTERED: SandboxNetworkUnfiltered;
  SANDBOX_SOCKETS_EXPOSED: {
    [k: string]: unknown;
  };
  SANDBOX_UNAVAILABLE: SandboxUnavailable;
  SAVED_PROMPT_UNKNOWN: SavedPromptUnknown;
  SCHEMA_VERSION: SchemaVersion;
  SCOPE_DENIED: ScopeDenied;
  SEARCH_QUERY_INVALID: SearchQueryInvalid;
  SECRETS_FILE_STORE: SecretsFileStore;
  SECRETS_KEYCHAIN_UNAVAILABLE: SecretsKeychainUnavailable;
  SECRETS_KEY_INVALID: SecretsKeyInvalid;
  SECRET_CORRUPT: SecretCorrupt;
  SECRET_INVALID: SecretInvalid;
  SECRET_MISSING: {
    [k: string]: unknown;
  };
  SECRET_NOT_FOUND: SecretNotFound;
  SECRET_STORE_BUSY: {
    [k: string]: unknown;
  };
  SECRET_STORE_UNAVAILABLE: SecretStoreUnavailable;
  SECRET_STORE_UNSAFE: SecretStoreUnsafe;
  SEED_DIFFERS: SeedDiffers;
  SEED_PARTIAL: SeedPartial;
  SEED_UNCOMPARED: SeedUncompared;
  SEGMENTS_MISSING: {
    [k: string]: unknown;
  };
  SEGMENT_COLLISION: SegmentCollision;
  SERVER_DATA_NOT_LOCAL: ServerDataNotLocal;
  SERVER_DATA_UNSAFE: ServerDataUnsafe;
  SERVER_ID_RENEWED: {
    [k: string]: unknown;
  };
  SERVER_ID_SHARED: ServerIdShared;
  SERVER_RUNNING: ServerRunning;
  SERVER_SHUTTING_DOWN: {
    [k: string]: unknown;
  };
  SERVER_START_FAILED: ServerStartFailed;
  SERVER_TIMEOUT: ServerTimeout;
  SERVER_TOO_OLD: ServerTooOld;
  SERVER_UNAVAILABLE: ServerUnavailable;
  SERVER_UNTRUSTED: ServerUntrusted;
  SESSION_BUSY: SessionBusy;
  SESSION_ENDED: SessionEnded;
  SESSION_INTERRUPTED: SessionInterrupted;
  SESSION_NOT_FOUND: SessionNotFound;
  SETTINGS_INVALID: SettingsInvalid;
  SETTINGS_WRITE_FAILED: SettingsWriteFailed;
  SHM_REFUSED: ShmRefused;
  SLIDE_BLOCKED: SlideBlocked;
  SLOT_UNKNOWN: SlotUnknown;
  SOCKET_PATH_TOO_LONG: SocketPathTooLong;
  SOURCE_OUT_OF_RANGE: SourceOutOfRange;
  SPLIT_BRAIN_SUSPECTED: {
    [k: string]: unknown;
  };
  SRT_EMPTY_CUE: SrtEmptyCue;
  SRT_INVALID: SrtInvalid;
  SRT_OVERLAP_TRIMMED: SrtOverlapTrimmed;
  SRT_SHORT_CUE: SrtShortCue;
  STAGE_HELD: StageHeld;
  STORAGE_OVERRIDE: {
    [k: string]: unknown;
  };
  STYLE_IN_USE: StyleInUse;
  SVG_INVALID: SvgInvalid;
  SVG_UNCHECKED: SvgUnchecked;
  SVG_UNSAFE: SvgUnsafe;
  SYNC_ARRIVING: {
    [k: string]: unknown;
  };
  TEMPLATE_INVALID: TemplateInvalid;
  TEMPLATE_UNCHECKED: TemplateUnchecked;
  TEST_FAIL: {
    [k: string]: unknown;
  };
  TEST_FAULT: {
    [k: string]: unknown;
  };
  THIRD_PARTY_CODE_NOT_ACCEPTED: ThirdPartyCodeNotAccepted;
  TICKET_INVALID: {
    [k: string]: unknown;
  };
  TICKET_LIMIT: TicketLimit;
  TIMELINE_NESTED: TimelineNested;
  TIMELINE_NOT_EMPTY: TimelineNotEmpty;
  TIME_OVERFLOW: TimeOverflow;
  TLS_FILES_INVALID: TlsFilesInvalid;
  TLS_PIN_MISMATCH: {
    [k: string]: unknown;
  };
  TOKEN_EXPIRED: {
    [k: string]: unknown;
  };
  TOKEN_RATE_LIMITED: TokenRateLimited;
  TOOL_NAME_COLLISION: ToolNameCollision;
  TOOL_TIMEOUT: ToolTimeout;
  TOO_MANY_PLANS: TooManyPlans;
  TOO_MANY_SUGGESTIONS: TooManySuggestions;
  TOO_MANY_WATCHES: TooManyWatches;
  TRACK_KIND_MISMATCH: TrackKindMismatch;
  TRACK_LOCKED: TrackLocked;
  TRACK_NOT_EMPTY: TrackNotEmpty;
  TRANSIENT_TOO_LARGE: TransientTooLarge;
  TRANSITION_EXISTS: TransitionExists;
  TRANSITION_INVALID: TransitionInvalid;
  TRANSITION_NO_HANDLES: TransitionNoHandles;
  TUF_DELEGATION: TufDelegation;
  TUF_EXPIRED: TufExpired;
  TUF_ROLLBACK: TufRollback;
  TUF_SIGNATURE: TufSignature;
  TUF_TARGET_MISMATCH: TufTargetMismatch;
  TUF_THRESHOLD: TufThreshold;
  TX_SET_ASIDE: TxSetAside;
  TX_TOO_LARGE: TxTooLarge;
  UI_ACTION_REF_INVALID: UiActionRefInvalid;
  UI_AGENT_PARITY: UiAgentParity;
  UI_CONFIRMATION_INVALID: UiConfirmationInvalid;
  UI_CONFIRMATION_REQUIRED: UiConfirmationRequired;
  UI_INPUT_INVALID: UiInputInvalid;
  UI_LABEL_MISSING: UiLabelMissing;
  UI_RATE_LIMITED: UiRateLimited;
  UI_SPACE_UNKNOWN: UiSpaceUnknown;
  UI_STATE_INVALID: UiStateInvalid;
  UI_SURFACE_UNKNOWN: UiSurfaceUnknown;
  UI_TOOL_GESTURE_UNSUPPORTED: UiToolGestureUnsupported;
  UNAUTHENTICATED: Unauthenticated;
  UNBOUND_PLACEHOLDER: UnboundPlaceholder;
  UNKNOWN_MESSAGE: UnknownMessage;
  UNSUPPORTED_CONTAINER: UnsupportedContainer;
  UNSUPPORTED_HASH: {
    [k: string]: unknown;
  };
  UNSUPPORTED_PIXEL_FORMAT: UnsupportedPixelFormat;
  UNSUPPORTED_TRANSFORM: UnsupportedTransform;
  USAGE: {
    [k: string]: unknown;
  };
  VERIFY_FAILED: VerifyFailed;
  WAIT_TIMEOUT: WaitTimeout;
  WATCH_DEGRADED: {
    [k: string]: unknown;
  };
  WATCH_ERROR: {
    [k: string]: unknown;
  };
  WATCH_LAGGING: WatchLagging;
  WATCH_LIMIT: {
    [k: string]: unknown;
  };
  WATCH_OVERFLOW: {
    [k: string]: unknown;
  };
  WORD_RANGE_INVALID: WordRangeInvalid;
  WORKER_CRASHED: WorkerCrashed;
  WORKER_HUNG: WorkerHung;
  WORKER_OOM: WorkerOom;
  WORKER_PROTOCOL: {
    [k: string]: unknown;
  };
  WORKER_PROTOCOL_MISMATCH: WorkerProtocolMismatch;
  WORKER_UNAVAILABLE: WorkerUnavailable;
  WORKFLOW_CHANGED: WorkflowChanged;
  WORKFLOW_NOT_ENABLED: WorkflowNotEnabled;
  WORKFLOW_STEP_FAILED: WorkflowStepFailed;
  WORKFLOW_UNKNOWN: WorkflowUnknown;
  WORKSPACE_FULL: WorkspaceFull;
}
/**
 * `ACCOUNT_CONFIRM_STALE`: the person confirmed the account `shown`, but another
 * (`accountHash`), or none, waits for the CLI `harness`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AccountConfirmStale".
 */
export interface AccountConfirmStale {
  accountHash?: string | null;
  harness: string;
  shown: string;
}
/**
 * `AGENT_ARGS`: the saved `prompt`'s parameter `field` refused (`reason`), with its `min`,
 * `max` or `values`; an unknown parameter names the prompt's `params`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AgentArgs".
 */
export interface AgentArgs {
  field: string;
  max?: number | null;
  min?: number | null;
  params?: string[] | null;
  prompt: string;
  reason: string;
  values?: string[] | null;
}
/**
 * `ALREADY_EXISTS`: the path a file or link is already at (`problems`: fin-node's private file).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AlreadyExists".
 */
export interface AlreadyExists {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  path: string;
  problems?: string[] | null;
}
/**
 * `ALREADY_LINKED` (`item.link`): an item in a link group already.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AlreadyLinked".
 */
export interface AlreadyLinked {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  link: string;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `ANALYSIS_FAILED` (pl §13): an analysis `stage` failed (`vad`, `asr`, `align`, `boundary`,
 * `assemble`), with the broken `rule` and its JSON pointer `at`, or a boundary `model` and its
 * `reason`. `stage: read`: a cached `artifact` the host will not serve: it fails the
 * transcript's validation (`rule`, `at`; adopted artifacts are not validated at open), or its
 * bytes are not its recorded hash (`rule: contentBlake3`). Analyze again. `stage: feed`: the
 * library's `pcm16m` stage failed or skipped the file (`analysis.runLibrary`, 8C Task 17-run),
 * that row's code as `reason`. `reason: feedMissing` is never a job's end: it is why a library
 * stage's job was not submitted (logged; 8C Task 18), the file's `pcm16m` row done but the media
 * cache holding no current entry of it, and its feed is made again.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalysisFailed".
 */
export interface AnalysisFailed {
  artifact?: string | null;
  asset?: string | null;
  at?: string | null;
  fix?: string | null;
  job?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  model?: string | null;
  reason?: string | null;
  rule?: string | null;
  stage: string;
}
/**
 * `ANALYSIS_LANGUAGE_NOT_CHOSEN` (8C Task 29): an analysis that detected its language heard
 * one whose models are not chosen on this server. The host tells it from the analyzer's
 * answer (the model it lacked, `model`): `detected` is the languages that model serves outside
 * the `available` ones (the languages whose models are all chosen and ready), so the speech is
 * in one of them. Choose that language's models, or analyze in an available language.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalysisLanguageNotChosen".
 */
export interface AnalysisLanguageNotChosen {
  asset?: string | null;
  available: string[];
  detected: string[];
  fix?: string | null;
  job?: string | null;
  model: string;
}
/**
 * `ANALYSIS_LANGUAGE_UNSUPPORTED` (pl §13): the analysis takes no `language`; `supported`
 * lists the tags it takes.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalysisLanguageUnsupported".
 */
export interface AnalysisLanguageUnsupported {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  language: string;
  supported: string[];
}
/**
 * `ANALYZER_NOT_FOUND` (pl §13): no enabled analyzer makes `kind` (for `language`), or the
 * named `analyzer` is not one; a kind reserved for a later batch (8D–8F) too. An `analyze`
 * job ends with it, hence the job relays' `job`, `asset` and `fix`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalyzerNotFound".
 */
export interface AnalyzerNotFound {
  analyzer?: string | null;
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  language?: string | null;
}
/**
 * `APPLY_INVALID`: `fin apply`'s edit `index` is refused with `error`, the edit's own error
 * document (`{code, message, details, fix?}`, any code).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApplyInvalid".
 */
export interface ApplyInvalid {
  error: unknown;
  index: number;
}
/**
 * `APPROVAL_DENIED`: a person denied the card `approval`, or it expired (`decision`); `by`, the
 * person who answered, when the card names one.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalDenied".
 */
export interface ApprovalDenied {
  approval: string;
  by?: string | null;
  decision: string;
}
/**
 * `APPROVAL_EXPIRED`: the approval `id` was answered after its `expiresAt`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalExpired".
 */
export interface ApprovalExpired {
  id: string;
}
/**
 * `APPROVAL_LIMIT`: `open` approvals wait in the `scope` (`session` or `server`), its `limit`;
 * or the session runs `waits` approval waits already.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalLimit".
 */
export interface ApprovalLimit {
  limit: number;
  open?: number | null;
  scope: string;
  waits?: number | null;
}
/**
 * `APPROVAL_NOT_FOUND`: no approval `id` the caller may see.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalNotFound".
 */
export interface ApprovalNotFound {
  id: string;
}
/**
 * `APPROVAL_PENDING`: a person was asked on the durable card `approval` (`reused`: an identical
 * open card answered), for `command` through the RPC `tag`, until `expiresAt` (ms).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalPending".
 */
export interface ApprovalPending {
  approval: string;
  command: string;
  expiresAt: number;
  reused: boolean;
  tag: string;
}
/**
 * `APPROVAL_REQUIRED`: the RPC `tag`, the approval a person answers, and why it is asked.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ApprovalRequired".
 */
export interface ApprovalRequired {
  approvalId: string;
  reason: string;
  tag: string;
}
/**
 * `ARTIFACT_NOT_FOUND` (pl §13): no cached artifact answers, or none the caller reaches. By
 * ref, an artifact reaches a project once a commit or `serve` names it (`analysis.status`
 * marks those `served`); by an asset of the project, the newest artifact of the kind made
 * from its fingerprint does, and then serves it. One out of reach answers the same. The
 * plugin host's calls (8C Task 16) name the `fingerprint` asked for; `reason: feedMissing`
 * (`media.pcm`, Decision 16): the input's `pcm16m` feed is not cached (`retryable`: the
 * analysis kind's next attempt may find it). `reason: unverified` (`analysis.run`, 8C Task
 * 17-run): the server holds no evidence that the project holds the asset's file (Gitea #684),
 * so nothing is served across projects and no analysis starts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ArtifactNotFound".
 */
export interface ArtifactNotFound {
  /**
   * The ref asked for (`ar:<kind>:<hex16>`).
   */
  artifact?: string | null;
  /**
   * The asset asked for.
   */
  asset?: string | null;
  /**
   * The input's fingerprint asked for (a plugin's `media.pcm`, `analysis.find`).
   */
  fingerprint?: string | null;
  /**
   * The kind asked for with an asset.
   */
  kind?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  /**
   * `feedMissing`: the input is in reach but its PCM feed is not cached; `unverified`: the
   * server cannot tell that the asset's file is the project's (`analysis.run`).
   */
  reason?: string | null;
  retryable?: boolean | null;
}
/**
 * `ARTIFACT_STALE` (pl §13): an artifact is not the one the caller holds. No `reason`: a
 * caption cites `artifact`, which is not the `current` transcript and was not given
 * (`caption.resync`), or which the project cannot read (`fin caption resync`, caption `item`); `wordsChanged` (8C Task 19): caption `item`'s `words` no longer stand
 * for `wordRange` of `artifact`; `content` (`analysis.get`): `expected`, the first page's
 * content hash sent as `expect`, is not the artifact's now (`actual`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ArtifactStale".
 */
export interface ArtifactStale {
  actual?: string | null;
  artifact: string;
  asset?: string | null;
  current?: string | null;
  expected?: string | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  reason?: string | null;
  /**
   * `[first, end)` of the cited transcript.
   *
   * @minItems 2
   * @maxItems 2
   */
  wordRange?: [number, number] | null;
  /**
   * How many words the caption holds.
   */
  words?: number | null;
}
/**
 * `ASSET_CHANGED` (6B-1 Task 11): the file of `asset` is not the content asked for. `reason`:
 * `fingerprint` (with the model's `expected` and the file's `actual` where the site has both),
 * `kind` (no longer media: its `kind`), `record` (the asset was edited while it was hashed) or
 * `changed` (reached through a link); the template gate names the `path` it probed and the
 * probe's `kind`. An export's preflight lists every changed asset as `assets` beside its other
 * `refusals` and `warnings`; a frame feed's job adds the `job`, a worker its `fix`; `asset.url`
 * sends the `asset` alone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetChanged".
 */
export interface AssetChanged {
  actual?: string | null;
  /**
   * Absent from `fin render --check`, which sends the first refusal's code with only the
   * report (`refusals`, `warnings`, `lines`, `picked`).
   */
  asset?: string | null;
  assets?: ChangedAsset[] | null;
  expected?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  /**
   * `fin render --check`'s lines for every refusal and warning (`commands/render.rs` `checked`).
   */
  lines?: string[] | null;
  path?: string | null;
  /**
   * The template `fin render --check` picked (`commands/render.rs` `checked`).
   */
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  /**
   * The preflight's refusals and warnings: whole errors, any code's.
   */
  refusals?: ReportError[] | null;
  warnings?: ReportError[] | null;
}
/**
 * One changed asset of an export's preflight (`ASSET_CHANGED.assets`): with the automatic
 * refresh (6E Task 27), whether it refreshes on its own.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ChangedAsset".
 */
export interface ChangedAsset {
  asset: string;
  refreshable?: Refreshable | null;
}
/**
 * The template a render without one took (finisherd's `TemplatePick`): `template`, the aspect's
 * `wanted` one, `reason` (`aspect`, `unsupported`), `aspect` (`9:16`, `other`) and `why`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportTemplatePick".
 */
export interface ExportTemplatePick {
  aspect: string;
  reason: string;
  template: string;
  wanted: string;
  why: string;
}
/**
 * One of an export report's refusals or warnings, a whole error: `{code, message, details,
 * fix?, class?}` (each its own code's details; `class`, the server's wire stamp, #323 Task 3b,
 * reaches a refusal, never a `warnings` entry, and is optional for both).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReportError".
 */
export interface ReportError {
  class?: string | null;
  code: string;
  details?: unknown;
  fix?: string | null;
  message: string;
}
/**
 * `ASSET_HASH_MISSING` (arch D40): assets whose whole-file hash is not recorded yet.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetHashMissing".
 */
export interface AssetHashMissing {
  asset?: string | null;
  /**
   * The assets without a hash.
   */
  assets: string[];
  fix?: string | null;
  job?: string | null;
}
/**
 * `ASSET_IN_USE`: the asset, the items that use it (`clips` and `items`, the same list) and the font `pins` that name it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetInUse".
 */
export interface AssetInUse {
  asset?: string | null;
  /**
   * The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
   * `with_tx_id`): the transaction's `baseRev` and `txId`.
   */
  baseRev?: number | null;
  clips: string[];
  fix?: string | null;
  id: string;
  index?: number | null;
  items: string[];
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  line?: number | null;
  /**
   * fin-core's `apply.rs` `at_op`: the op of the transaction that failed; `fin`'s batch and apply relays add the `line` or edit `index`.
   */
  opIndex?: number | null;
  pins: string[];
  txId?: string | null;
}
/**
 * `ASSET_NOT_FOUND`: the asset (and its branch) a media call or job names; a probe's `path`; a placed workspace file's `path` with `reason: placementGone`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetNotFound".
 */
export interface AssetNotFound {
  asset?: string | null;
  branch?: string | null;
  fix?: string | null;
  index?: number | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `ASSET_ROOT_UNMAPPED` (arch D40): an asset location whose root (a library or linked folder,
 * by id) has no folder on this server: offline here until it is mapped or relinked.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetRootUnmapped".
 */
export interface AssetRootUnmapped {
  /**
   * The asset, when one is named.
   */
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  /**
   * The location's root as the record holds it (`fin_core`'s `AssetRoot`).
   */
  root: unknown;
}
/**
 * `ASSET_TOO_LARGE`: the file (`path`, `size`; a library's catalogued size, `reason:
 * catalogued`) is past the `max` of its `kind`; the browser's copy of `asset`. A plugin caller
 * gets no path (`plugins/scrub.ts`); the job relays add `job`, `asset` and `fix`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetTooLarge".
 */
export interface AssetTooLarge {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  max: number;
  path?: string | null;
  reason?: string | null;
  size?: number | null;
}
/**
 * `ASSET_TYPE_UNSUPPORTED`: a file not of a type Finisher adds (`path`, the `detected` type); an
 * `asset` of the wrong `kind` (null when unknown) for the call, or whose file lacks what it needs
 * (`reason`: `noVideo`; `negativeStart`, with its `firstPts`); a source without audio sends `{}`.
 * The job relays add `job`, `asset` and `fix`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetTypeUnsupported".
 */
export interface AssetTypeUnsupported {
  asset?: string | null;
  detected?: string | null;
  firstPts?: number | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `ASSET_UNREADABLE`: the file (`path`, dropped by `scrubPath` for an asset's caller) and why (`reason`, an I/O `cause`), or where an Ogg stream broke (`at`, `format`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetUnreadable".
 */
export interface AssetUnreadable {
  asset?: string | null;
  at?: number | null;
  cause?: string | null;
  fix?: string | null;
  format?: string | null;
  index?: number | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  /**
   * A media job's library file the opener could not read (`media/job_sources.rs` `open_library`).
   */
  library?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `ASSET_UPDATE_INVALID`: the `asset` and the `reason` (`kindChanged` with `kind` and `to`, `layoutChanged` and `frameRateChanged` with `from` and `to`, `streamsMissing` with `streams`, `fontPinned` with the pins' `keys` and the faces `missing`, `tooShort` with the length `needed` and `got`, the `items` and `transitions` past it, `slotsMissing` with the `slots` and `bySlot`, `sameContent` with the `fingerprint`, foreign `fields` of a `kind`). Built in `fin-core` (`ops/asset_update.rs` `refused`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetUpdateInvalid".
 */
export interface AssetUpdateInvalid {
  asset: string;
  /**
   * The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
   * `with_tx_id`): the transaction's `baseRev` and `txId`.
   */
  baseRev?: number | null;
  bySlot?: unknown;
  fields?: string[] | null;
  fingerprint?: string | null;
  fix?: string | null;
  from?: unknown;
  got?: unknown;
  index?: number | null;
  items?: unknown;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  keys?: string[] | null;
  kind?: string | null;
  line?: number | null;
  missing?: unknown;
  needed?: unknown;
  /**
   * fin-core's `apply.rs` `at_op`: the op of the transaction that failed; `fin`'s batch and apply relays add the `line` or edit `index`.
   */
  opIndex?: number | null;
  reason: string;
  slots?: unknown;
  /**
   * `streamsMissing`: the streams the new file lacks.
   */
  streams?: string[] | null;
  /**
   * `kindChanged`'s kind, or (`layoutChanged`, `frameRateChanged`) the new value of the fact
   * `reason` and `what` name, with the old one as `from`: any JSON, of that fact's type (as
   * `PLAN_MISMATCH`'s `expected`, Task 4c).
   */
  to?: unknown;
  transitions?: unknown;
  txId?: string | null;
  /**
   * `layoutChanged`: which fact (`ops/util/media_format.rs`).
   */
  what?: string | null;
}
/**
 * `AUDIO_EFFECT_UNAVAILABLE` (an export's mix, `render_audio_skips.rs`): the effects of kinds
 * this build does not know, as `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AudioEffectUnavailable".
 */
export interface AudioEffectUnavailable {
  asset?: string | null;
  fix?: string | null;
  items: ExportSkippedEffect[];
  job?: string | null;
}
/**
 * An audio effect the mixer skipped: the plan `item`, the `effect`'s id and its `kind`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportSkippedEffect".
 */
export interface ExportSkippedEffect {
  effect: string;
  item: string;
  kind: string;
}
/**
 * `AUDIO_NON_FINITE` (an export's warning, RENDER-8): `asset` answered `samples` NaN or
 * infinite samples, mixed as silence.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AudioNonFinite".
 */
export interface AudioNonFinite {
  asset: string;
  fix?: string | null;
  job?: string | null;
  samples: number;
}
/**
 * `AUDIO_STRETCH_EXTREME` (an export's warning): `item` plays at `speed`, outside the 1/4 to
 * 4 the time stretch does well.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AudioStretchExtreme".
 */
export interface AudioStretchExtreme {
  asset?: string | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  speed: string;
}
/**
 * `BASE_REV_AHEAD`: a rev past `head` of `branch`: a commit's `baseRev` or `seenRev` (with
 * the `field` it is in, and its `txId`), a subscription's `fromRev`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BaseRevAhead".
 */
export interface BaseRevAhead {
  asset?: string | null;
  baseRev?: number | null;
  branch: string;
  field?: string | null;
  fix?: string | null;
  fromRev?: number | null;
  head: number;
  job?: string | null;
  line?: number | null;
  seenRev?: number | null;
  txId?: string | null;
}
/**
 * `BINDINGS_MISMATCH` (`replay`): a record's bindings are not the ids its transaction
 * allocates; both are maps keyed by placeholder (any JSON: a closed type cannot declare a
 * map's keys).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BindingsMismatch".
 */
export interface BindingsMismatch {
  allocated: unknown;
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  recorded: unknown;
  segment?: string | null;
  seq?: number | null;
}
/**
 * `BIN_CYCLE` (`bin.move`): `parent` is `bin` or inside it; `path` the walk up from
 * `parent`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BinCycle".
 */
export interface BinCycle {
  asset?: string | null;
  baseRev?: number | null;
  bin: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  parent: string;
  path: string[];
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `BIN_NOT_EMPTY` (`bin.remove`): the assets and bins it holds.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BinNotEmpty".
 */
export interface BinNotEmpty {
  asset?: string | null;
  assets: string[];
  baseRev?: number | null;
  bin: string;
  bins: string[];
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `BRANCH_AMBIGUOUS` (`branch`): a branch name two active branches hold; `candidates` each
 * as `<name>#<id>`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchAmbiguous".
 */
export interface BranchAmbiguous {
  asset?: string | null;
  candidates: string[];
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  name: string;
}
/**
 * `BRANCH_ARCHIVED`: a write to archived branch `branch` (named `name`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchArchived".
 */
export interface BranchArchived {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  name: string;
}
/**
 * `BRANCH_IN_USE`: `branch` has the live writer session `sessionId`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchInUse".
 */
export interface BranchInUse {
  branch: string;
  sessionId: string;
}
/**
 * `BRANCH_NOT_ALLOWED`: as `BRANCH_PROTECTED`, for a branch outside the credential's list.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchNotAllowed".
 */
export interface BranchNotAllowed {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  name?: string | null;
  tag?: string | null;
}
/**
 * `BRANCH_NOT_FOUND`: no branch `branch` (with the active ones as `alternatives`, `fin`), or
 * one the import left `orphaned` (`reason`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchNotFound".
 */
export interface BranchNotFound {
  alternatives?: string[] | null;
  asset?: string | null;
  branch: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  reason?: string | null;
  source?: string | null;
}
/**
 * `BRANCH_PROTECTED`: the branch (its id; the store's guard adds its `name`), and the chain's
 * RPC `tag`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BranchProtected".
 */
export interface BranchProtected {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  name?: string | null;
  tag?: string | null;
}
/**
 * `BUDGET_EXCEEDED`: the `kind` of budget used up (`used` of `limit`); a budget card's
 * `approval`, what it `needed` and when the daily cap `clearsAt`; a child's carve over its
 * parent's (`session`, `scope`, `asked`, `remaining`); the money left to launch Claude Code with
 * (`sessionId`, `remaining`); a provider's own stop, with its turn facts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BudgetExceeded".
 */
export interface BudgetExceeded {
  approval?: string | null;
  asked?: number | null;
  clearsAt?: string | null;
  codexErrorInfo?: string | null;
  harness?: string | null;
  kind: string;
  limit?: number | null;
  needed?: BudgetNeeded | null;
  remaining?: number | null;
  scope?: string | null;
  session?: string | null;
  sessionId?: string | null;
  status?: number | null;
  subtype?: string | null;
  terminalReason?: string | null;
  used?: number | null;
}
/**
 * What a budget card needs added, per budget (`budget-card.ts`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "BudgetNeeded".
 */
export interface BudgetNeeded {
  moneyMicros?: number | null;
  tokens?: number | null;
  wallMs?: number | null;
}
/**
 * `CACHE_IO` (6B-1 plan Decision 12): the media or the analysis (`cache: analysis`) cache could
 * not take or keep an entry: its volume is full (`reason: full`, `freeBytes`, `neededBytes`),
 * its directory or index failed (`reason: io | index`), or it did not open. A frame feed's job
 * adds the `job`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CacheIo".
 */
export interface CacheIo {
  asset?: string | null;
  cache?: string | null;
  fix?: string | null;
  freeBytes?: number | null;
  job?: string | null;
  neededBytes?: number | null;
  reason: string;
}
/**
 * `CALL_LIMIT` (`jobs/calls.ts`): the host's reply to a worker with `limit` host calls already
 * open; a worker that fails its job with it passes it on.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CallLimit".
 */
export interface CallLimit {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  limit: number;
}
/**
 * `CALL_TOO_LARGE` (fin-jobs): a worker's host call of `method` too large for the envelope.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CallTooLarge".
 */
export interface CallTooLarge {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  method: string;
}
/**
 * `CANCELLED`: the server interrupted the request; `fin` adds the `txId` it was sent with.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "Cancelled".
 */
export interface Cancelled {
  asset?: string | null;
  detail?: unknown;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  txId?: string | null;
}
/**
 * `CAPTIONS_UNMEASURED`: captions without a layout. The preflight lists the `items`, their font
 * `keys` and each block (`captions`); a caption's skip names its `reason` (`fontMissing`,
 * `fontFetchFailed`, `fontUnpinned`, `noMeasurer`; `null` when the plan says none), `keys` and
 * item; a render frame's refusal adds `at`, `frame` and its skip rows as `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CaptionsUnmeasured".
 */
export interface CaptionsUnmeasured {
  asset?: string | null;
  at?: string | null;
  captions?: ExportUnmeasuredCaption[] | null;
  fix?: string | null;
  frame?: number | null;
  items?: ExportCaptionItem[] | null;
  job?: string | null;
  keys?: string[] | null;
  lines?: string[] | null;
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  refusals?: ReportError[] | null;
  warnings?: ReportError[] | null;
}
/**
 * A caption block the preflight found without a layout: its `item`, `reason` and font `keys`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportUnmeasuredCaption".
 */
export interface ExportUnmeasuredCaption {
  item: string;
  keys: string[];
  reason: string;
}
/**
 * One row of a refusal's `items`: a render frame's refusing skip (`{item, kind, code,
 * details}`, `details` the skip's own, any code's, so any JSON) or a preflight layer verdict
 * (`{code, item?, asset?}` with the verdict's details flattened: `reason`, `kind`, a
 * transition's `transition` and `transitionKind`, and a matte track's layer reported on its
 * reader, arch D47: the reader's `mask`, the `track`, the `source` layer and `via`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportSkipRow".
 */
export interface ExportSkipRow {
  asset?: string | null;
  code: string;
  details?: unknown;
  item?: string | null;
  kind?: string | null;
  mask?: string | null;
  reason?: string | null;
  source?: string | null;
  track?: string | null;
  transition?: string | null;
  transitionKind?: string | null;
  via?: MatteVia[] | null;
}
/**
 * A link of a nested track matte's issue (arch D47, the compositor's `source/mattes.rs`
 * `note`, outermost first): the `track` read, the `source` layer on it whose own mask (`mask`;
 * null when the link had none) read the next track.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MatteVia".
 */
export interface MatteVia {
  mask?: string | null;
  source: string;
  track: string;
}
/**
 * `CAPTION_OVERFLOW` (`captions::overflow`, at the end of a transaction): a caption laid out
 * from its pinned fonts in more lines than `maxLines` or wider than `maxWidth` px (null when
 * the style sets no width); `missing` the code points no face maps; `opIndex` the last op
 * that made the caption need a check.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CaptionOverflow".
 */
export interface CaptionOverflow {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  lines: number;
  maxLines: number;
  maxWidth?: number | null;
  missing: number[];
  opIndex: number;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
  width: number;
}
/**
 * `CAPTION_TOO_LONG` (`ops::util::caption`): a caption of more than `max` words.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CaptionTooLong".
 */
export interface CaptionTooLong {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  max: number;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
  words: number;
}
/**
 * `CATALOGUE_INVALID`: the model catalogue or `agents.models` is broken (the message says
 * where); `id`, the model entry, when one.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogueInvalid".
 */
export interface CatalogueInvalid {
  id?: string | null;
}
/**
 * `CATALOG_ARGS_INVALID`: the argument a catalog thread refused.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogArgsInvalid".
 */
export interface CatalogArgsInvalid {
  at: string;
}
/**
 * `CATALOG_ARG_NOT_CLONEABLE`: where in the arguments, and what is not plain data.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogArgNotCloneable".
 */
export interface CatalogArgNotCloneable {
  at: string;
  type: string;
}
/**
 * `CATALOG_EXTENSION_UNKNOWN`: the extension asked for.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogExtensionUnknown".
 */
export interface CatalogExtensionUnknown {
  ext: string;
}
/**
 * `CATALOG_NOT_OPEN`: the library whose catalog is not open (a search's).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogNotOpen".
 */
export interface CatalogNotOpen {
  library?: string | null;
}
/**
 * `CATALOG_OP_FAILED`: what failed in the thread (`cause`) and SQLite's primary code; none for an asynchronous call.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogOpFailed".
 */
export interface CatalogOpFailed {
  cause?: string | null;
  sqlite?: number | null;
}
/**
 * `CATALOG_OP_UNKNOWN`: the method, or an extension's (`ext`) `query` or `op`, the thread does not have.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogOpUnknown".
 */
export interface CatalogOpUnknown {
  ext?: string | null;
  method?: string | null;
  op?: string | null;
  query?: string | null;
}
/**
 * `CATALOG_RESULT_NOT_CLONEABLE`: why the result is not plain data.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogResultNotCloneable".
 */
export interface CatalogResultNotCloneable {
  cause: string;
}
/**
 * `CATALOG_TEST_FAULT`: the transaction the test hook failed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogTestFault".
 */
export interface CatalogTestFault {
  transaction: number;
}
/**
 * `CATALOG_THREAD_EXITED`: the thread's exit code.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogThreadExited".
 */
export interface CatalogThreadExited {
  exitCode: number;
}
/**
 * `CATALOG_THREAD_FAILED`: the thread's error.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogThreadFailed".
 */
export interface CatalogThreadFailed {
  cause: string;
}
/**
 * `CATALOG_TOO_NEW`: the catalog extensions written by a newer build (`[{ext, version, …}]`); none as a `library.status` warning.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CatalogTooNew".
 */
export interface CatalogTooNew {
  extensions?: unknown;
}
/**
 * `CHECKPOINT_TOO_LARGE` (fin-jobs): a checkpoint of `bytes` JSON over 256 KiB (`{}` for any
 * other failure to send it).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CheckpointTooLarge".
 */
export interface CheckpointTooLarge {
  asset?: string | null;
  bytes?: number | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `CLIP_EMPTY` (`ops::util::check`): an item with no positive duration (`clip` and `item`
 * both name it).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ClipEmpty".
 */
export interface ClipEmpty {
  asset?: string | null;
  baseRev?: number | null;
  clip: string;
  duration: Rational;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  txId?: string | null;
}
/**
 * `CLIP_NEGATIVE` (`ops::util::check`): an item starting, or reading its source, before 0.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ClipNegative".
 */
export interface ClipNegative {
  asset?: string | null;
  baseRev?: number | null;
  clip: string;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  sourceIn: Rational;
  start: Rational;
  track: string;
  txId?: string | null;
}
/**
 * `CLIP_OVERLAP` (`ops::util::check`): two items of a track overlap.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ClipOverlap".
 */
export interface ClipOverlap {
  asset?: string | null;
  baseRev?: number | null;
  /**
   * The two items, in track order.
   */
  clips: string[];
  /**
   * Exact rational seconds in canonical form: "n/d" in lowest terms with d > 1, or "n" when d is 1; no leading zeros, no "+", no "-0". The pattern checks the shape; lowest terms is checked by the parser.
   */
  end: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  /**
   * Exact rational seconds in canonical form: "n/d" in lowest terms with d > 1, or "n" when d is 1; no leading zeros, no "+", no "-0". The pattern checks the shape; lowest terms is checked by the parser.
   */
  start: string;
  track: string;
  txId?: string | null;
}
/**
 * `CLOCK_SUSPECT`: the clock (`now`) and the last refresh, in unix ms.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ClockSuspect".
 */
export interface ClockSuspect {
  lastRefreshAt: number;
  now: number;
}
/**
 * `CODEC_UNAVAILABLE` (spec §17): no decoder or encoder here for a stream, or a policy refuses
 * one. The registry names the `codec`, `direction` and `os`; a backend adds itself (`backend`)
 * and why (`reason`: `channels`, `rate`, `bitrate`, `profile`, `bitDepth`, `chroma`, `size`,
 * `refScaling`, `session`, `dolbyVisionProfile5`, a policy's `gpuForDistributed` with its
 * `purpose` and vendor `class` …) with the stream's own facts, the OS codecs their `status` or
 * `hresult`. `profile` is VP9's or AV1's number, or AAC's (`he-aac`) or a DXVA profile's name;
 * `guidance` is a guidance row's code from `fin-codecs` (`mediaFeaturePack`) and the caps
 * report's rows (`{code, batch?, fix}`) from `finisherd`'s proxies: so both any JSON. The
 * browser preview names the `fourcc` it does not decode (`where: client`); `asset.reprobe
 * --deep` the `asset` and the deep probe's `failure` (a whole error, or null); an export's
 * preflight the first `asset` and every source as `assets` beside its other `refusals` and
 * `warnings`. Some sites send `{}`. Relayed as the module docs say.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CodecUnavailable".
 */
export interface CodecUnavailable {
  applied?: number | null;
  asset?: string | null;
  assets?: UndecodedSource[] | null;
  at?: string | null;
  backend?: string | null;
  bitDepth?: number | null;
  bitrate?: number | null;
  channelConfiguration?: number | null;
  channels?: number | null;
  class?: string | null;
  codec?: string | null;
  config?: string | null;
  direction?: string | null;
  during?: string | null;
  failure?: unknown;
  family?: number | null;
  file?: string | null;
  /**
   * The worker's fix (`job_error`), or the Linux AAC decoder's `codecPlugin`.
   */
  fix?: string | null;
  format?: string | null;
  fourcc?: string | null;
  frame?: number | null;
  guidance?: unknown;
  height?: number | null;
  hresult?: number | null;
  index?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  /**
   * `fin render --check`'s lines for every refusal and warning (`commands/render.rs` `checked`).
   */
  lines?: string[] | null;
  message?: string | null;
  monochrome?: boolean | null;
  objectType?: number | null;
  os?: string | null;
  outputLayout?: number | null;
  path?: string | null;
  /**
   * The template `fin render --check` picked (`commands/render.rs` `checked`).
   */
  picked?: ExportTemplatePick | null;
  profile?: unknown;
  purpose?: string | null;
  rate?: number | null;
  reason?: string | null;
  refHeight?: number | null;
  refWidth?: number | null;
  /**
   * The preflight's refusals and warnings: whole errors, any code's.
   */
  refusals?: ReportError[] | null;
  shift?: number[] | null;
  status?: number | null;
  /**
   * The browser preview names the proxy `tier` and the frame `index` too.
   */
  tier?: string | null;
  warnings?: ReportError[] | null;
  where?: string | null;
  width?: number | null;
}
/**
 * A source track nothing here decodes, in an export's preflight (`CODEC_UNAVAILABLE.assets`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UndecodedSource".
 */
export interface UndecodedSource {
  asset: string;
  codec?: string | null;
  direction?: string | null;
  probeError?: string | null;
  /**
   * `probe`: the original's shallow probe failed (the preflight's `codecs`), with its code.
   */
  reason?: string | null;
  track?: string | null;
}
/**
 * One refusing skip of the frame an export's render failed on (the failure's `items`): the
 * item, its kind, the skip's code and that code's own details (any code's: any JSON object).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SkipOfFrame".
 */
export interface SkipOfFrame {
  code: string;
  details: unknown;
  item: string;
  kind: string;
}
/**
 * `COLOUR_PROFILE_UNSUPPORTED` (a warning, `fin-graphics`): an image whose colour profile is
 * neither sRGB nor Display P3, drawn as sRGB: why (`reason`), the image `format`, and a PNG's
 * colour `chunk`. Drawn in an export, it gains the decode's `message`, the layer `item` and
 * the time `at`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ColourProfileUnsupported".
 */
export interface ColourProfileUnsupported {
  asset?: string | null;
  at?: string | null;
  chunk?: string | null;
  fix?: string | null;
  format: string;
  item?: string | null;
  /**
   * An export preflight's layer verdicts of this code (`export/preflight/items.rs`).
   */
  items?: ExportSkipRow[] | null;
  job?: string | null;
  message?: string | null;
  reason: string;
}
/**
 * `COMMAND_RETIRED` (arch D54, #325): a retired command alias, on the command line, in a
 * `batch` line or in an `apply` edit (there inside `APPLY_INVALID`), or a retired alias of a
 * plugin command in `plugin.command.run` (#727; `command` and `use` its full
 * `plugin:<id>/<command>` names).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CommandRetired".
 */
export interface CommandRetired {
  /**
   * The retired alias as written.
   */
  command: string;
  /**
   * The `batch` line that named it (1-based). In `apply` the error sits inside
   * `APPLY_INVALID` as `{command, use}`, the edit at `APPLY_INVALID.details.index`.
   */
  line?: number | null;
  /**
   * The command's current name.
   */
  use: string;
}
/**
 * `CONFIRMATION_REQUIRED`: a change only a person may confirm, at the console or in the app
 * (`where`), refused for `reason` (`missing`, `wrong`, `expired`; the console's own
 * `cancelled`, `mismatch`, `uacDeclined`, `devManifestChanging`); `tag` the RPC or flag.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ConfirmationRequired".
 */
export interface ConfirmationRequired {
  reason: string;
  tag?: string | null;
  where?: string | null;
}
/**
 * `CONFLICT`.
 * - A rebase, merge, pick or revert (`rebase::Conflicts`): the first conflict's `reason`,
 *   `opIndex`, `againstTx` (null at the head) and `txId`, and every conflict as `conflicts`
 *   (`rebase::Conflict`s, any JSON: each one's `details` are its refusal's own); `fin merge`
 *   pages them (`conflictsTotal`, `conflictsFrom`, `conflictsNext`, `commands/refusal.rs`),
 *   a `seenRev` write adds the window it was read in (`seen`, fin-store `seen_window`) and
 *   `fin` one line per conflict naming the change since (`lines`, `commands/fixes.rs`
 *   `seen_conflict_then`), and an undo or redo the `author` and `branch` whose stack it looked at (`fin`
 *   `commands/history.rs`).
 * - `reason: headMoved`: the head is `head`, not the `expected` rev (or `expectHead`).
 *   `branchMerged`: the `branch` was merged. `TIMELINE_GONE`: `timeline` read at `rev` is not
 *   on the `head`. `contentMismatch`: a placed file at `path` holds other bytes.
 *   `assetEdited`: `asset` changed while it was relinked. `droppedByOther`: review item
 *   `itemId`'s `txId` was dropped by `droppedBy` in `dropTx`.
 * - An agent's call: `decisionLate` (`late`, the `rule`), `targetChanged`,
 *   `targetMoved`, `fileInUse` (`path`); a rollback that is `notReversible` (`why`,
 *   `branch`, the undo `tx`, `afterSeq`, the units it `got`).
 * - An agent session's rollback that stopped on a `branch` (the agent's `rollback.ts`, beside
 *   the failure's own details): its `sessionId`, the run it rolled back to (`toRun`), the
 *   branches `redone`, and for a restore that failed part way `partial`, `redoFailed` and the
 *   units still `undone`.
 * - A plugin command's commit (`fin`'s `plugin_cmd`): its `name`, the `rev` it saw and the
 *   `ops` it proposed (any JSON), beside the store's details.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ConflictDetails".
 */
export interface ConflictDetails {
  afterSeq?: number | null;
  againstTx?: string | null;
  asset?: string | null;
  author?: string | null;
  baseRev?: number | null;
  branch?: string | null;
  conflicts?: unknown;
  conflictsFrom?: number | null;
  conflictsNext?: string | null;
  conflictsTotal?: number | null;
  dropTx?: string | null;
  droppedBy?: string | null;
  expectHead?: number | null;
  expected?: number | null;
  fix?: string | null;
  got?: string[] | null;
  head?: number | null;
  itemId?: string | null;
  job?: string | null;
  late?: string | null;
  line?: number | null;
  lines?: string[] | null;
  name?: string | null;
  opIndex?: number | null;
  ops?: unknown;
  partial?: boolean | null;
  path?: string | null;
  reason?: string | null;
  redoFailed?: RedoFailed[] | null;
  redone?: string[] | null;
  rev?: number | null;
  rule?: string | null;
  seen?: unknown;
  sessionId?: string | null;
  timeline?: string | null;
  toRun?: number | null;
  tx?: string | null;
  txId?: string | null;
  undone?: string[] | null;
  why?: string | null;
}
/**
 * A branch an agent's rollback could not restore (`redoFailed`): the code its redo failed with.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RedoFailed".
 */
export interface RedoFailed {
  branch: string;
  code: string;
}
/**
 * `CONSENT_UI_ONLY`: the RPC `tag`, the consent `purpose` and `value` refused, the `principal`
 * kind and `where` a person answers it (`app`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ConsentUiOnly".
 */
export interface ConsentUiOnly {
  principal: string;
  purpose: string;
  tag: string;
  value: string;
  where: string;
}
/**
 * `CONSOLE_NEEDS_TTY` (the server's console): `command` needs an interactive terminal, or
 * this terminal cannot hide a typed secret (`reason: noSecretPrompt`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ConsoleNeedsTty".
 */
export interface ConsoleNeedsTty {
  command?: string | null;
  reason?: string | null;
}
/**
 * `CONTROL_DB_BUSY`: the lock's message (`cause`), or the agent session whose write waited.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ControlDbBusy".
 */
export interface ControlDbBusy {
  cause?: string | null;
  sessionId?: string | null;
}
/**
 * `CONTROL_DB_TOO_NEW`: the migration chains this build cannot read, or a schema's `cause`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ControlDbTooNew".
 */
export interface ControlDbTooNew {
  cause?: string | null;
  /**
   * `[{chain, minReaderVersion, readerVersion}]` (`control/db.ts` `planMigrations`).
   */
  chains?: unknown;
}
/**
 * `COPYLEFT_NOT_ACCEPTED` (8A Task 9b): a plan approved without accepting its copyleft
 * licence (`spdx`): the manifest's own, or (plan 8H Task 27) the codec `backend` whose licence
 * made the plan copyleft.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CopyleftNotAccepted".
 */
export interface CopyleftNotAccepted {
  backend?: string | null;
  spdx: string;
}
/**
 * `CREDENTIAL_EXPIRED`: the credential's (or agent session's) `id`; none from the handshake.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CredentialExpired".
 */
export interface CredentialExpired {
  id?: string | null;
}
/**
 * `CREDENTIAL_LIMIT`: the most live credentials the server keeps.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CredentialLimit".
 */
export interface CredentialLimit {
  max: number;
}
/**
 * `CREDENTIAL_REVOKED`: the credential's `id`, or a job's caller as `kind:id` (`credential`),
 * or the `principal` kind a plugin acts for; none from the store's guard or the handshake.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CredentialRevoked".
 */
export interface CredentialRevoked {
  asset?: string | null;
  credential?: string | null;
  fix?: string | null;
  id?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  principal?: string | null;
}
/**
 * `CURSOR_INVALID`: what in the cursor does not belong to the query (`at`); none for a cursor the server never gave.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CursorInvalid".
 */
export interface CursorInvalid {
  at?: string | null;
}
/**
 * `CUSTOMISE_EDITED` (a status warning, fc §4.2): guarded `keys` of `layer` (or its `@local`
 * agent-facing definitions) changed other than through `customise.set`; it clears when a person
 * acknowledges it (`customise.ack`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseEdited".
 */
export interface CustomiseEdited {
  keys: string[];
  layer: CustomiseLayer;
}
/**
 * `CUSTOMISE_KEY_UNKNOWN` (fc §4.3): `customise.set` named a `key` the kernel key table does not
 * hold (on read, a newer server's key is listed `ignored` instead).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseKeyUnknown".
 */
export interface CustomiseKeyUnknown {
  key: string;
}
/**
 * `CUSTOMISE_LOCKED` (fc §4.3): `managed` fixes `key`, so no layer below it may set it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseLocked".
 */
export interface CustomiseLocked {
  by: CustomiseLockedBy;
  key: string;
}
/**
 * `CUSTOMISE_NOT_PROJECT_SETTABLE` (fc §4.3): `key` is not `projectSettable`, so neither the
 * `project` nor the `local` layer may set it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseNotProjectSettable".
 */
export interface CustomiseNotProjectSettable {
  key: string;
}
/**
 * `CUSTOMISE_VALUE_TOO_LARGE` (sub-project 9 Task 46): the value sent for the personal `key` is
 * `size` bytes as JSON indented by two spaces, more than the `max` its key holds; nothing was
 * written.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CustomiseValueTooLarge".
 */
export interface CustomiseValueTooLarge {
  key: string;
  max: number;
  size: number;
}
/**
 * `DB_CORRUPT`: the database at `path` is damaged (`problem`) and nothing rebuilds it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DbCorrupt".
 */
export interface DbCorrupt {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  path: string;
  problem: string;
}
/**
 * `DB_ERROR`: the database or what it stores is not as written: an SQLite or decode error
 * (`{}`), a chain of links that loops or runs past `max` (`reason`, `txId`, `at`), a branch
 * index that loops (`loop`) or has a gap (`seq` expected, `found` or null), a branch with no
 * snapshot (`reason`, `seq`), a lost connection (`reason: DISCONNECTED`), a custom `folder`
 * with no lease authority.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DbError".
 */
export interface DbError {
  asset?: string | null;
  at?: string | null;
  branch?: string | null;
  fix?: string | null;
  folder?: string | null;
  found?: number | null;
  job?: string | null;
  line?: number | null;
  loop?: string | null;
  max?: number | null;
  reason?: string | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `DB_IN_USE`: another process holds the database's `lock` file.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DbInUse".
 */
export interface DbInUse {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  lock: string;
}
/**
 * `DB_TOO_NEW`: the database at `path` is at `dbVersion`, read from `minReaderVersion` on;
 * this code reads `supported`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DbTooNew".
 */
export interface DbTooNew {
  asset?: string | null;
  dbVersion: number;
  fix?: string | null;
  job?: string | null;
  minReaderVersion: number;
  path: string;
  supported: number;
}
/**
 * `DECODER_HUNG` (`fin-codecs` `session_decode.rs`): the hardware `backend` that stopped
 * answering twice, or with no fallback left, and its `adapter` (`null` when none is known).
 * An export's refusal adds the module's frame keys.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DecoderHung".
 */
export interface DecoderHung {
  adapter?: CodecAdapter | null;
  asset?: string | null;
  at?: string | null;
  backend: string;
  fix?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  message?: string | null;
}
/**
 * A GPU by numeric ids only (`fin-media`'s `AdapterId`): never a name or a driver string.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CodecAdapter".
 */
export interface CodecAdapter {
  deviceId: number;
  driverMajor?: number | null;
  vendorId: number;
}
/**
 * `DECODE_FAILED`: a video or audio decoder failed (`fin-codecs`), or the encoder quality
 * check could not read its stream back. Each backend names its own facts: the `backend`; the
 * packet (`frame`, `packet`) and the OS's or library's status (`hresult`, Media Foundation's;
 * `status`, Apple's and libopus's; `error`, dav1d's and libvpx's with its `name` and `detail`;
 * `hr` and the failed `call`, D3D11VA's); `reason` (`pixelFormat` with the buffer's `format`,
 * `maxPixels` / `size` with `pixels`, `width`, `height`, `maxPixels`, `bufferBytes`,
 * `missingReference` with its `slot`, `afterCorrupt`, `asyncMft`, `bufferTooSmall` with the
 * `buffer`'s `bytes` and `size`, `bitstream`, `panic`, or libopus's error text); a surface's
 * (`surface`, `count`, `asked`, `got`, `pitch`, `rows`, `bytes`); an audio decoder's `codec`,
 * `direction`, `during`, `channels` and `rate`. D3D11VA's guards add the texture array's
 * (`count`, `max`, `arrayWidth`, `arrayHeight`) and its decoder configs' (`config`, `configs`),
 * the staging texture's (`staging`, `extent`, `lumaRows`, `chromaRows`, `row`) and a VP9
 * frame's `headers`; the browser preview its `tier`, `index` and `where: client`. Some sites
 * send no details. An export's refusal, and an export's audio mix (`asset`), add the module's
 * frame keys.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DecodeFailed".
 */
export interface DecodeFailed {
  arrayHeight?: number | null;
  arrayWidth?: number | null;
  asked?: number | null;
  asset?: string | null;
  at?: string | null;
  backend?: string | null;
  buffer?: string | null;
  bufferBytes?: number | null;
  bytes?: number | null;
  call?: string | null;
  channels?: number | null;
  chromaRows?: number | null;
  codec?: string | null;
  config?: number | null;
  configs?: number | null;
  count?: number | null;
  detail?: string | null;
  direction?: string | null;
  during?: string | null;
  error?: number | null;
  /**
   * A mapped staging texture's bytes (`extent`: what its layout needs; `bytes`: what it holds), and its rows: `lumaRows` and `chromaRows` held, each `row` bytes long (the first luma row's).
   */
  extent?: number | null;
  fix?: string | null;
  /**
   * A fourcc.
   */
  format?: string | null;
  frame?: number | null;
  got?: number | null;
  /**
   * A VP9 frame's headers' declared bytes, past the frame's own `bytes`.
   */
  headers?: number | null;
  height?: number | null;
  hr?: string | null;
  hresult?: number | null;
  index?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  lumaRows?: number | null;
  /**
   * D3D11VA's texture-array guards: the most slices a texture array has (`max`), the coded size the array holds (`arrayWidth`, `arrayHeight`; `width` and `height` are the picture's), and a decoder config's index (`config`) past the `configs` the device listed.
   */
  max?: number | null;
  maxPixels?: number | null;
  message?: string | null;
  name?: string | null;
  packet?: number | null;
  pitch?: number | null;
  pixels?: number | null;
  rate?: number | null;
  reason?: string | null;
  row?: number | null;
  rows?: number | null;
  size?: number | null;
  slot?: number | null;
  /**
   * The staging texture's state (`Empty`, `Copying(n)`, `Copied(n)`), when a read of a surface found no completed copy of it.
   */
  staging?: string | null;
  status?: number | null;
  surface?: number | null;
  /**
   * The browser preview's (`where: client`): the proxy's `tier` and the frame's `index`.
   */
  tier?: string | null;
  where?: string | null;
  width?: number | null;
}
/**
 * `DEPTH_EXCEEDED`: a spawn past a limit (`kind`: `depth`, `live`, `children`), its `max`, and
 * the count that reached it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DepthExceeded".
 */
export interface DepthExceeded {
  children?: number | null;
  depth?: number | null;
  kind: string;
  live?: number | null;
  max: number;
  role?: string | null;
  rootSession?: string | null;
}
/**
 * `DEVICE_LIMIT`: the most live devices a server pairs.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DeviceLimit".
 */
export interface DeviceLimit {
  limit: number;
}
/**
 * `DEVICE_TAG_COLLISION`: the id `tag` two devices claimed, and their hashes (a `project.status` warning).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DeviceTagCollision".
 */
export interface DeviceTagCollision {
  asset?: string | null;
  devices: string[];
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  tag: string;
}
/**
 * `DIR_EMPTY_SUSPECT`: (a `library.status` warning) the directory that listed empty.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DirEmptySuspect".
 */
export interface DirEmptySuspect {
  asset?: string | null;
  dir?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
}
/**
 * `DPOP_INVALID`: why the proof did not hold (`missing`, `jkt`, `badSignature` …).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DpopInvalid".
 */
export interface DpopInvalid {
  reason: string;
}
/**
 * `DPOP_NONCE`: why the proof needs the server's current nonce.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DpopNonce".
 */
export interface DpopNonce {
  reason: string;
}
/**
 * `DUPLICATE_ID`: an id that exists already (an entity, an allocated id), one a restore
 * brings back twice, a key listed twice for a `path`, or a key or effect `item` holds.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DuplicateId".
 */
export interface DuplicateId {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  id: string;
  item?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  path?: string | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `DUPLICATE_PLACEHOLDER` (`ops`): a placeholder bound twice in one transaction.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DuplicatePlaceholder".
 */
export interface DuplicatePlaceholder {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  placeholder: string;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `EDIT_TOO_NEW` (#720, owner ruling option 1): one edit of a client one additive model step
 * ahead that the server's strict read cannot read (an op or key of the newer step). Per edit, not
 * final: the client stays writable, and its edits that use nothing new are committed at the
 * server's version. The fix is to update the server.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EditTooNew".
 */
export interface EditTooNew {
  asset?: string | null;
  /**
   * The model schema the client wrote the edit at.
   */
  clientSchema: number;
  fix?: string | null;
  job?: string | null;
  /**
   * The key the server's strict read did not read, or, for an edit that failed at apply,
   * the parameter path (or effect kind) the server has no spec for.
   */
  key?: string | null;
  /**
   * The op the server cannot read, or the op holding the key it cannot read.
   */
  op?: string | null;
  /**
   * The model schema the server runs.
   */
  serverSchema: number;
}
/**
 * `ENCODER_HUNG` (`fin-codecs` `hung.rs`): the `backend` that stopped producing output twice
 * in one job, or with no other encoder left, and its `adapter` (`null` for a software
 * encoder or none bound).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EncoderHung".
 */
export interface EncoderHung {
  adapter?: CodecAdapter | null;
  asset?: string | null;
  backend: string;
  fix?: string | null;
  job?: string | null;
}
/**
 * `ENGINE_BUSY`: the long call that has the store, and since when (unix ms).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EngineBusy".
 */
export interface EngineBusy {
  operation: string;
  sinceMs: number;
}
/**
 * `ENGINE_CLOSED`: why (`closed`, `panicked`, …) and the project the stream was on.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EngineClosed".
 */
export interface EngineClosed {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  projectId?: string | null;
  reason: string;
}
/**
 * `EVENT_INVALID`: the kind (`kv` its version), and the `source` it may not come from.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EventInvalid".
 */
export interface EventInvalid {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  kind?: string | null;
  kv?: number | null;
  source?: string | null;
}
/**
 * `EVENT_KIND_UNKNOWN`: the kind and its version (`kv`) asked for.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EventKindUnknown".
 */
export interface EventKindUnknown {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  kind?: string | null;
  kv?: number | null;
}
/**
 * `EVENT_TOO_LARGE`: the kind, and (the journal's) the payload's `bytes`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EventTooLarge".
 */
export interface EventTooLarge {
  bytes?: number | null;
  kind: string;
}
/**
 * `EXPORT_ASPECT_FIT` (a warning, `fit::aspect_fit_warning`): the `timeline` (`[w, h]`) is
 * fitted into the `template`'s `frame` at `viewport`, on black bars.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportAspectFit".
 */
export interface ExportAspectFit {
  asset?: string | null;
  fix?: string | null;
  /**
   * @minItems 2
   * @maxItems 2
   */
  frame: [number, number];
  job?: string | null;
  template: string;
  /**
   * @minItems 2
   * @maxItems 2
   */
  timeline: [number, number];
  viewport: ExportViewport;
}
/**
 * Where the timeline's picture sits inside the template's frame (pixels).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportViewport".
 */
export interface ExportViewport {
  height: number;
  width: number;
  x: number;
  y: number;
}
/**
 * `EXPORT_DESTINATION`: a look's or an export's destination it may not write. The preflight
 * names every problem (`reasons`; `reason` the first: `exists`, `protected`, `notWritable`,
 * `name`, `space` with the `space` rows) and the `file`; the commit (`media.render.ts`) one
 * `reason` and the `file`; a look's frames folder `dir` with the guard's `reason` (or an errno),
 * or `reason: framesWithheld` with the agent's `session` or the unverified peer's `cause`; a file
 * command's export (8L Task 6) a `reason` and the `file`, `changed` when a re-run cannot prove
 * the file placed is still this job's, `linkedFolder` for a link in agent-writable space on the
 * way, `shortName` with the `dir` named by a Windows 8.3 short name.
 * `file` and `dir` are locations a plugin caller does not see (`plugins/scrub.ts`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportDestination".
 */
export interface ExportDestination {
  asset?: string | null;
  cause?: string | null;
  dir?: string | null;
  file?: ExportFileRef | null;
  fix?: string | null;
  job?: string | null;
  lines?: string[] | null;
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  reasons?: string[] | null;
  /**
   * The preflight's refusals, whole errors (each its own code's details; the wire's `class`).
   */
  refusals?: ReportError[] | null;
  session?: string | null;
  space?: ExportSpaceShort[] | null;
  /**
   * The preflight's warnings, whole errors.
   */
  warnings?: ReportError[] | null;
}
/**
 * An export's destination as reports name it (`fin_media::jobs::ExportFile`): a file name
 * when `external`, else the project-relative `path`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportFileRef".
 */
export interface ExportFileRef {
  external: boolean;
  name?: string | null;
  path?: string | null;
}
/**
 * A volume without room for the export (`destination` or `serverData`): its `free` bytes and
 * the bytes `needed`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportSpaceShort".
 */
export interface ExportSpaceShort {
  free: number;
  needed: number;
  volume: string;
}
/**
 * `EXPORT_QUALITY_LOW` (a warning, `render_verify.rs`): `what: video`, a sampled `frame`
 * decoding below T5 (`psnr` in dB, absent or `null` for identical planes; `ssim`), or `what:
 * loudness`, the exported audio `lu` LU from the mix.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportQualityLow".
 */
export interface ExportQualityLow {
  asset?: string | null;
  fix?: string | null;
  frame?: number | null;
  job?: string | null;
  lu?: number | null;
  psnr?: number | null;
  ssim?: number | null;
  what: string;
}
/**
 * `EXPORT_TEMPLATE_UNSUPPORTED`: no allowed encoder here produces the `template`, or its output
 * cannot be encoded. `reason` (`encoder`, `softwareOnly`, `size`, `level`, `codec`) and every
 * problem in `missing`; `offer: av1-web` when that template is the way out; a `size` out of
 * bounds or without an H.264 level (`bps`), the level it `needs` past what the `backends`
 * signal, the template's field `path` (a JSON pointer) for a codec no export produces.
 * finisherd adds `checking: true` while a hardware encoder's quality check runs.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportTemplateUnsupported".
 */
export interface ExportTemplateUnsupported {
  asset?: string | null;
  backends?: string[] | null;
  bps?: number | null;
  checking?: boolean | null;
  fix?: string | null;
  job?: string | null;
  lines?: string[] | null;
  missing?: ExportEncodeGap[] | null;
  needs?: number | null;
  offer?: string | null;
  path?: string | null;
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  refusals?: ReportError[] | null;
  /**
   * @minItems 2
   * @maxItems 2
   */
  size?: [number, number] | null;
  template?: string | null;
  warnings?: ReportError[] | null;
}
/**
 * One problem of `EXPORT_TEMPLATE_UNSUPPORTED`: the `codec` (`direction: encode`) and why
 * (`reason`: `encoder`, `softwareOnly`, `notQualified`, `bitrate`, `size`, `level`, `codec`,
 * a policy's), with the template's `profile`, the `guidance` codes and their `batch`, the
 * `bitrate` past the encoders' and the highest H.264 `level` (`level_idc`) one signals.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportEncodeGap".
 */
export interface ExportEncodeGap {
  batch?: string | null;
  bitrate?: number | null;
  codec: string;
  direction: string;
  guidance?: string[] | null;
  level?: number | null;
  profile?: string | null;
  reason: string;
}
/**
 * `FILE_CHANGED`: the file is not the content asked for: the fingerprint `expected` and the `actual` one (the probe worker's `path`), or a binding's `reason: changed`; a media job's opener names the file's `library`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileChanged".
 */
export interface FileChanged {
  actual?: string | null;
  asset?: string | null;
  expected?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  /**
   * A media job's library file the opener found changed (`media/job_sources.rs` `open_library`).
   */
  library?: string | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `FILE_CLOUD_ONLY`: a placeholder whose data is not on this machine. A media job's opener names
 * the file's `library` (`media/job_sources.rs` `open_library`); `asset.probe`'s own refusal
 * sends none.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileCloudOnly".
 */
export interface FileCloudOnly {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  library?: string | null;
}
/**
 * `FILE_INPUT_TOO_LARGE` (8L Decision 4): an input file over the host's limit (2 GiB).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileInputTooLarge".
 */
export interface FileInputTooLarge {
  /**
   * The limit, in bytes.
   */
  max: number;
}
/**
 * `FILE_NOT_FOUND`: a library file that is gone (`reason`: `gone`, a binding's why, `unmapped` with the worker's `fix`), with its `library`; the catalog's `fp` or `dir` (`null` when the request named none).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileNotFound".
 */
export interface FileNotFound {
  asset?: string | null;
  dir?: string | null;
  fix?: string | null;
  fp?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  library?: string | null;
  reason?: string | null;
}
/**
 * `FILE_NOT_LISTED`: a library job's item has no line in the batch file. Raised with no details
 * of its own; a job's error carries the job relays' keys (`jobs/lifecycle.rs`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileNotListed".
 */
export interface FileNotListed {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `FILE_OUTPUT_INVALID` (8L Decision 6): an export's output in `out/` that the host refuses
 * after the plugin exited; nothing of the export is placed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileOutputInvalid".
 */
export interface FileOutputInvalid {
  asset?: string | null;
  /**
   * The output's name as the plugin declared it (a plain name, never a server path), or
   * `#<index>` (its 0-based place in the answer's `files`) when the name fails the grammar
   * (reason `name`): such a name is never echoed.
   */
  file: string;
  fix?: string | null;
  /**
   * Relayed when a job ends with this code (its id, the asset it stood on, the fix).
   */
  job?: string | null;
  /**
   * Why (Tasks 2, 6): `name` (not `[A-Za-z0-9._-]{1,128}`), `extension` (no declared
   * `produces` type has it), `missing` (declared but not in `out/`), `link` (a link at any
   * component, `fin-shm` rule 1), `notRegular` (not a regular file), `linked` (more than one
   * link), `size` (not the declared bytes), `undeclared` (in `out/` but not declared; a name
   * that is not plain is `#out`), `changed` (its bytes changed while it was placed), `tooMany` (over 16 files), `tooLarge` (over 1 GiB
   * together), `duplicate` (declared twice).
   */
  reason: string;
}
/**
 * `FILE_TOO_LARGE`: the file at `path` passes its `limit` (bytes); `size`, its size when known.
 * `fin-probe`'s read is linked by the workers, so the job relays' `job`, `asset` and `fix` too.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileTooLarge".
 */
export interface FileTooLarge {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  limit: number;
  path: string;
  size?: number | null;
}
/**
 * `FILE_TYPE_REFUSED` (8L Decision 4): an import's or a publish's input whose extension maps to
 * none of the command's `accepts` (the host's media-type table, `fin-plugin-api::media_types`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FileTypeRefused".
 */
export interface FileTypeRefused {
  /**
   * The command's `accepts`, as declared.
   */
  accepts: string[];
  asset?: string | null;
  fix?: string | null;
  /**
   * Relayed when a job ends with this code (its id, the asset it stood on, the fix).
   */
  job?: string | null;
}
/**
 * `FONTS_DAMAGED`: the error that made the cache or catalog unusable, whole.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontsDamaged".
 */
export interface FontsDamaged {
  error: unknown;
}
/**
 * `FONT_CATALOG_INVALID` (`fin-fonts`): a catalog breaking gate `rule` at JSON pointer
 * `path` (empty for the whole catalog); a pack's entry `id` or `family` the catalog has.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontCatalogInvalid".
 */
export interface FontCatalogInvalid {
  asset?: string | null;
  family?: string | null;
  fix?: string | null;
  id?: string | null;
  job?: string | null;
  path: string;
  rule: string;
}
/**
 * `FONT_FETCH_FAILED`: why (`reason`), the font (`key`, catalog `entry` and `style`), the file's
 * `sha256` (a mismatch's `got`), and when a retry is due (`retryAt`, unix ms).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontFetchFailed".
 */
export interface FontFetchFailed {
  asset?: string | null;
  entry?: string | null;
  fix?: string | null;
  got?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  key?: string | null;
  reason: string;
  retryAt?: number | null;
  sha256?: string | null;
  style?: string | null;
}
/**
 * `FONT_IN_USE` (`font.unpin`): the styles and captions that use face `key`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontInUse".
 */
export interface FontInUse {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  key: string;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  styles: string[];
  txId?: string | null;
}
/**
 * `FONT_MISSING`: a pinned font file that is not on this server, so captions using it are
 * unmeasured (`fin-node` `fonts::status`'s warning, and the server's font URLs' error).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontMissing".
 */
export interface FontMissing {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  /**
   * The face key.
   */
  key: string;
  /**
   * Why it is missing.
   */
  reason: string;
  /**
   * The pinned file's SHA-256.
   */
  sha256: string;
}
/**
 * `FONT_NOT_IN_CATALOG`: what the font catalog lacks: a face `key` (with the catalog's
 * `families` and the family's `weights`, or its `family`, `weight` and `italic`), a style
 * of an `entry`, a `catalogVersion` other than the `requested` one, a file by `sha256`, a
 * `script` no catalog font covers.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontNotInCatalog".
 */
export interface FontNotInCatalog {
  asset?: string | null;
  catalogVersion?: string | null;
  entry?: string | null;
  families?: string[] | null;
  family?: string | null;
  fix?: string | null;
  italic?: boolean | null;
  job?: string | null;
  key?: string | null;
  line?: number | null;
  requested?: string | null;
  script?: string | null;
  sha256?: string | null;
  style?: string | null;
  weight?: number | null;
  weights?: number[] | null;
}
/**
 * `FONT_PINNED` (`font.pin`): face `key` is pinned to file `sha256`, not `wanted`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontPinned".
 */
export interface FontPinned {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  job?: string | null;
  key: string;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  sha256: string;
  txId?: string | null;
  wanted: string;
}
/**
 * `FONT_UNPINNED` (4C Decision 35), an error and a warning: text needs fonts no pin of the
 * project provides. `asset.probe` refuses an SVG naming unpinned `families`; a look skips the
 * text of an SVG (`asset`, `families`) or a Lottie template (`families`), and an export's render
 * fails on that skip (`at`, `frame`, `items`). The project status warns of a face `key`
 * (`family|weight|slope` or `script:<code>`) that caption `items` need. `items` is the caption
 * ids in the warning and [`SkipOfFrame`] objects in the render failure ([`FontUnpinnedItem`]).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontUnpinned".
 */
export interface FontUnpinned {
  asset?: string | null;
  at?: string | null;
  families?: string[] | null;
  fix?: string | null;
  frame?: number | null;
  items?: FontUnpinnedItem[] | null;
  job?: string | null;
  key?: string | null;
}
/**
 * `FORMAT_TEMPLATE_INVALID` (fin-media `template::parse`): the field at JSON pointer `path`
 * (`""`: the document) fails `reason`; `shape` names the parser's `line` and `column`; the
 * `template`'s name when it has a usable one.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FormatTemplateInvalid".
 */
export interface FormatTemplateInvalid {
  asset?: string | null;
  column?: number | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  path: string;
  reason: string;
  template?: string | null;
}
/**
 * `FRAME_TOO_LARGE`: the most bytes a frame may hold, and (`fin`'s) the frame's size.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FrameTooLarge".
 */
export interface FrameTooLarge {
  max: number;
  size?: number | null;
}
/**
 * `GENESIS_MISMATCH`: segments written under another genesis than `expected`: the `files`
 * the import leaves out, or the genesis hashes a rebuild `found`, with the `genesis` it
 * would start from and where that came `from` (`database`, `projectFile`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GenesisMismatch".
 */
export interface GenesisMismatch {
  asset?: string | null;
  expected: string;
  files?: string[] | null;
  fix?: string | null;
  found?: string[] | null;
  from?: string | null;
  genesis?: GenesisShown | null;
  job?: string | null;
}
/**
 * The genesis a rebuild would start from (`GENESIS_MISMATCH.genesis`): its name and rate.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GenesisShown".
 */
export interface GenesisShown {
  name: string;
  rate: string;
}
/**
 * `GPU_DEVICE_LOST`: the compositor's device was lost (wgpu's `reason`), retried once on a
 * fresh worker. A test job's (`test.fail`) has no details.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GpuDeviceLost".
 */
export interface GpuDeviceLost {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  reason?: string | null;
}
/**
 * `GPU_OUT_OF_MEMORY`: a GPU allocation failed (wgpu's `error` text), retried with backoff.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GpuOutOfMemory".
 */
export interface GpuOutOfMemory {
  asset?: string | null;
  error: string;
  fix?: string | null;
  job?: string | null;
}
/**
 * `GPU_UNAVAILABLE`: no GPU to draw or decode on. `reason`: the compositor's (`fin-compositor`)
 * `noAdapter` / `noSoftwareAdapter` (with the `FIN_GPU` `choice`; the browser's `Gpu::open_web`
 * sends `choice: webgpu`, and `noDevice` from it is never `pinned`), `unknownChoice`
 * and `badAdapterPin` (the `env` variable and its `value`: `FIN_GPU`; `FIN_GPU_ADAPTER` or D3D11VA's `FIN_D3D11VA_ADAPTER`),
 * `pinOutsideChoice` (`wanted`), `adapterMissing` (`wanted`, the last enumeration's pins
 * `seen`, `attempts`; D3D11VA's names its `backend`), `noDevice` (`choice`, `pinned`); a
 * hardware decoder's `deviceRemoved` (`backend`; D3D11VA's failed `call` and its `hr`) or
 * `stalled` (`backend`, `stalledMs`); a frame feed's `adapterChanged` (the `expected` GPU and
 * the worker's `actual` one); `finisherd`'s `noAdapter` and `driverUnknown` for a frame feed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GpuUnavailable".
 */
export interface GpuUnavailable {
  actual?: FeedGpuId | null;
  asset?: string | null;
  at?: string | null;
  attempts?: number | null;
  backend?: string | null;
  call?: string | null;
  /**
   * The `FIN_GPU` choice, as the compositor spells it (`Auto`, `Software`, `Backend(…)`).
   */
  choice?: string | null;
  /**
   * The environment variable a refused setting came from (`unknownChoice`: `FIN_GPU`;
   * `badAdapterPin`: `FIN_GPU_ADAPTER` or `FIN_D3D11VA_ADAPTER`), and its `value`.
   */
  env?: string | null;
  expected?: FeedGpuId | null;
  fix?: string | null;
  frame?: number | null;
  /**
   * The `HRESULT`, as `0x…` hex.
   */
  hr?: string | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  message?: string | null;
  /**
   * The adapter that gave no device is the one `FIN_GPU_ADAPTER` names.
   */
  pinned?: boolean | null;
  reason: string;
  seen?: string[] | null;
  stalledMs?: number | null;
  value?: string | null;
  /**
   * The pin (`<backend>:<vendor hex>:<device hex>`).
   */
  wanted?: string | null;
}
/**
 * A frame feed's GPU identity (`fin-media`'s `FeedGpu`): never a driver string, only its
 * digest `driverId` (16 lower-case hex digits).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FeedGpuId".
 */
export interface FeedGpuId {
  backend: string;
  device: number;
  driverId: string;
  name: string;
  software: boolean;
  vendor: number;
}
/**
 * `GUIDE_TOPIC_UNKNOWN` (`agent.guide`): no guide `topic` of that name; `topics` the slugs.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "GuideTopicUnknown".
 */
export interface GuideTopicUnknown {
  topic: string;
  topics: string[];
}
/**
 * `HARNESS_UNKNOWN`: no adapter for `harness` on this server.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HarnessUnknown".
 */
export interface HarnessUnknown {
  harness: string;
}
/**
 * `HELPER_FAILED` (`jobs/helpers.ts`): the job's `helper` (its id) failed, with the `code` it
 * failed with (its own error's, its exit's, `WORKER_UNAVAILABLE` for one not registered,
 * `WORKER_PROTOCOL_MISMATCH` for a wrong `hello`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HelperFailed".
 */
export interface HelperFailed {
  asset?: string | null;
  code: string;
  fix?: string | null;
  helper: string;
  job?: string | null;
}
/**
 * `HISTORY_REWOUND`: `branch`'s history from `rev` is gone since the caller read it
 * (`reason`: `REWOUND`, `REBUILT`, `GENERATION`, `TOO_FAR_BEHIND`, `EVENTS_LAGGED`): its
 * `generation` now and the `expected` one, the database's `incarnation` (and the
 * `expectedIncarnation`), the commit's `baseRev` and `seenRev`; a project's (`projectId`).
 * A client queue's sent edit that crossed a rewind or rebuild (`@finisher/preview`
 * `PendingQueue`, arch D50) adds what `tx.get` said of it on the new history: `status`
 * (`setAside`, `unseen`, or `unknown` with the `cause` code `tx.get` failed with) and, when
 * set aside, its `setAside` reason and origin.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HistoryRewound".
 */
export interface HistoryRewound {
  asset?: string | null;
  baseRev?: number | null;
  branch?: string | null;
  cause?: string | null;
  expected?: number | null;
  expectedIncarnation?: string | null;
  fix?: string | null;
  generation?: number | null;
  incarnation?: string | null;
  job?: string | null;
  line?: number | null;
  projectId?: string | null;
  reason?: string | null;
  rev?: number | null;
  seenRev?: number | null;
  setAside?: RewoundSetAside | null;
  status?: string | null;
}
/**
 * `HISTORY_REWOUND.setAside`: why `tx.get` says the edit was set aside, and where it came from.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RewoundSetAside".
 */
export interface RewoundSetAside {
  origin: string;
  reason: string;
}
/**
 * `HOOK_BLOCKED`: the `event` hook `hook` (its `layer`) blocked the call, with its `reason`
 * (`late`: a trusted project's hooks were not read in time); a blocking hook that failed closed
 * names its `failure` (and `timeoutS`); a plugin's handler names the `plugin`, its `handler`, or
 * the plugin's `pluginState` when the plugin cannot run, and `projectId` when that is one
 * project's crash loop; `disabledBy` when a host-made disable holds the guard (`advisory`: a
 * signed advisory revoked it, 8I Task 9).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HookBlocked".
 */
export interface HookBlocked {
  disabledBy?: string | null;
  event: string;
  failure?: string | null;
  handler?: string | null;
  hook: string;
  layer: string;
  plugin?: string | null;
  pluginState?: string | null;
  /**
   * The project whose crash loop blocks the plugin's handler (8J Task 1); absent for a
   * server-wide one.
   */
  projectId?: string | null;
  reason: string;
  timeoutS?: number | null;
}
/**
 * `HOOK_TIMEOUT`: a session's notice (`hooks/engine.ts` `HookNotice`), never an error: the
 * `event` hook `hook` (its `layer`) ran past its `timeoutS`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HookTimeout".
 */
export interface HookTimeout {
  event: string;
  hook: string;
  layer: string;
  timeoutS: number;
}
/**
 * `HOST_GONE` (fin-jobs): a worker's host call with no answer, the host being gone (`{}`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HostGone".
 */
export interface HostGone {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `HUMAN_ONLY`: the RPC `tag`, the human-only `scope` it needed, the `principal` kind, `where`
 * a person does it, and `reason` (`agentProcess` with the agent `session` or the `cause` it
 * could not be cleared; a plugin plan's `downgrade`, `approver`, `planMaker`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "HumanOnly".
 */
export interface HumanOnly {
  cause?: string | null;
  principal: string;
  reason?: string | null;
  scope?: string | null;
  session?: string | null;
  tag: string;
  where: string;
}
/**
 * `IDEM_KEY_REUSED`: the key (`txId`, a create's `idemKey`) already did something else: the
 * record's `rev`, `branch`, `kind`, `stack`, `author`, `committedOps`, a group's `groupId`,
 * `mergeId`, a partial group's `records` of `expected` (`reason: partialGroup`), a create's
 * `projectId` and `genesis`, a job's `jobId`; and what was asked (`requested`,
 * `requestedBranch`, `requestedStack`, `requestedAuthor`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IdemKeyReused".
 */
export interface IdemKeyReused {
  asset?: string | null;
  author?: string | null;
  branch?: string | null;
  committedOps?: unknown;
  /**
   * `fin`'s own (`commands/mod.rs`): how many ops the other commit has (`committedOps` lists at most 20).
   */
  committedOpsTotal?: number | null;
  expected?: number | null;
  fix?: string | null;
  /**
   * The project's genesis record as created (`{name, rate, …}`), or `null`.
   */
  genesis?: unknown;
  groupId?: string | null;
  idemKey?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  jobId?: string | null;
  kind?: string | null;
  mergeId?: string | null;
  projectId?: string | null;
  reason?: string | null;
  records?: number | null;
  requested?: string | null;
  requestedAuthor?: string | null;
  requestedBranch?: string | null;
  requestedStack?: string | null;
  rev?: number | null;
  stack?: string | null;
  txId?: string | null;
}
/**
 * `IDENTITY_MISMATCH`: what differs (`spki`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IdentityMismatch".
 */
export interface IdentityMismatch {
  reason: string;
}
/**
 * `INGEST_BUSY`: another request for the session is still running (one at a time per session).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestBusy".
 */
export interface IngestBusy {
  session: string;
}
/**
 * `INGEST_CHUNK_HASH`: the chunk at `offset` did not hash to its `Ingest-Chunk-Hash`; nothing advanced.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestChunkHash".
 */
export interface IngestChunkHash {
  offset: number;
}
/**
 * `INGEST_EXPIRED`: the session the caller named, ended by its idle or absolute expiry.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestExpired".
 */
export interface IngestExpired {
  session: string;
}
/**
 * `INGEST_HASH_MISMATCH`: the declared `blake3:` hash and the one the staged bytes have; the
 * session fails and its staging is deleted.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestHashMismatch".
 */
export interface IngestHashMismatch {
  actual: string;
  asset?: string | null;
  expected: string;
  fix?: string | null;
  /**
   * The job relays' keys (`job_codes.rs`): fin-probe, which a worker links, names this code.
   */
  job?: string | null;
}
/**
 * `INGEST_NOT_FOUND`: the session the caller named (as sent, whatever the reason).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestNotFound".
 */
export interface IngestNotFound {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' keys (`job_codes.rs`): fin-probe, which a worker links, names this code.
   */
  job?: string | null;
  session: string;
}
/**
 * `INGEST_OFFSET`: the offset the session is at (`expected`); the client resumes from it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestOffset".
 */
export interface IngestOffset {
  expected: number;
}
/**
 * `INGEST_PAUSED`: the session's project is closed here; reopen it and the upload goes on.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestPaused".
 */
export interface IngestPaused {
  projectId: string;
}
/**
 * `INGEST_PLACE_REFUSED`: why the staged file could not be placed beneath `sources/`. Its
 * literal stands in fin-probe, which the media worker links, so it declares the keys a job's
 * relays add (`job`, `asset`, `fix`; fin-errors' `job_codes` test).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestPlaceRefused".
 */
export interface IngestPlaceRefused {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  reason: IngestPlaceReason;
}
/**
 * `INGEST_QUOTA`: the `limit` (bytes) and what the session `needed`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestQuota".
 */
export interface IngestQuota {
  limit: number;
  needed: number;
  reason: IngestQuotaReason;
}
/**
 * `INGEST_TOO_MANY`: open sessions at the `limit` (per device or per server).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IngestTooMany".
 */
export interface IngestTooMany {
  limit: number;
}
/**
 * `INSERT_INSIDE_CLIP` (`ops::util::ripple`): a ripple insert at a time inside an item
 * (`clip` and `item` both name it), with its edges and the nearer one; a clip's audio names
 * the audio `track` (`compose::audio`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InsertInsideClip".
 */
export interface InsertInsideClip {
  asset?: string | null;
  at: Rational;
  baseRev?: number | null;
  clip: string;
  end: Rational;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  nearest: Rational;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  start: Rational;
  track?: string | null;
  txId?: string | null;
}
/**
 * `INVALID_ARGS`: a host call's argument fin-node refuses: `collect`'s value, a decode's
 * `reason`, the ACL broker's `reason: aclInvalid` with its `problem`; none from the journal.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidArgs".
 */
export interface InvalidArgs {
  collect?: string | null;
  failed?: string[] | null;
  problem?: string | null;
  reason?: string | null;
  /**
   * The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
   * stores that failed.
   */
  stores?: unknown;
}
/**
 * `INVALID_ARGUMENT` (the preview): a seek past the mixer's samples (`sample`), a byte range
 * that is none (`from`, `to`), a mixer call that refused its arguments (`call`, `status`);
 * the worklet's own check sends `{}`. The compositor binding (6F Task 8) names the argument
 * it refused (`field`: `canvasFormat` or `colour` with its `value`, `rgba` with the
 * `expected` and `actual` byte counts, `planJson`). Raised in `fin-compositor` too (6F Task 9's
 * canvas output), so a media job can end with it: `job`, `asset` and `fix` are relayed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidArgument".
 */
export interface InvalidArgument {
  actual?: number | null;
  asset?: string | null;
  call?: string | null;
  expected?: number | null;
  field?: string | null;
  fix?: string | null;
  from?: number | null;
  job?: string | null;
  sample?: number | null;
  status?: number | null;
  to?: number | null;
  value?: string | null;
}
/**
 * `INVALID_FORMAT`: a stored or sent document that does not decode or breaks its format: a
 * `kind` (`record`, `snapshot`, `sp2Tx`) at `schemaVersion` (`txId` as stored: any JSON; a
 * migrated record's `rev`), or what the client core was given (`what`: `rev`, `proposal`,
 * `sha256`, `error`); `reason` says what is wrong. The preview's own checks send `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidFormat".
 */
export interface InvalidFormat {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  line?: number | null;
  reason?: string | null;
  rev?: number | null;
  schemaVersion?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: unknown;
  what?: string | null;
}
/**
 * `INVALID_ID`: an id without its kind's `prefix` (`ops`); in the server, an agent
 * session id that is not a plain name (`sessionId`) or a blob reference that is not a
 * BLAKE3 hex (`ref`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidId".
 */
export interface InvalidId {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  id?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  prefix?: string | null;
  ref?: string | null;
  segment?: string | null;
  seq?: number | null;
  sessionId?: string | null;
  txId?: string | null;
}
/**
 * `INVALID_NAME`: a branch or checkpoint name outside the rules (`kind`, `name`, `reason`),
 * an empty project name (`field`, `input`), a device's or environment's name (`field`,
 * `reason`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidName".
 */
export interface InvalidName {
  asset?: string | null;
  field?: string | null;
  fix?: string | null;
  input?: string | null;
  job?: string | null;
  kind?: string | null;
  name?: string | null;
  reason?: string | null;
}
/**
 * `INVALID_OP`. What is refused: an `op` (its name), a `field` (with the `reason`, or the
 * JSON pointer `path`, of the refusal; `canonical`: the spelling to send instead, for
 * `reason: notCanonical`), a `txId`, an entity (`item`, `id`, `asset`, `track`,
 * `timeline`, `transition`, `effect`, `style`, a `group` of links or of recovery, a
 * `branch`), a font pin's `key` (its `face`, `sha256` and `size`, or its `source` as stored,
 * any JSON), a caption's words (`word`, `codePoint`, `start`, `end`, `actual`, `max`), a
 * count over its `max`, a history request (`from`, `into`, `to`, `afterSeq`, `stack`, `at`,
 * `head`, `name`, `archived`), a recover group's `problems` and `parent`, an ACL pair
 * (`path`, `owner`, `why`, `problem`), a scaled picture's `width` and `height`. `kind` is
 * the asset's, item's, effect's or transition's kind; `reason: notYet` marks what this
 * model cannot do yet.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidOp".
 */
export interface InvalidOp {
  actual?: number | null;
  afterSeq?: number | null;
  archived?: boolean | null;
  artifact?: string | null;
  asset?: string | null;
  assetKind?: string | null;
  at?: number | null;
  baseRev?: number | null;
  between?: string[] | null;
  branch?: string | null;
  canonical?: string | null;
  codePoint?: number | null;
  count?: number | null;
  effect?: string | null;
  end?: Rational | null;
  face?: string | null;
  field?: string | null;
  fix?: string | null;
  from?: string | null;
  generator?: string | null;
  group?: string | null;
  head?: number | null;
  height?: number | null;
  id?: string | null;
  into?: string | null;
  item?: string | null;
  itemKind?: string | null;
  items?: string[] | null;
  job?: string | null;
  key?: string | null;
  kind?: string | null;
  line?: number | null;
  max?: number | null;
  maxNameBytes?: number | null;
  mirrorOf?: number | null;
  name?: string | null;
  op?: string | null;
  opIndex?: number | null;
  owner?: string | null;
  parent?: string | null;
  path?: string | null;
  problem?: string | null;
  /**
   * The group's conflicts (`rebase::Conflict`s), any JSON: a conflict's `details` are
   * the refusal's own.
   */
  problems?: unknown;
  reason?: string | null;
  ref?: string | null;
  segment?: string | null;
  seq?: number | null;
  sha256?: string | null;
  size?: number | null;
  source?: unknown;
  stack?: string | null;
  start?: Rational | null;
  step?: number | null;
  style?: string | null;
  timeline?: string | null;
  to?: string | null;
  track?: string | null;
  transition?: string | null;
  txId?: string | null;
  why?: string | null;
  width?: number | null;
  with?: string | null;
  word?: number | null;
  wordRange?: number[] | null;
}
/**
 * `INVALID_PATCH` (`patch`): a patched state that is not a project: entity `id` of `kind` is
 * `reason`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidPatch".
 */
export interface InvalidPatch {
  asset?: string | null;
  fix?: string | null;
  id: string;
  job?: string | null;
  kind: PatchKind;
  reason: string;
}
/**
 * `INVALID_PATH`: a path that is relative or has `.`/`..` segments (`field`, `path`), one
 * outside a library's root, or a name the confined media worker cannot be granted (`reason:
 * notUtf8`); a library job's item names its `library`. The library's own path checks send
 * `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidPath".
 */
export interface InvalidPath {
  asset?: string | null;
  field?: string | null;
  fix?: string | null;
  job?: string | null;
  library?: string | null;
  line?: number | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `INVALID_TIME`: a time that does not parse (`input`, with the `canonical` form of a
 * rational written otherwise, and the JSON pointer `path` to it in a decoded document,
 * `check_canonical_times`), or a request field that is not a time (`field`, the `value` as
 * sent: any JSON, since a non-string is refused too). The preview's demuxer sends `{}` for a
 * time that is no rational.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "InvalidTime".
 */
export interface InvalidTime {
  asset?: string | null;
  baseRev?: number | null;
  canonical?: string | null;
  field?: string | null;
  fix?: string | null;
  input?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  path?: string | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
  value?: unknown;
}
/**
 * `IO_ERROR`: a file or folder failed underneath. The `path` (or the job directory's
 * `file`), what was done (`op`, a job directory's `step`, a credential file's
 * `credentialId` and whether it was `revoked`), why (`reason`: the I/O error kind, a policy;
 * `cause`: the errno code; `problem` or `problems`), and a staged font's `key` or `asset`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "IoError".
 */
export interface IoError {
  asset?: string | null;
  cause?: string | null;
  credentialId?: string | null;
  file?: string | null;
  fix?: string | null;
  job?: string | null;
  key?: string | null;
  line?: number | null;
  op?: string | null;
  path?: string | null;
  problem?: string | null;
  problems?: string[] | null;
  reason?: string | null;
  revoked?: boolean | null;
  step?: string | null;
}
/**
 * `JOBHOST_STATE` (fin-node's job host): a call on a group or host the caller should know is
 * gone; `reason` `unknownGroup`, `groupClosed` or `shutDown`, `error` the host's words. A spawn
 * so refused ends the job's attempt with it, hence the job relays' `job`, `asset` and `fix`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobhostState".
 */
export interface JobhostState {
  asset?: string | null;
  error: string;
  fix?: string | null;
  job?: string | null;
  reason: string;
}
/**
 * `JOB_CANCELLED`: a job cancelled (`{}`, from the engine, a worker or a plugin), a kind's
 * `hook` stopped, a plugin command `name`'s `job` cancelled, a job ended for a `reason`
 * (`lookBackstop`, `takenOver`), or `fin render`'s Ctrl-C (`job`, and the `state` the cancel
 * answered).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobCancelled".
 */
export interface JobCancelled {
  asset?: string | null;
  fix?: string | null;
  hook?: string | null;
  job?: string | null;
  name?: string | null;
  reason?: string | null;
  state?: string | null;
}
/**
 * `JOB_ENDED` (#571 item 23): a cancel came after the job's run ended; `state` is how it ended
 * (or `running` past its last cancellable phase, the hooks).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobEnded".
 */
export interface JobEnded {
  asset?: string | null;
  fix?: string | null;
  job: string;
  state: string;
}
/**
 * `JOB_FAILED`: a job that did not succeed, or broke the host's rules for it.
 * - A caller waiting on a job that ended without an error: `job`, `state` (`null` when the job
 *   was never seen), `path` for a media probe (`asset` instead once its caller scrubs it); a
 *   media probe's or preview frames' answer that is none (`job`, `path` or `key`).
 * - `fin wait`: `failed` (each failed job's id, state and code) and `jobs` (each whole view).
 * - A job directory a worker broke (`problem`: `link`, `special`, `hardLink`, `notDir`; `path`,
 *   `file`), a helper granted a directory (`helper`, `file`), a file the host prepared that
 *   changed (`file`), a GPU shader cache left odd (`file`).
 * - A kind's host checks of the worker's answer: a frame's `at`, `width`/`height`, `plan` or
 *   `frame` index, the entries' count (`keys`), a proxy `item` answered nothing.
 * - `reason`: `noHost`, `noMaterialiser`, `unboundInput` (with the `input`), `heldFramesUnsafe`
 *   or `heldFramesIo` (with the errno code as `cause`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobFailed".
 */
export interface JobFailed {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  failed?: FailedJob[] | null;
  file?: string | null;
  fix?: string | null;
  frame?: number | null;
  height?: number | null;
  helper?: string | null;
  input?: string | null;
  item?: string | null;
  job?: string | null;
  /**
   * The whole job views `jobs.wait` answered (`commands/job.rs`), an array of `JobView`s each
   * with its own nested error: any JSON here, typed by the jobs contract rather than here (the
   * Effect generator takes no array of any JSON, and a closed copy of `JobView` would refuse
   * every field the jobs contract adds).
   */
  jobs?: unknown;
  key?: string | null;
  keys?: number | null;
  path?: string | null;
  plan?: string | null;
  problem?: string | null;
  reason?: string | null;
  state?: string | null;
  width?: number | null;
}
/**
 * One job `fin wait` found not succeeded: its id, state and error code (none for a job that
 * ended without one).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FailedJob".
 */
export interface FailedJob {
  code?: string | null;
  id: string;
  state: string;
}
/**
 * `JOB_INPUT_INVALID`: a job's staged input is missing, not a regular file, too large (`size`)
 * or badly named or formed, mostly naming its job-relative `file` (`{}` for an inputs list or
 * manifest version a worker refuses). `reason`: `inputName`, `header` (a matte chunk: `first`,
 * `count`; one fin-node staged also names its `producer`, `null` when unnamed), `io`, `table`,
 * `framesOverSource` (`frames`, `sourceFrames`). A manifest naming an `input` not listed, an
 * `asset` it lacks, or of another `version`; a check's bytes not the `expected` BLAKE3
 * (`found`); font files not holding the `faces` named (`loaded`: each face found, as
 * `[sha256, face]`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobInputInvalid".
 */
export interface JobInputInvalid {
  asset?: string | null;
  count?: number | null;
  expected?: string | null;
  faces?: SvgCheckFace[] | null;
  file?: string | null;
  first?: number | null;
  fix?: string | null;
  found?: string | null;
  frames?: number | null;
  input?: string | null;
  job?: string | null;
  loaded?: [string, number][] | null;
  producer?: string | null;
  reason?: string | null;
  size?: number | null;
  sourceFrames?: number | null;
  version?: number | null;
}
/**
 * A font face an SVG check names: the font file's SHA-256 and the face's index in it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SvgCheckFace".
 */
export interface SvgCheckFace {
  face: number;
  sha256: string;
}
/**
 * `JOB_INTERRUPTED`: a job a server stop ended (`{}`, `jobs/restart.ts`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobInterrupted".
 */
export interface JobInterrupted {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `JOB_KIND_UNKNOWN`: no registered job `kind` (`jobs.submit`, a kind not submittable by RPC,
 * a persisted job whose kind never registered), no worker `family`, or a worker refusing a kind
 * it does not serve or runs only cold (`{}`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobKindUnknown".
 */
export interface JobKindUnknown {
  asset?: string | null;
  family?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
}
/**
 * `JOB_NOT_FOUND`: no `job` of this id the caller may see (another owner's is answered alike).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobNotFound".
 */
export interface JobNotFound {
  asset?: string | null;
  fix?: string | null;
  job: string;
}
/**
 * `JOB_PARAMS_INVALID`: params a kind refuses. The server's checks list them as `errors` (with
 * `max`, the params' JSON byte cap, when too large); a kind's or fin-media's own check names
 * the `field` (with `reason: pastVideoEnd` and `videoEnd`, an exact rational as a string, for a
 * frame plan past the video's end); a template size class that is none (`side`). A worker's
 * params that do not decode send `{}`. A worker's error carries its `fix` in details
 * (fin-workers' `job_error`), which only `media.proxy` lifts out.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobParamsInvalid".
 */
export interface JobParamsInvalid {
  asset?: string | null;
  errors?: string[] | null;
  field?: string | null;
  fix?: string | null;
  job?: string | null;
  max?: number | null;
  reason?: string | null;
  side?: number | null;
  videoEnd?: string | null;
}
/**
 * `JOB_QUEUE_FULL`: the engine's `limit` of unfinished jobs reached, or the owner's own
 * (`reason: owner`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobQueueFull".
 */
export interface JobQueueFull {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  limit: number;
  reason?: string | null;
}
/**
 * `JOB_STALLED`: the job made no progress for too long and the host killed it; the process's
 * `exitCode` (Windows: an NTSTATUS, possibly signed) or `signal` when it had one.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobStalled".
 */
export interface JobStalled {
  asset?: string | null;
  exitCode?: number | null;
  fix?: string | null;
  job?: string | null;
  signal?: string | null;
}
/**
 * `JOB_TIMEOUT`: the job ran past its kind's `timeoutS` (the host killed it: the exit's facts),
 * or one of its kind's hooks (`hook`: `prepare`, `onSucceeded`, `resourceHealthy`) ran past its
 * `timeoutS` (a kind's bound may be a function of the params: a fraction is possible).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobTimeout".
 */
export interface JobTimeout {
  asset?: string | null;
  exitCode?: number | null;
  fix?: string | null;
  hook?: string | null;
  job?: string | null;
  signal?: string | null;
  timeoutS?: number | null;
}
/**
 * `JOURNAL_TIMEOUT`: the journal writer did not answer; none from the journal itself, but a
 * purge's relay adds its `stores` and `failed`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JournalTimeout".
 */
export interface JournalTimeout {
  failed?: string[] | null;
  /**
   * The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
   * stores that failed.
   */
  stores?: unknown;
}
/**
 * `JOURNAL_UNAVAILABLE`: `fin diagnostics`' suspended journal (`reason` its code, the status
 * `report`); none from the journal itself, but a purge's relay adds its `stores` and `failed`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JournalUnavailable".
 */
export interface JournalUnavailable {
  failed?: string[] | null;
  reason?: string | null;
  report?: unknown;
  /**
   * The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
   * stores that failed.
   */
  stores?: unknown;
}
/**
 * `KEYFRAME_EXISTS` (`ops::util::keys`): key `existing` of `path` holds `at` already, where
 * `key` would go.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "KeyframeExists".
 */
export interface KeyframeExists {
  asset?: string | null;
  at: Rational;
  baseRev?: number | null;
  existing: string;
  fix?: string | null;
  item: string;
  job?: string | null;
  key: string;
  line?: number | null;
  opIndex?: number | null;
  path: string;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `KEY_FILE_INVALID`: the key file that does not hold a key.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "KeyFileInvalid".
 */
export interface KeyFileInvalid {
  path: string;
}
/**
 * `LAYER_UNAVAILABLE`: a layer this build cannot draw. The preflight lists its verdicts as
 * `items` only. A skip names its `reason`: `notYet` (a pack transition's `transition` and
 * `transitionKind`), `noSource`, `svgUnchecked` (`asset`, `why`, `retryable`, the font
 * `families`, a refused face's `cause` code and `causeReason`); the preview's
 * `rasterWorkerCrashed` names the `layer`, its `cause` and `detail`. A matte track's layer
 * reported on the layer it masks (arch D47) names that layer's `mask`, the `track`, the
 * `source` layer (`sourceDrawn`, a mask of its own as `sourceMask`) and, through nested
 * tracks, `via`. A render frame's refusal adds `at`, `frame`, `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LayerUnavailable".
 */
export interface LayerUnavailable {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  causeReason?: string | null;
  detail?: string | null;
  families?: string[] | null;
  fix?: string | null;
  frame?: number | null;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  layer?: string | null;
  lines?: string[] | null;
  mask?: string | null;
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  refusals?: ReportError[] | null;
  retryable?: boolean | null;
  source?: string | null;
  sourceDrawn?: boolean | null;
  sourceMask?: string | null;
  track?: string | null;
  transition?: string | null;
  transitionKind?: string | null;
  via?: MatteVia[] | null;
  warnings?: ReportError[] | null;
  why?: string | null;
}
/**
 * `LEASE_LOST`: the lease was lost (`cause`, why), or changed during a write (`{}`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LeaseLost".
 */
export interface LeaseLost {
  asset?: string | null;
  cause?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `LEASE_TAKEOVER_REFUSED`: the lease was not taken over (`reason`: `HELD`, `CONTENDED`,
 * `STALE_UNCONFIRMED`, `CONFIRM_REQUIRED`, `UNAVAILABLE`, a newer server's): its `holder`,
 * `epoch` and age by the server's clock (`ageServerMs`, null when unknown); project
 * `projectId`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LeaseTakeoverRefused".
 */
export interface LeaseTakeoverRefused {
  ageServerMs?: number | null;
  asset?: string | null;
  epoch?: number | null;
  fix?: string | null;
  holder?: string | null;
  job?: string | null;
  projectId?: string | null;
  reason: string;
}
/**
 * `LEVEL_RAISED` (a warning, 6E Task 35, owner decision 2026-11-28): the export's H.264 stream
 * did not fit the level its template `derived` (`fin_media::export::fit::h264_level`), so the
 * mux measured it and `written` the smallest level it fits (at most 5.1) into its `avcC` record
 * and every SPS; `limit` is the derived level's limit it broke first: `hrd` (its reference
 * decoder) or `minCr` (an access unit past its compression ratio). Levels as `4.1`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LevelRaised".
 */
export interface LevelRaised {
  asset?: string | null;
  derived: string;
  fix?: string | null;
  job?: string | null;
  limit: string;
  written: string;
}
/**
 * `LIBRARY_BATCH_INVALID`: why the scan batch file is refused (`reason`), with the entry's `row`, the file's `line` and the schema problem `at`, or its `bytes`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryBatchInvalid".
 */
export interface LibraryBatchInvalid {
  at?: string | null;
  bytes?: number | null;
  line?: number | null;
  reason: string;
  row?: number | null;
}
/**
 * `LIBRARY_BATCH_REFUSED`: a library scan stopped because the host refused a batch. Raised with no
 * details of its own; a job's error carries the job relays' keys (`jobs/lifecycle.rs`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryBatchRefused".
 */
export interface LibraryBatchRefused {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `LIBRARY_ID_TAKEN` (arch D40): a library or linked-folder id this server already holds.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryIdTaken".
 */
export interface LibraryIdTaken {
  /**
   * The id asked for.
   */
  id: string;
}
/**
 * `LIBRARY_METADATA_ONLY`: the library catalogued from metadata only.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryMetadataOnly".
 */
export interface LibraryMetadataOnly {
  id: string;
}
/**
 * `LIBRARY_NAME_TAKEN`: the name another library has.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryNameTaken".
 */
export interface LibraryNameTaken {
  name: string;
}
/**
 * `LIBRARY_NOT_FOUND`: the library's id or name, as asked.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryNotFound".
 */
export interface LibraryNotFound {
  id: string;
}
/**
 * `LIBRARY_OFFLINE`: the library (`id`, or a file's `library`) and its offline `reason` (`null` when it has none), or a library job's root `state`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryOffline".
 */
export interface LibraryOffline {
  asset?: string | null;
  fix?: string | null;
  id?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  library?: string | null;
  reason?: string | null;
  /**
   * A library job's root state (`fin-workers` `library/common.rs` `offline`): fin-library's
   * `RootState`, tagged by `state` (`unreachable` with its `code`, `volumeChanged` with its
   * `key`, `unmounted`, `empty`, `timeout`). Any JSON: fin-errors does not link fin-library.
   */
  state?: unknown;
}
/**
 * `LIBRARY_OVERLAP`: the library the folder overlaps.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryOverlap".
 */
export interface LibraryOverlap {
  libraryId: string;
}
/**
 * `LIBRARY_PAUSED`: the paused library.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryPaused".
 */
export interface LibraryPaused {
  id: string;
}
/**
 * `LIBRARY_ROOT_INVALID`: why the folder cannot be a library (`reason`) and its `path`, or the library (`id`) whose folder now resolves elsewhere.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryRootInvalid".
 */
export interface LibraryRootInvalid {
  id?: string | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `LIBRARY_ROOT_SUSPECT`: the library and the state its root probed as.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryRootSuspect".
 */
export interface LibraryRootSuspect {
  id: string;
  state: string;
}
/**
 * `LIBRARY_ROOT_UNREADABLE`: the root (`path`) and the I/O `code` (`TIMEOUT` past the probe's limit).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LibraryRootUnreadable".
 */
export interface LibraryRootUnreadable {
  code: string;
  path: string;
}
/**
 * `LINK_LEGS_OVERLAP` (`item.move`): two linked items that would land on one track.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LinkLegsOverlap".
 */
export interface LinkLegsOverlap {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  txId?: string | null;
}
/**
 * `LISTEN_NEEDS_TLS`: the listener asked for (`nonLoopback`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ListenNeedsTls".
 */
export interface ListenNeedsTls {
  listen: string;
}
/**
 * `LOCAL_ENDPOINT_UNENCRYPTED`: a warning; the local model server (`preset`) is reached over
 * plain `http` on the network.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LocalEndpointUnencrypted".
 */
export interface LocalEndpointUnencrypted {
  preset: string;
}
/**
 * `LOGIN_PATH_UNREAD` (owner answer O11, #551; spec 7 §8.6.5): the user's login shell did not
 * print its `PATH` within its limits, so CLI sessions run with `finisherd`'s own `PATH` and the
 * toolchains it names; the server asks again after a backoff. A warning (`server.status`,
 * `agent.providers`, a session's start), never the error a command exits with.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LoginPathUnread".
 */
export interface LoginPathUnread {
  /**
   * The reads that failed in a row.
   */
  attempts: number;
  /**
   * How long until the next read may start.
   */
  retryInMs: number;
  /**
   * The shell asked.
   */
  shell: string;
}
/**
 * `LOUDNESS_TARGET_UNREACHABLE` (a warning, fin-audio `normalise`): the `target` LUFS cannot
 * be reached from the `measured` loudness (`null`: silent).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LoudnessTargetUnreachable".
 */
export interface LoudnessTargetUnreachable {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  measured?: number | null;
  target: number;
}
/**
 * `LUT_INVALID`: a LUT an effect cannot use, by `reason`: `missing` (with the opener's `open`
 * and `message` when it refused), `notALut`, `tooLarge` (`maxBytes`), `table`, `domain`, or a
 * `.cube` parse error at `line` (`keyword` for an unknown one). Raised as a skip; a render
 * frame's refusal adds `at`, `frame`, `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "LutInvalid".
 */
export interface LutInvalid {
  asset?: string | null;
  at?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  keyword?: string | null;
  line?: number | null;
  lines?: string[] | null;
  maxBytes?: number | null;
  message?: string | null;
  open?: string | null;
  picked?: ExportTemplatePick | null;
  reason: string;
  /**
   * As the export's first preflight refusal: the whole report (`media/render.ts`) and
   * `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
   */
  refusals?: ReportError[] | null;
  warnings?: ReportError[] | null;
}
/**
 * `MANIFEST_TOO_LARGE` (8A): the manifest is `bytes` long, over `max` (256 KiB).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ManifestTooLarge".
 */
export interface ManifestTooLarge {
  bytes: number;
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  max: number;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
}
/**
 * One violation of a validation report (`fin-plugin-api::Invalid`), carried in `errors` or
 * `problems`: its code, message and that code's details; `class` is the server's wire stamp
 * (#323 Task 3b), which reaches nested errors.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ManifestProblem".
 */
export interface ManifestProblem {
  class?: string | null;
  code: string;
  details: unknown;
  message: string;
}
/**
 * `MASK_CYCLE` (arch D47, #314): on the graph after an op, the tracks of items with track masks
 * and the tracks those masks read close a loop (`mask.add`, `mask.update`, `item.move`,
 * `item.restore`, `track.restore`, `timeline.restore`). Nothing changed: drop one of the masks.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MaskCycle".
 */
export interface MaskCycle {
  asset?: string | null;
  /**
   * The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
   * `with_tx_id`): the transaction's `baseRev` and `txId`.
   */
  baseRev?: number | null;
  fix?: string | null;
  /**
   * A job's relays (`job`, `asset`, `fix`): fin-core's ops link into the worker, so the code
   * counts as one a job can end with.
   */
  job?: string | null;
  /**
   * The op of the transaction that closed the loop (every op error carries it).
   */
  opIndex?: number | null;
  /**
   * The timeline the tracks are in.
   */
  timeline: string;
  /**
   * The loop, first track repeated last (`t1 → t2 → t1`).
   */
  tracks: string[];
  txId?: string | null;
}
/**
 * `MASK_SOURCE_IN_USE` (arch D47, #314): `track.remove` of a track another track's item reads
 * as a matte; the first such mask is named. Drop it (`fin mask drop`) first.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MaskSourceInUse".
 */
export interface MaskSourceInUse {
  asset?: string | null;
  /**
   * The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
   * `with_tx_id`): the transaction's `baseRev` and `txId`.
   */
  baseRev?: number | null;
  fix?: string | null;
  /**
   * The item holding the mask.
   */
  item: string;
  /**
   * A job's relays (`job`, `asset`, `fix`): fin-core's ops link into the worker, so the code
   * counts as one a job can end with.
   */
  job?: string | null;
  /**
   * The mask list entry (`mk<n>`).
   */
  mask: string;
  /**
   * The `track.remove` op of the transaction (every op error carries it).
   */
  opIndex?: number | null;
  /**
   * The track asked to be removed.
   */
  track: string;
  txId?: string | null;
}
/**
 * `MATTE_MISSING` (6D Decision 2): the `matte` of `item`'s mask (which the compositor names
 * again as `mask`) gives no frame, `reason`: `notAMatte`, `missing`, `noVideo`, `open` (the
 * reader's refusal: its code as `open`, its details, any code's, as `openDetails`), `decode`
 * (the decoder's code and `message`) or `format` (a decoded pixel `format` without luma). A
 * look draws the layer unmasked; an export's render fails (`at`, `frame`, `items`). The
 * preflight names a list entry's matte the project lacks (`notAMatte`) or cannot read
 * (`missing`). A matte track's layer reported on the layer it masks (arch D47) adds that
 * layer's `mask`'s `track`, the `source` layer (`sourceDrawn`, its own entry as `sourceMask`)
 * and `via` (the compositor's note, `source/mattes.rs`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MatteMissing".
 */
export interface MatteMissing {
  asset?: string | null;
  at?: string | null;
  decode?: string | null;
  fix?: string | null;
  format?: string | null;
  frame?: number | null;
  item: string;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  lines?: string[] | null;
  mask?: string | null;
  matte: string;
  message?: string | null;
  open?: string | null;
  openDetails?: unknown;
  picked?: ExportTemplatePick | null;
  reason: string;
  /**
   * As the export's first preflight refusal: the whole report (`media/render.ts`) and
   * `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
   */
  refusals?: ReportError[] | null;
  source?: string | null;
  sourceDrawn?: boolean | null;
  sourceMask?: string | null;
  track?: string | null;
  via?: MatteVia[] | null;
  warnings?: ReportError[] | null;
}
/**
 * `MATTE_PRODUCER_UNAVAILABLE` (6D Task 17): `media.matte.encode` of the video asset `source`
 * on a server with no matte producer.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MatteProducerUnavailable".
 */
export interface MatteProducerUnavailable {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  source: string;
}
/**
 * `MEDIA_BUSY` (audit-p review S3, #218), retryable, after `waitedMs`. `fin-probe`: no
 * container-parse permit freed (`permits`, the count of `stalled` holders). `finisherd`'s
 * limiter for originals: a call on a stalled volume or under a mount where one is stuck
 * (`reason: stalled`, `path`, `mount`), or no place in its `budget` in time (`reason: busy`,
 * `path` unless the call was anonymous). A client is never sent `path` or `mount`
 * (`forClient`; `scrubPath`, which names the `asset`). Relayed as the module docs say.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MediaBusy".
 */
export interface MediaBusy {
  asset?: string | null;
  budget?: number | null;
  file?: string | null;
  fix?: string | null;
  job?: string | null;
  mount?: string | null;
  path?: string | null;
  permits?: number | null;
  reason?: string | null;
  stalled?: number | null;
  waitedMs: number;
}
/**
 * `MEDIA_CORRUPT` (spec §17): a structurally broken file, stream or cache file. `at` locates the
 * fault: a byte offset (`fin-container`, with the `box` type; the Ogg and WAVE readers), a
 * sample time (the audio sources' `pts`), a named place (`header`, `end`, `esds`, `edts`, `moov`,
 * a cache file such as `index.bin`, `table.bin` or a frame feed's chunk) or, on an export's
 * render failure, the timeline time; so any JSON. The video bitstream guard names the `check`
 * (`reason: bitstream`, with the `parser`'s words, sizes, a reference `slot` or the `tiles`);
 * the audio readers the `format`, `backend`, `during` and the counts that disagree; the image
 * decoders `format` and `reason`; `fin-probe` a sample table larger than its file (`value`,
 * `size`). Some sites send `{}`. Relayed as the module docs say.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MediaCorrupt".
 */
export interface MediaCorrupt {
  asset?: string | null;
  at?: unknown;
  backend?: string | null;
  box?: string | null;
  bytes?: number | null;
  check?: string | null;
  chunk?: string | null;
  codec?: string | null;
  declared?: number | null;
  during?: string | null;
  file?: string | null;
  fix?: string | null;
  format?: string | null;
  /**
   * The frame an export's render failed on, or the packet a Media Foundation check refused.
   */
  frame?: number | null;
  frames?: number | null;
  granule?: number | null;
  height?: number | null;
  hresult?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  max?: number | null;
  maxChunks?: number | null;
  maxHeight?: number | null;
  maxWidth?: number | null;
  message?: string | null;
  offset?: number | null;
  padding?: number | null;
  parser?: string | null;
  path?: string | null;
  previous?: number | null;
  priming?: number | null;
  pts?: number | null;
  reason?: string | null;
  refHeight?: number | null;
  refWidth?: number | null;
  sample?: number | null;
  samples?: number | null;
  sequence?: number | null;
  size?: number | null;
  slot?: number | null;
  status?: number | null;
  tiles?: TileSpan | null;
  timescale?: number | null;
  value?: number | null;
  width?: number | null;
}
/**
 * The tile group an AV1 bitstream check refused (`MEDIA_CORRUPT {check: tileOrder}`): its first
 * and last tile, the tile expected next and the picture's tile count.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TileSpan".
 */
export interface TileSpan {
  end: number;
  expected: number;
  start: number;
  total: number;
}
/**
 * `MEDIA_FETCH_FAILED`: the browser preview's fetch of `target` got HTTP `status` (neither 200
 * nor 206).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MediaFetchFailed".
 */
export interface MediaFetchFailed {
  status: number;
  target: FetchTarget;
}
/**
 * What a browser preview's media fetch asked for: a cache entry's `key` and `file`, or an
 * asset's original (`projectId`, `asset`, `branch`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FetchTarget".
 */
export interface FetchTarget {
  asset?: string | null;
  branch?: string | null;
  file?: string | null;
  key?: string | null;
  projectId?: string | null;
}
/**
 * `MEDIA_LIMIT` (spec §17): past one of Finisher's limits, named by `limit` (`fin-container`'s
 * `maxSamples` and the others, with `value` and `max`; `imagePixels`, `svgBytes`, `lottieBytes`,
 * `captionRaster`, `captionInput` (the render worker's caption input caps: `what`, `value`, `max`,
 * one caption's `item`), `surfaces`, `gpuMemory`, `gpuTexture` (with `max`), `groupMemory`, `matteBytes`, `maxSeconds`, `rate`,
 * `memory` …), with that limit's own numbers (a caption raster's are fractions). A probe under
 * the in-process sample limit is marked for a worker probe (`inProcessLimit`, the file's
 * `fingerprint` and `size`); a worker probe or export check that ran out of memory names its
 * `job` and that end's code as `cause`; the table-memory preflight the bytes `needed` and
 * `allowed`. Relayed as the module docs say (a compositor skip of a quad names its `quad`).
 * The mask list's (arch D47): `masks` (a layer's list past 16 entries, its `count`) and
 * `matteTracks` (a frame past 4 track matte composites; the preflight's peak `count`), the
 * preflight's grouped as a layer verdict (the first's `item`, every entry as `items`, the
 * report as an export's first refusal); a matte track's layer reported on the layer it masks
 * names that layer's `mask`, the `track`, the `source` layer and `via`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MediaLimit".
 */
export interface MediaLimit {
  allowed?: number | null;
  asset?: string | null;
  at?: string | null;
  backend?: string | null;
  budget?: number | null;
  bytes?: number | null;
  cause?: string | null;
  count?: number | null;
  file?: string | null;
  fingerprint?: string | null;
  fix?: string | null;
  frame?: number | null;
  height?: number | null;
  inProcessLimit?: boolean | null;
  item?: string | null;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  limit: string;
  lines?: string[] | null;
  mask?: string | null;
  max?: number | null;
  maxBytes?: number | null;
  maxPixels?: number | null;
  maxSide?: number | null;
  message?: string | null;
  needed?: number | null;
  path?: string | null;
  picked?: ExportTemplatePick | null;
  quad?: number | null;
  reason?: string | null;
  refusals?: ReportError[] | null;
  size?: number | null;
  source?: string | null;
  sourceDrawn?: boolean | null;
  sourceMask?: string | null;
  timeline?: string | null;
  track?: string | null;
  value?: number | null;
  via?: MatteVia[] | null;
  warnings?: ReportError[] | null;
  what?: string | null;
  width?: number | null;
}
/**
 * `MODELS_FETCHING` (8C Decision 11, Task 20b): `fin transcript` asked `analysis.run` for the
 * `artifact` of `asset` by `analyzer`, which answered `making` with the `models` it downloads
 * first; nothing else starts until they are ready. Raised by `fin` alone, from that answer
 * (the server keeps answering `making`): each model as the answer names it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelsFetching".
 */
export interface ModelsFetching {
  analyzer: string;
  artifact: string;
  asset: string;
  models: FetchingModel[];
}
/**
 * A model `analysis.run` fetches before the analysis runs: its size in bytes, licence and
 * attribution (`AnalysisRunModelSchema`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FetchingModel".
 */
export interface FetchingModel {
  attribution?: string | null;
  bytes: number;
  id: string;
  licence: string;
}
/**
 * `MODEL_CONTEXT_EXCEEDED`: the conversation's `tokens` fill the model's `window` (a skipped
 * `compaction`'s reason), or the model server refused the request as too long.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelContextExceeded".
 */
export interface ModelContextExceeded {
  compaction?: string | null;
  providerCode?: unknown;
  status?: number | null;
  tokens?: number | null;
  window?: number | null;
}
/**
 * `MODEL_DOWNLOAD_FAILED` (8C Decision 10): `model`'s download failed; `reason` is
 * `fin-fetch`'s (`http404`, `network`, `privateAddress`, `origin`, `redirect`, `badRange`,
 * `tooLarge`, `proxy`, `proxyAuth`, `proxyConfig`, …), `io` (the model's directory) or
 * `cancelled` (8C Task 29: its choice was taken back while it downloaded; what arrived is kept,
 * so choosing it again resumes).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelDownloadFailed".
 */
export interface ModelDownloadFailed {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  model: string;
  reason: string;
}
/**
 * `MODEL_HASH_MISMATCH` (8C Decision 10): a fetched body of `model` is not its pinned SHA-256
 * (`fin-fetch`), or a placed `file` of it was found changed (`fin-node`'s store, `reason`:
 * `digest`, `changedWhileHashing`, `missing`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelHashMismatch".
 */
export interface ModelHashMismatch {
  asset?: string | null;
  /**
   * The file's name in the model's directory.
   */
  file?: string | null;
  fix?: string | null;
  job?: string | null;
  model: string;
  reason?: string | null;
}
/**
 * `MODEL_IN_USE` (8C Decision 21): `models.rm` of a `model` a registered `stage` or a running
 * job uses (`analyze:<plugin>:<analyzer>`), or one being fetched or checked (`reason`:
 * `fetching`, `verifying`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelInUse".
 */
export interface ModelInUse {
  model: string;
  reason?: string | null;
  stage?: string | null;
}
/**
 * `MODEL_LICENCE_REFUSED` (8C Decision 9): a bundled plugin's `model` is licensed `license`,
 * which is not on the model licence list; `path` points at it in the manifest.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelLicenceRefused".
 */
export interface ModelLicenceRefused {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  license: string;
  model: string;
  path?: string | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
}
/**
 * `MODEL_MISSING` (8C Decision 11): the `models` an analysis needs that are not on this server
 * while `analysis.models.autoFetch` is off, or a placed model whose directory is gone; or that no
 * person chose on this server (8C Task 29, `models.choose`: the fix names the models picker).
 * The analyze kind's `prepare` raises it too, so a job's relays may add `job`, `asset`, `fix`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelMissing".
 */
export interface ModelMissing {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  models: string[];
}
/**
 * `MODEL_UNKNOWN`: a `model` the session cannot use (`reason`: `noDefault`, `notOffered`,
 * `noTools`, …, with the CLI `harness`); an analysis model no plugin names; a model the provider
 * does not know, with its turn facts or the model server's.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelUnknown".
 */
export interface ModelUnknown {
  codexErrorInfo?: string | null;
  harness?: string | null;
  model?: string | null;
  /**
   * The model server's own error code (a string or a number).
   */
  providerCode?: unknown;
  reason?: string | null;
  status?: number | null;
}
/**
 * `MODE_FORBIDS`: the session's `mode` forbids the `command` (a job of `kind`), or spawning.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModeForbids".
 */
export interface ModeForbids {
  command?: string | null;
  kind?: string | null;
  mode: string;
}
/**
 * `MODE_INVALID`: `mode` is above the `role`'s `ceiling`, or the parent's `parentMode`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModeInvalid".
 */
export interface ModeInvalid {
  ceiling?: string | null;
  mode: string;
  parentMode?: string | null;
  role: string;
}
/**
 * `MOUNT_CACHE_UNSAFE` (#43, #54), a status warning: the project folder's Linux mount lets its
 * client serve the lease files and listings from a cache longer than the lease's timing allows
 * (cifs `cache=loose|singleclient|ro`, `actimeo`/`acdirmax`/`acregmax`/`closetimeo` above 1 s,
 * `vers=1.0`; NFS `nocto`). The fix is a remount.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MountCacheUnsafe".
 */
export interface MountCacheUnsafe {
  asset?: string | null;
  fix?: string | null;
  /**
   * The mount's file-system type (`cifs`, `smb3`, `nfs`, `nfs4`).
   */
  fsType: string;
  job?: string | null;
  /**
   * The offending options, as the mount table spells them.
   */
  options: string[];
}
/**
 * `MOVE_INTO_ITSELF` (`item.move`): a ripple move to a time `at` inside the item itself.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MoveIntoItself".
 */
export interface MoveIntoItself {
  asset?: string | null;
  at: Rational;
  baseRev?: number | null;
  end: Rational;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  start: Rational;
  txId?: string | null;
}
/**
 * `NAME_COLLISION`: (a `library.status` warning) how many names fold into another's key.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameCollision".
 */
export interface NameCollision {
  count: number;
}
/**
 * `NAME_TAKEN`: display name `name` is held by branch `branch`, or is a checkpoint of
 * `branch` already (at `seq`, made by `txId`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameTaken".
 */
export interface NameTaken {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  name: string;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `NAME_UNQUALIFIED` (fc §4.4, §9): the short `name` of alias kind `kind` has no alias and no
 * `@local`, trusted-project, kernel or bundled definition; `candidates` are installed plugins'
 * qualified ids (the `fix` spells them). Without a `name`, `reason: noDefault`: nothing was
 * named and no default resolves, for instance `fin render` with `@finisher/formats` disabled.
 * The fields are flat optionals, as the plan types them: the resolver (Task 6) sends one of the
 * two shapes, and the catalogue does not refuse a mix of them.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameUnqualified".
 */
export interface NameUnqualified {
  candidates?: string[] | null;
  kind: string;
  name?: string | null;
  reason?: NameUnqualifiedReason | null;
}
/**
 * `NESTED_CYCLE`: a timeline nesting itself or nesting more than `maxDepth` deep (the root
 * counted): evaluation names the chain (`timelines`), a nested insert the host and target
 * with the `depth`; the compositor's skip names the `timeline` it did not enter.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NestedCycle".
 */
export interface NestedCycle {
  asset?: string | null;
  baseRev?: number | null;
  depth?: number | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  maxDepth: number;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  timeline?: string | null;
  timelines?: string[] | null;
  txId?: string | null;
}
/**
 * `NESTED_TOO_LARGE` (`eval`): nested items holding more than `max` layers at once, or a
 * range meeting more than `max` items inside nested timelines; `timelines` the chain.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NestedTooLarge".
 */
export interface NestedTooLarge {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  max: number;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  timelines: string[];
  txId?: string | null;
}
/**
 * `NEWER_FORMAT`: a `kind` of document written by a newer model: at `schemaVersion` (needing
 * `minSchemaVersion`) where this code reads `supported`, `class` `breaking` or `additive`; a
 * record of an unknown `recordKind`; a record (`txId`, on `branch` from `sinceSeq`) or a
 * branch (from `sinceSeq` or the client's `sinceRev`) read only in part.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NewerFormat".
 */
export interface NewerFormat {
  asset?: string | null;
  branch?: string | null;
  class?: string | null;
  fix?: string | null;
  job?: string | null;
  kind: string;
  line?: number | null;
  minSchemaVersion?: number | null;
  recordKind?: string | null;
  schemaVersion?: number | null;
  segment?: string | null;
  seq?: number | null;
  sinceRev?: number | null;
  sinceSeq?: number | null;
  supported: number;
  txId?: string | null;
}
/**
 * `NOTHING_TO_REDO` (`history::undo`): stack `stack` of `author` has nothing to redo on
 * `branch`, or its top `undo` was written by `undoAuthor` (`reason: foreignUndo`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NothingToRedo".
 */
export interface NothingToRedo {
  asset?: string | null;
  author: string;
  branch: string;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  partial?: boolean | null;
  reason?: string | null;
  redoFailed?: RedoFailed[] | null;
  redone?: string[] | null;
  sessionId?: string | null;
  stack?: string | null;
  toRun?: number | null;
  undo?: string | null;
  undoAuthor?: string | null;
  undone?: string[] | null;
}
/**
 * `NOTHING_TO_UNDO` (`history::undo`): stack `stack` of `author` has nothing to undo on
 * `branch` (after `checkpointSeq` for an undo to a checkpoint). An agent's rollback adds its
 * own keys, as `CONFLICT`'s.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NothingToUndo".
 */
export interface NothingToUndo {
  asset?: string | null;
  author: string;
  branch: string;
  checkpointSeq?: number | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  partial?: boolean | null;
  redoFailed?: RedoFailed[] | null;
  redone?: string[] | null;
  sessionId?: string | null;
  stack?: string | null;
  toRun?: number | null;
  undone?: string[] | null;
}
/**
 * `NOT_ADJACENT`: a slide against an item that does not touch it (`neighbour`), a roll with
 * no item touching the `edge`, a transition `between` two items that do not touch, a caption
 * merge `with` a caption that is not the next one.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NotAdjacent".
 */
export interface NotAdjacent {
  asset?: string | null;
  baseRev?: number | null;
  between?: string[] | null;
  edge?: string | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  line?: number | null;
  neighbour?: string | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track?: string | null;
  txId?: string | null;
  with?: string | null;
}
/**
 * `NOT_A_PROJECT_DB`: the file at `path` is no Finisher project database (SQLite's `reason`,
 * its `applicationId` and `userVersion`, or a `minReaderVersion` that does not read).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NotAProjectDb".
 */
export interface NotAProjectDb {
  applicationId?: number | null;
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  minReaderVersion?: string | null;
  path: string;
  reason?: string | null;
  userVersion?: number | null;
}
/**
 * `NOT_FOUND`: no such thing. For an entity, `kind` and `id`, with the ids of its kind
 * (`alternatives`, the closest when there are more than `alternativesTotal` shows) and the
 * whole tagged ids it may mean (`didYouMean`, `apply::hint_not_found` and `fin`'s
 * `addr::not_found`); a pending tx's `placeholder` (null when it names none); a checkpoint's
 * `name` on its `branch`, a merge's `id`; a recover `group`; a font face of an `asset`
 * (`alternatives` its faces); a file's video track (`kind: videoTrack`, `asset`). In the
 * server: a timeline among the `known` ones, a content pack's `name` (`available`), a format
 * `template`, an agent session's node (`sessionId`, `fromNode`) or blob (`ref`), a
 * workspace or ACL `path`, a device `id`, a media file's `target`. `fin`'s stale default
 * branch names the `source` it came from, a flag's lookup the `field` (`fin`'s `addr`).
 * An item's parameter check names the `item` whose asset ref names a missing asset.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NotFoundDetails".
 */
export interface NotFoundDetails {
  alternatives?: string[] | null;
  alternativesTotal?: number | null;
  asset?: string | null;
  available?: string[] | null;
  baseRev?: number | null;
  branch?: string | null;
  didYouMean?: string[] | null;
  field?: string | null;
  fix?: string | null;
  fromNode?: string | null;
  group?: string | null;
  id?: string | null;
  item?: string | null;
  job?: string | null;
  kind?: string | null;
  known?: string[] | null;
  line?: number | null;
  name?: string | null;
  opIndex?: number | null;
  path?: string | null;
  placeholder?: string | null;
  ref?: string | null;
  segment?: string | null;
  seq?: number | null;
  sessionId?: string | null;
  source?: string | null;
  target?: NotFoundTarget | null;
  template?: string | null;
  txId?: string | null;
}
/**
 * The media file a `NOT_FOUND` names (the preview's `cap-urls`): a media job's file by its
 * `key` and `file`, or a project asset's original (`projectId`, `asset`, `branch`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NotFoundTarget".
 */
export interface NotFoundTarget {
  asset?: string | null;
  branch?: string | null;
  file?: string | null;
  key?: string | null;
  projectId?: string | null;
}
/**
 * `ORIGINALS_MISSING`: an original cannot be read. A job or RPC names one `asset` and its
 * `reason` (`root`, `null` or the location's root, for `unmapped`; a worker's opener adds its
 * `message`, and `fix` for `changed`); an export lists them in `assets` (preflight, prepare, a
 * mix); a listen's mix sends `reason` alone; a render frame's refusal adds `at`, `frame`,
 * `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "OriginalsMissing".
 */
export interface OriginalsMissing {
  asset?: string | null;
  assets?: ExportMissingOriginal[] | null;
  at?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  lines?: string[] | null;
  message?: string | null;
  picked?: ExportTemplatePick | null;
  reason?: string | null;
  refusals?: ReportError[] | null;
  /**
   * An unmapped original's root as the record holds it (`fin_core`'s `AssetRoot`, as
   * `ASSET_ROOT_UNMAPPED.root`), or null.
   */
  root?: unknown;
  warnings?: ReportError[] | null;
}
/**
 * One original an export cannot read: `asset`, `reason` (`missing`, `link`, `cloudOnly`,
 * `escapes`, `changed`, `io`, `unmapped`, `notInManifest`, an opener's reason) and, in the
 * preflight, `proxy: true` when a proxy of it exists (never used in its place).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportMissingOriginal".
 */
export interface ExportMissingOriginal {
  asset: string;
  proxy?: boolean | null;
  reason: string;
}
/**
 * `OVERWRITE_SPLITS_ITEM` (`ops::util::carve`): an overwrite of `[from, to)` strictly inside
 * item `[start, end)`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "OverwriteSplitsItem".
 */
export interface OverwriteSplitsItem {
  asset?: string | null;
  baseRev?: number | null;
  end: Rational;
  fix?: string | null;
  from: Rational;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  start: Rational;
  to: Rational;
  txId?: string | null;
}
/**
 * `PACKAGE_TOO_LARGE` (8A Task 2): the package has `got` of `reason` (bytes, files, …), over
 * its `limit`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PackageTooLarge".
 */
export interface PackageTooLarge {
  got: number;
  limit: number;
  reason: string;
}
/**
 * `PACKAGE_UNSAFE` (8A Task 2): archive `entry` is unsafe for `reason` (a link, an absolute or
 * escaping name, a device). The entry name can look like a path, so a caller who may not see
 * locations gets it without.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PackageUnsafe".
 */
export interface PackageUnsafe {
  entry?: string | null;
  reason: string;
}
/**
 * `PAIRING_RATE_LIMITED`: when to try again (`retryAfterS`, also the `Retry-After` header), or `reason: pendingFull`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PairingRateLimited".
 */
export interface PairingRateLimited {
  reason?: string | null;
  retryAfterS?: number | null;
}
/**
 * `PARAM_ANIMATED` (`param.set`): a static set of a path `keyframes` keys animate.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ParamAnimated".
 */
export interface ParamAnimated {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  keyframes: number;
  line?: number | null;
  opIndex?: number | null;
  path: string;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `PARAM_NOT_ANIMATABLE` (`keyframe.set`): a keyframe on a path that cannot be animated.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ParamNotAnimatable".
 */
export interface ParamNotAnimatable {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  path: string;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `PARAM_TYPE`: a value of the wrong shape for `path`: what it takes (`expected`) and what it
 * got (`got`, the value's kind, or the asset's kind for an asset ref of the wrong `kinds`);
 * `fin` names the `input` it could not read instead.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ParamWrongType".
 */
export interface ParamWrongType {
  asset?: string | null;
  baseRev?: number | null;
  expected: string;
  fix?: string | null;
  got?: string | null;
  input?: string | null;
  item?: string | null;
  job?: string | null;
  kinds?: string[] | null;
  line?: number | null;
  opIndex?: number | null;
  path: string;
  segment?: string | null;
  seq?: number | null;
  specOnly?: boolean | null;
  txId?: string | null;
}
/**
 * `PARAM_UNKNOWN`: a path with no spec in its scope (`scope`, or the `item` and its `kind`;
 * an effect kind the model lacks names it as `kind`, with `reason: notYet`), with the closest
 * paths or kinds (`alternatives`) and, for an effect param, the item's `effects`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ParamUnknown".
 */
export interface ParamUnknown {
  alternatives?: string[] | null;
  asset?: string | null;
  baseRev?: number | null;
  effects?: string[] | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  kind?: string | null;
  line?: number | null;
  opIndex?: number | null;
  path: string;
  reason?: string | null;
  scope?: string | null;
  segment?: string | null;
  seq?: number | null;
  specOnly?: boolean | null;
  txId?: string | null;
}
/**
 * `PATH_AMBIGUOUS`: the files (`fileIds`) or folders (`dirIds`) the path names, and their `library`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PathAmbiguous".
 */
export interface PathAmbiguous {
  dirIds?: number[] | null;
  fileIds?: number[] | null;
  library?: string | null;
}
/**
 * `PATH_NOT_ALLOWED`: the `path` as sent (never where a link leads; dropped for a plugin
 * caller, `plugins/scrub.ts`), the folder it had to be in (`root`, `null` when none), the RPC
 * `tag`, and `reason` (`linkOutside`, `symlink`, `notAFolder`, `projectReplaced`,
 * `workspaceLink`, `noFreeName` with the names `tried`, `stream`, `trailingDot`, the session
 * workspace's host-written `plugin-data/` folder's `hostWritten` …; the ACL broker's
 * `aclProtected` with `why`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PathNotAllowed".
 */
export interface PathNotAllowed {
  asset?: string | null;
  fix?: string | null;
  index?: number | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  path?: string | null;
  reason?: string | null;
  root?: string | null;
  tag?: string | null;
  tried?: number | null;
  why?: string | null;
}
/**
 * `PENDING_DROPPED` (arch D50, #321): a pending edit of the client's queue
 * (`@finisher/preview`'s `PendingQueue`) was dropped **before it was sent**, so the server never
 * saw it and proposing it again is safe: the branch was read again (`resync`; `cause` the code
 * that forced it), its history changed (`historyChanged`), or the user withdrew it
 * (`withdrawn`). Never a sent edit's: that one settles with the server's own answer. A reader
 * takes a `reason` it does not know as a drop of either kind.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PendingDropped".
 */
export interface PendingDropped {
  /**
   * The code that forced the new read (`REPLAY_FAILED`, `REV_GAP`, `HISTORY_REWOUND`,
   * `REV_UNAVAILABLE`, …), when one did.
   */
  cause?: string | null;
  /**
   * Why it was dropped: `resync`, `historyChanged` or `withdrawn` so far. An open string, so
   * a reader keeps a newer reason (and takes it as a drop) rather than refusing the details.
   */
  reason: string;
}
/**
 * `PENDING_FULL` (arch D50, #321): the client's core refused a proposal because its queue of
 * pending transactions would pass a bound (`fin-wasm` `core::pending`: 64 transactions, 1 MiB
 * of op JSON). It drains as the server answers: propose again then. Also why a queued tx is
 * dropped behind a sent one held past 4,096 records (#586), and why a new drag overlay is
 * refused while 8 are set (`core::transient`; nothing changes): clear one, then set it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PendingFull".
 */
export interface PendingFull {
  /**
   * What the queue would hold with the proposal.
   */
  have: number;
  /**
   * The bound.
   */
  limit: number;
  /**
   * What is counted: `transactions`, `bytes` of op JSON as proposed, or `records` applied
   * since the frame of a held queue, or drag `overlays` set.
   */
  what: "transactions" | "bytes" | "records" | "overlays";
}
/**
 * `PIPE_SQUATTED`: the pipe another process holds, and (fin-node's) the OS error.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PipeSquatted".
 */
export interface PipeSquatted {
  cause?: string | null;
  pipe: string;
}
/**
 * `PIPE_UNSUPPORTED`: the pipe asked for off Windows.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PipeUnsupported".
 */
export interface PipeUnsupported {
  pipe: string;
}
/**
 * `PLAN_EXPIRED` (8A Task 9b): `reason` `missing` (gone, used or never made), `expired` (at
 * `expiresAt`, Unix ms) or `beforeStart` (made before the server started).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PlanExpired".
 */
export interface PlanExpired {
  expiresAt?: number | null;
  reason: string;
}
/**
 * `PLAN_MISMATCH`: what was planned is not what is there now. Raised by two families:
 *
 * - **Plugins** (8A Task 9b): the plan's `digest` or `registry`, or the `installed` version
 *   or grants (a font catalog id taken since: `field: catalogIds`, its `rule`, the `entry`),
 *   changed since the plan (`fin-registry`'s `plan` and tree checks too).
 * - **Media** (host and worker disagree): a plan sample's `hash` or `malformed` hash, or none
 *   (`noSample`, `extraSample`) at `at` / output `frame` (`want` the host's, `got` the
 *   worker's; `what: audio` for an export's audio plan; `what: factsDigest` for an export's
 *   facts); a cache `cacheKey` (`expected` the host's `key`, the worker's `decoderClass`,
 *   `layout`, `audio`, `audioDecoder`, `audioClass`; `key` and `got` at a commit) or
 *   `cacheEntry` (`file`); a frame feed's `frames` (`planned` against the sample `table`'s
 *   count) or `display`, thumbnails' `sprites` (`expected` and `found`); a render manifest's
 *   `proxyInRender` (`assets`); `encoderQuality` (`backend`, `checkVersion`,
 *   `workerCheckVersion`, `stale`; or `pool: hwenc`); a caption's `glyphs` (`layout: null`, the
 *   `words` counts `{layout, shaped, plan}`, a `word`'s `plan` and `shaped` boxes `{line, x,
 *   width}`, or a `font` file's SHA-256 and `face`); an export file's `exportReport` (`what`
 *   differs: `expected`, `actual`; a container over the check's sample limit copies
 *   `MEDIA_LIMIT`'s `limit`, `max`, `value`).
 *
 * `expected`, `actual` and `found` are JSON values: their type is the fact's (`what` or
 * `reason` says which): a key, a digest or a class as text, a count as a number, a size as
 * `{width, height}`, an export fact as its report gives it. `audio` is the proxy's source
 * audio (`none`, `unavailable` or `{decoded: <class>}`). The relays: a worker's `fix`
 * (`job_error`), `retryable: true` from a preview frame's re-plan (`media/preview-frames.ts`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PlanMismatch".
 */
export interface PlanMismatch {
  actual?: unknown;
  asset?: string | null;
  assets?: string[] | null;
  /**
   * A rational time, as text.
   */
  at?: string | null;
  audio?: unknown;
  audioClass?: string | null;
  audioDecoder?: string | null;
  backend?: string | null;
  checkVersion?: number | null;
  decoderClass?: string | null;
  entry?: string | null;
  expected?: unknown;
  face?: number | null;
  field?: string | null;
  file?: string | null;
  fix?: string | null;
  font?: string | null;
  found?: unknown;
  frame?: number | null;
  got?: string | null;
  job?: string | null;
  key?: string | null;
  layout?: string | null;
  limit?: string | null;
  max?: number | null;
  plan?: unknown;
  planned?: number | null;
  pool?: string | null;
  reason: string;
  retryable?: boolean | null;
  rule?: string | null;
  shaped?: unknown;
  stale?: string | null;
  table?: number | null;
  value?: number | null;
  want?: string | null;
  what?: string | null;
  word?: number | null;
  words?: unknown;
  workerCheckVersion?: number | null;
}
/**
 * `PLUGINS_UNCONFINED`: a warning; the `plugin` profile runs unconfined on this `os` (`reason`,
 * as `SANDBOX_DISABLED`'s), with the count of `enabled` code plugins in `server.status`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginsUnconfined".
 */
export interface PluginsUnconfined {
  enabled?: number | null;
  os: string;
  profile: string;
  reason: string;
}
/**
 * `PLUGIN_ALREADY_INSTALLED` (8A Task 9b): the plan's `version` is the `installed` one, or an
 * update was not asked for; a bundled `id` installed from elsewhere; a refill whose registry
 * package changed (`reason: treeChanged`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginAlreadyInstalled".
 */
export interface PluginAlreadyInstalled {
  id?: string | null;
  installed?: string | null;
  reason?: string | null;
  version?: string | null;
}
/**
 * `PLUGIN_AUTHORITY_RETIRED` (sp8b Task 7): always `retryable: true`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginAuthorityRetired".
 */
export interface PluginAuthorityRetired {
  retryable: boolean;
}
/**
 * `PLUGIN_BUNDLED` (8A Task 9b): bundled plugin `id` updates with the app and cannot be
 * removed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginBundled".
 */
export interface PluginBundled {
  id: string;
}
/**
 * `PLUGIN_BUNDLED_MISMATCH` (8A Task 12c): a bundled plugin's files are not what the app was
 * built with (`reason: treeHash`, at staging), or the bundled `id`'s `version` was revoked for
 * it (a content read).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginBundledMismatch".
 */
export interface PluginBundledMismatch {
  id?: string | null;
  reason?: string | null;
  version?: string | null;
}
/**
 * `PLUGIN_COMMAND_RENAMED` (#727, owner decision (a) on #550): a version breaks the alias
 * window against the version before it, refused by the publish gate and by an update's plan.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginCommandRenamed".
 */
export interface PluginCommandRenamed {
  changes: NameChange[];
  /**
   * The version it was compared with.
   */
  from: string;
  /**
   * The plugin's id.
   */
  id: string;
  /**
   * The version refused.
   */
  version: string;
}
/**
 * One change the window refuses.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameChange".
 */
export interface NameChange {
  /**
   * The command of the version that names it (for `noAlias`, the new command; for
   * `removedEarly`, the removed one; for `notRemoved`, the one still naming it, else the
   * declared name).
   */
  command: string;
  /**
   * The spelling (for `noAlias` and `removedEarly`, the removed command's name; for
   * `notRemoved`, the declared name).
   */
  name: string;
  reason: NameChangeReason;
}
/**
 * `PLUGIN_COMMAND_REPOINTED` (#727, owner decision (b) on #550): a version offers a command
 * spelling that names another command of the plugin (a name set split or joined), refused by
 * the registry's publish gate against every published version and by the host's install plan
 * and commit against its record of names. Sets never merge.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginCommandRepointed".
 */
export interface PluginCommandRepointed {
  /**
   * The plugin's id.
   */
  id: string;
  names: RepointedName[];
  /**
   * The version refused; absent when the host's commit refuses it.
   */
  version?: string | null;
}
/**
 * One spelling offered for another command's set.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RepointedName".
 */
export interface RepointedName {
  /**
   * The command the version offers it for.
   */
  command: string;
  /**
   * The spelling, bare (`tidy`).
   */
  name: string;
  /**
   * The command its set names.
   */
  was: string;
}
/**
 * `PLUGIN_CONTRIBUTION_UNSUPPORTED` (8A Task 3): a contribution `kind` this host does not
 * consume (`hostApi`, and the `feature` id that would), or a code plugin's `models` in
 * developer mode (`plugin`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginContributionUnsupported".
 */
export interface PluginContributionUnsupported {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  feature?: string | null;
  hostApi?: string | null;
  kind: string;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
}
/**
 * `PLUGIN_CRASHED`: a plugin job's `WORKER_CRASHED` (`cause`) without a broken envelope (that
 * one is `PLUGIN_PROTOCOL`), so with none of its `protocol`, `item`, `scope`, `limit` or
 * `bytes`: the exit's facts, `stderrTail`, `resourceFault`, `abandoned`, `killed`, a warm
 * worker's `heldFiles`/`checkFailed`, a test-hooks worker's `foreign`, batch isolation's
 * `isolation`, `crashRuns`, `poisoned` (with an OOM's `used` and `sampled`), and `resourceHealthy`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginCrashed".
 */
export interface PluginCrashed {
  abandoned?: boolean | null;
  asset?: string | null;
  cause: string;
  checkFailed?: string | null;
  crashRuns?: number | null;
  exitCode?: number | null;
  fix?: string | null;
  foreign?: number | null;
  heldFiles?: string[] | null;
  isolation?: string | null;
  /**
   * A cold plugin job's item that crashed on every attempt (`plugins/host/cold.ts`).
   */
  item?: string | null;
  /**
   * The relays of a job's error (`jobs/workers.rs`): the job's id, a probe's asset.
   */
  job?: string | null;
  killed?: string | null;
  poisoned?: number | null;
  resourceFault?: boolean | null;
  resourceHealthy?: boolean | null;
  sampled?: boolean | null;
  signal?: string | null;
  stderrTail?: string | null;
  used?: number | null;
}
/**
 * `PLUGIN_CRASH_LOOP` (sp8b Tasks 4, 5; 8J Task 1): `plugin` crashed three times in ten
 * minutes and is stopped until a person enables it: on the whole server, or, when the error
 * names one, in the project `projectId` or for the library `libraryId` alone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginCrashLoop".
 */
export interface PluginCrashLoop {
  libraryId?: string | null;
  plugin: string;
  projectId?: string | null;
}
/**
 * `PLUGIN_DISABLED`: plugin `id` (a content read) or `plugin` (a run) is disabled.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginDisabled".
 */
export interface PluginDisabled {
  id?: string | null;
  plugin?: string | null;
}
/**
 * `PLUGIN_DOWNGRADE_REFUSED` (8A Task 9b): `version` is older than the `installed` one and
 * the downgrade was not allowed for that exact version; a downgrade of `id` that names no
 * version (`reason: noVersion`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginDowngradeRefused".
 */
export interface PluginDowngradeRefused {
  id?: string | null;
  installed?: string | null;
  reason?: string | null;
  version?: string | null;
}
/**
 * `PLUGIN_HOST_API` (#428, #742): the package's `hostApi` range (`wanted`) does not admit this
 * `host`'s API, or it requires feature ids the host lacks (`missing`, sorted). Exactly
 * `fin-plugin-api::Incompatible`, with the validator's relay keys.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginHostApi".
 */
export interface PluginHostApi {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  host: string;
  missing?: string[] | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
  wanted: string;
}
/**
 * `PLUGIN_HOST_TOO_OLD` (sp8 §6.1, #652): a registry version whose signed metadata this host
 * cannot use, refused before the download; the fix is to update Finisher.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginHostTooOld".
 */
export interface PluginHostTooOld {
  /**
   * The plugin's id.
   */
  id: string;
  /**
   * The signed keys this host does not understand (`kind` or `platforms` for a value it does
   * not know).
   */
  keys: string[];
  /**
   * The version refused.
   */
  version: string;
}
/**
 * `PLUGIN_MANIFEST_INVALID` (8A Tasks 2–3): a manifest or package that breaks a rule, at JSON
 * pointer `path` for `reason` (8H's pack shaders add `stageAbi`, `stageSource`,
 * `stageBinding`, `stagePasses`, `stageTextures`, `stageUniform` and `stageBounds`, and its
 * media files `fileUnreadable`); the rest name what the rule is about. Every key is optional: the
 * host's own refusals (a command's args schema that does not compile, a store folder's manifest
 * gone) carry only some, `fin-node`'s args compile carries none when the schema is not JSON.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginManifestInvalid".
 */
export interface PluginManifestInvalid {
  admits?: string | null;
  /**
   * An args or artifact schema's problem: where in the schema (`at`) and which (`problem`).
   */
  at?: string | null;
  bytes?: number | null;
  /**
   * The licence's class (`fin-plugin-api::LicenceClass`).
   */
  class?: string | null;
  column?: number | null;
  /**
   * The UI contributions' keys (plan 8K Tasks 2–3): the command a binding or tool names
   * (`commandUnknown`, `argUnknown`, `argPointer`, `fieldKind`, `fieldRange`, `toolGeometry`)
   * and the argument `pointer`; a live `source` (`liveSource`, `liveSourceUnknown`: as
   * written, any JSON); a host-context path `value` (`contextPath`); a link's allowed
   * `origins`; a kernel `param` (`kernelParamTitle`, `kernelParamInput`); a `surface` id
   * (`surfaceUnknown`); a handle's `shape` (`handleParts`, `shapeTarget`); a `slot` path
   * (`slotUndeclared`, `foreignSlot`); a tool's `geometry` argument (`toolGeometry`).
   */
  command?: string | null;
  count?: number | null;
  dir?: string | null;
  entry?: string | null;
  errors?: ManifestProblem[] | null;
  event?: string | null;
  feature?: string | null;
  features?: string[] | null;
  /**
   * `metadataMismatch`: the signed field the package disagrees with.
   */
  field?: string | null;
  /**
   * A package file the rule is about.
   */
  file?: string | null;
  geometry?: string | null;
  hook?: string | null;
  /**
   * Developer mode's `devPublisherRequired`: the id the manifest gives.
   */
  id?: string | null;
  /**
   * A message key.
   */
  key?: string | null;
  /**
   * An analyzer's artifact kind.
   */
  kind?: string | null;
  /**
   * `previewUndeclared`, `previewUnused`, `duplicatePreview`: the contribution kinds (plan 8K).
   */
  kinds?: string[] | null;
  license?: string | null;
  /**
   * A pack shader's problem (8H Task 3: `stageSource`, `stageBinding`) at a 1-based `line`
   * and `column` of its WGSL `file`, as `naga` reports it; a stage pass's `entry`.
   */
  line?: number | null;
  max?: number | null;
  /**
   * A file command's media type that is not in the host's table (`mediaType`) or is listed
   * twice (`duplicateMediaType`).
   */
  mediaType?: string | null;
  /**
   * 8K Task 6: a panel's bridge method (`panelMethod`, `panelDoc`), an editor's target
   * (`editorTarget`) and a panel's or pane's dock zone (`panelPlacement`, `duplicateZone`).
   */
  method?: string | null;
  model?: string | null;
  /**
   * A template, alias, command or file command name.
   */
  name?: string | null;
  /**
   * `hostApiTooLow`: the host API the features need (the lowest one the range admits is
   * `admits`); a file command's `permissionMissing`: the permission its direction needs
   * (`project:write`, `project:read` or `net`).
   */
  needs?: string | null;
  origins?: string[] | null;
  /**
   * The pointer of the name an alias (`aliasCollision`) or a file command (`nameTaken`)
   * collides with.
   */
  owner?: string | null;
  param?: string | null;
  /**
   * A JSON pointer into the manifest (`""`: the manifest itself).
   */
  path?: string | null;
  plugin?: string | null;
  pointer?: string | null;
  problem?: string | null;
  problems?: ManifestProblem[] | null;
  reason?: string | null;
  /**
   * A font catalog that does not merge: the catalog's rule and the entry it is about.
   */
  rule?: string | null;
  sha256?: string | null;
  shape?: string | null;
  slot?: string | null;
  source?: unknown;
  surface?: string | null;
  target?: string | null;
  value?: string | null;
  /**
   * `versionMismatch`: the version asked for; the host's refusal: the plugin's version.
   */
  version?: string | null;
  zone?: string | null;
}
/**
 * `PLUGIN_NODE_VERSION` (#535): the plugin's Node range (`wanted`) does not admit the `node`
 * this host runs plugins on (`fin-plugin-api::NodeExcluded`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginNodeVersion".
 */
export interface PluginNodeVersion {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  node: string;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
  wanted: string;
}
/**
 * `PLUGIN_NOT_ENABLED_FOR_PROJECT` (fc §4.6, 8I Task 4): a call to a command, surface or content
 * of `plugin` in project `projectId`, where `by` does not enable it (the first term, in the
 * order of [`PluginNotEnabledBy`], that narrows it out); pins and renders are untouched. A call
 * that names no project has no `projectId`: only `managed` narrows it (8I Task 11b). `kind`: the
 * contribution kind `managed` forbids, served from no pack (8I Task 11c).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginNotEnabledForProject".
 */
export interface PluginNotEnabledForProject {
  by: PluginNotEnabledBy;
  kind?: string | null;
  plugin: string;
  projectId?: string | null;
}
/**
 * `PLUGIN_NOT_FOUND`: no such plugin, version, command or package. A registry lists no `id`
 * (`version`) in `registryId`, or no trusted `target`; a request names no plugin (`reason`:
 * `noVia`, `noVersion`, `pluginId`, `notBundled`, or a plugin id's parse error); a plugin's
 * folder or store package is gone (`plugin`, `reason`: `devDir`, `storeDir`, `manifest`; `path`
 * for developer mode); a job names a `version` that is not the `installed` one; a command
 * `name` no enabled plugin serves (`fin` adds the commands or plugin ids `available`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginNotFound".
 */
export interface PluginNotFound {
  asset?: string | null;
  available?: string[] | null;
  fix?: string | null;
  id?: string | null;
  installed?: string | null;
  /**
   * Relayed when a job ends with this code (its id, the asset it stood on, the fix).
   */
  job?: string | null;
  name?: string | null;
  path?: string | null;
  plugin?: string | null;
  reason?: string | null;
  registryId?: string | null;
  target?: string | null;
  version?: string | null;
}
/**
 * `PLUGIN_NOT_INSTALLED` (8A Task 9b): nothing installed under `id`, or a removal or content
 * read whose `reason` (`id`, `version`, `dir`) does not name an installed package.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginNotInstalled".
 */
export interface PluginNotInstalled {
  id?: string | null;
  reason?: string | null;
}
/**
 * `PLUGIN_PLATFORM` (#481): the package's `platforms` (sorted, once each; a registry's may hold
 * one this host does not know) do not include this host's `platform`; the host's run of a code
 * plugin with no executable for it names the `plugin` instead of `platforms`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginPlatform".
 */
export interface PluginPlatform {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  platform: string;
  platforms?: string[] | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
}
/**
 * `PLUGIN_REVOKED` (8A Task 9b): a version a signed advisory revoked (`id`, `version`), or a
 * running plugin stopped for it (`plugin`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginRevoked".
 */
export interface PluginRevoked {
  id?: string | null;
  plugin?: string | null;
  version?: string | null;
}
/**
 * `PLUGIN_RUNTIME_UNAVAILABLE`: no runtime for this plugin here. A code plugin (`id`, `kind:
 * code`) on a server without one; a plugin that is not a code plugin or names a `runtime` this
 * host does not run (`plugin`, `reason: notCode`); a folder `path` Node's permission flags
 * cannot take (`reason: pathCharacter`, `runtime: node`); a retired process holding its
 * temporary directory (`reason: tmpInUse`); a server that serves no plugin calls (`method`) or
 * commands (`{}`). `fin-plugin test` adds why it cannot start one (`reason`, `need`, `exec`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginRuntimeUnavailable".
 */
export interface PluginRuntimeUnavailable {
  asset?: string | null;
  exec?: string | null;
  fix?: string | null;
  id?: string | null;
  /**
   * Relayed when a job ends with this code (its id, the asset it stood on, the fix).
   */
  job?: string | null;
  kind?: string | null;
  method?: string | null;
  need?: string | null;
  path?: string | null;
  plugin?: string | null;
  reason?: string | null;
  /**
   * The manifest's runtime type; `null` when it names none.
   */
  runtime?: string | null;
}
/**
 * `PLUGIN_TIMEOUT`: a plugin job's `WORKER_HUNG` or `JOB_TIMEOUT` (`cause`: the exit's facts,
 * or a kind hook's `hook` and `timeoutS`); or a command `name` that did not finish within its
 * manifest's `timeoutS` (`plugins/host/command-run.ts` `commandTimeout`, no `cause`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginTimeout".
 */
export interface PluginTimeout {
  asset?: string | null;
  cause?: string | null;
  exitCode?: number | null;
  hook?: string | null;
  /**
   * The relays of a job's error (`jobs/workers.rs`): the job's id, a probe's asset.
   */
  job?: string | null;
  limitMs?: number | null;
  name?: string | null;
  /**
   * `fin plugin test`'s cancel check (`profiles/judge.rs`): `reason: cancel`, `limitMs`.
   */
  reason?: string | null;
  signal?: string | null;
  /**
   * A surface's render (`plugin.ui`, 8K Task 8): the surface's id, with `name` `<plugin>:<surface>`.
   */
  surface?: string | null;
  timeoutS?: number | null;
}
/**
 * `PLUGIN_TX_INVALID` (sp8b Task 9): the transaction command `name` returned is refused, with
 * fin-core's refusals as `problems` (each an error: `{code, message, details}`); inside them,
 * fin-core's own `PLUGIN_TX_INVALID` names the `reason` (`absolutePath`, `readOnlyCommand`) and
 * the `op` index, never the path.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginTxInvalid".
 */
export interface PluginTxInvalid {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  name?: string | null;
  op?: number | null;
  problems?: TxProblem[] | null;
  reason?: string | null;
}
/**
 * One of fin-core's refusals of a plugin's transaction: an error, `{code, message, details,
 * fix?, class?}` (`class`: the server's wire stamp, #323 Task 3b, which reaches nested errors).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TxProblem".
 */
export interface TxProblem {
  class?: string | null;
  code: string;
  details?: unknown;
  fix?: string | null;
  message: string;
}
/**
 * `POISON_ITEM` (an item error, `jobs/retry.ts`): the `item` crashed the worker alone; `cause`
 * is the crash's code.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PoisonItem".
 */
export interface PoisonItem {
  asset?: string | null;
  cause: string;
  fix?: string | null;
  item: string;
  job?: string | null;
}
/**
 * `POLICY_BUSY`: the project whose writes did not finish, and how long the change waited.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PolicyBusy".
 */
export interface PolicyBusy {
  projectId: string;
  waitedMs: number;
}
/**
 * `PREVIEW_STALLED` (6F Global Constraints, Decision 14): the browser preview's video or audio
 * could not keep up (the audio rings ran dry, more read cursors than span slots, a source still
 * being made or unreadable). A notice the engine raises, never thrown: the scheduler holds video
 * rather than play silence silently.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PreviewStalled".
 */
export interface PreviewStalled {
  /**
   * The asset, when one is to blame.
   */
  asset?: string | null;
  /**
   * The code of the failure behind it (`source`, `read`).
   */
  cause?: string | null;
  /**
   * The item that is silent (`cursors`).
   */
  item?: string | null;
  /**
   * The job making the asset's audio (`making`).
   */
  job?: string | null;
  /**
   * How long it stalled, in milliseconds (0 when not measured).
   */
  millis: number;
  /**
   * Why: audio's `underrun`, `cursors`, `making`, `source` or `read`; video's `decoders`.
   */
  reason?: string | null;
  /**
   * `video` or `audio`.
   */
  what: string;
}
/**
 * `PREVIEW_UNSUPPORTED` (6F Global Constraints, Decision 23): the browser preview engine refuses
 * to mount on a page without every API it needs; the fix names the fallback player
 * (server-rendered scrub frames and the `540` proxy in a `<video>` element).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PreviewUnsupported".
 */
export interface PreviewUnsupported {
  /**
   * What is missing, in this order: `webgpu`, `webcodecs`, `crossOriginIsolated`,
   * `audioWorklet`, `offscreenCanvas`.
   */
  missing: string[];
}
/**
 * `PRICING_UNKNOWN`: no price for the `provider`'s `model`; for Codex on an API key, `reason:
 * "serviceTier"` and the unpriced `tier` (plan 7E Task 13, Decision 11).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PricingUnknown".
 */
export interface PricingUnknown {
  harness?: string | null;
  model: string;
  provider: string;
  reason?: string | null;
  tier?: string | null;
}
/**
 * `PRIVATE_FILE_UNSAFE`: the file and what lets another account read it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PrivateFileUnsafe".
 */
export interface PrivateFileUnsafe {
  path: string;
  problems: string[];
}
/**
 * `PROFILE_CHANGED` (a status warning, fc §4.7): the active profile `id` that `layer` switched on
 * no longer matches its pin, so it stopped applying until the person switches it on again.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProfileChanged".
 */
export interface ProfileChanged {
  id: string;
  layer: CustomiseLayer;
}
/**
 * `PROFILE_UNKNOWN` (fc §4.7): no installed pack or `@local` pack defines the profile `id`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProfileUnknown".
 */
export interface ProfileUnknown {
  id: string;
}
/**
 * `PROJECT_COPY`: the folder at `path` is a copy of project `projectId`, whose `original`
 * this server uses.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectCopy".
 */
export interface ProjectCopy {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  original: string;
  path: string;
  projectId: string;
}
/**
 * `PROJECT_DB_MISMATCH`: the database at `path` is project `dbProjectId`'s, not `projectId`'s.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectDbMismatch".
 */
export interface ProjectDbMismatch {
  asset?: string | null;
  dbProjectId: string;
  fix?: string | null;
  job?: string | null;
  path: string;
  projectId: string;
}
/**
 * `PROJECT_DB_MISSING`: project `projectId`'s database at `path` is gone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectDbMissing".
 */
export interface ProjectDbMissing {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  path: string;
  projectId: string;
}
/**
 * `PROJECT_DIR_UNWRITABLE`: a write into the project folder at `path` failed (`reason`, the
 * I/O error; `branch` for an export), or the server's project folder `root` (null: none is
 * set) cannot be used (`error`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectDirUnwritable".
 */
export interface ProjectDirUnwritable {
  asset?: string | null;
  branch?: string | null;
  error?: string | null;
  fix?: string | null;
  job?: string | null;
  path?: string | null;
  reason?: string | null;
  root?: string | null;
}
/**
 * `PROJECT_EXISTS`: a project at `path` already, or every folder for `name` in `root` taken.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectExists".
 */
export interface ProjectExists {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  name?: string | null;
  path?: string | null;
  root?: string | null;
}
/**
 * `PROJECT_HOOKS_UNTRUSTED`: a warning; the project's hooks file does not apply (`status`:
 * `untrusted`, `changed`, or `trusted` with a `reason` such as `late`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectHooksUntrusted".
 */
export interface ProjectHooksUntrusted {
  projectId: string;
  reason?: string | null;
  status: string;
}
/**
 * `PROJECT_INVALID`: the project file at `path` does not read.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectInvalid".
 */
export interface ProjectInvalid {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  path: string;
}
/**
 * `PROJECT_NOT_FOUND`: no project in a folder (`dir`, `path`, or `fin`'s `cwd` it searched
 * up from), no project of this id (`projectId`), or a folder that now holds another project
 * (`reason: changed`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectNotFound".
 */
export interface ProjectNotFound {
  asset?: string | null;
  cwd?: string | null;
  dir?: string | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  path?: string | null;
  projectId?: string | null;
  reason?: string | null;
}
/**
 * `PROJECT_ORIGINAL_UNREACHABLE`: the `original` of project `projectId` cannot be reached to
 * tell whether `path` is a copy: whether its parent is reachable, and the unmounted mount it
 * is under (`originalMount`, `originalMountNetwork`; null when none).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectOriginalUnreachable".
 */
export interface ProjectOriginalUnreachable {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  original: string;
  originalMount?: string | null;
  originalMountNetwork?: boolean | null;
  originalParentReachable: boolean;
  path: string;
  projectId: string;
}
/**
 * `PROJECT_READ_ONLY`: the project or `branch` is read-only for `reason` (`LEASE_HELD` by
 * `holder`, `LEASE_LOST` for a `cause`, `CATCHING_UP` with the ordering rule's remaining
 * wait as `retryAfterMs`, `REMOTE_OWNER`, a subtree's `scope`, a seed's `seedBranch` and the
 * code its rebuild failed with as `seedRebuildFailed`); a write across several names the
 * `branches` refused. The server's hash and relink refusals name
 * the `asset` alone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProjectReadOnly".
 */
export interface ProjectReadOnly {
  asset?: string | null;
  branch?: string | null;
  branches?: string[] | null;
  cause?: string | null;
  fix?: string | null;
  holder?: string | null;
  job?: string | null;
  line?: number | null;
  projectId?: string | null;
  reason?: string | null;
  retryAfterMs?: number | null;
  scope?: string | null;
  seedBranch?: string | null;
  seedRebuildFailed?: string | null;
}
/**
 * `PROTOCOL_ERROR` (`fin`'s client): a frame `fin` cannot read (`frame`, any JSON), or a line
 * past `max` bytes from the `endpoint`; a commit sent then names its `txId` (it may or may
 * not have landed).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProtocolError".
 */
export interface ProtocolError {
  endpoint?: string | null;
  frame?: unknown;
  max?: number | null;
  txId?: string | null;
}
/**
 * `PROTOCOL_MISMATCH`: the versions each side speaks: one each (`server`, `null` when it says
 * none; `client`), with where `fin` read the server's (`infoFile`, `endpoint`), or the
 * handshake's ranges.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProtocolMismatch".
 */
export interface ProtocolMismatch {
  client?: number | null;
  clientRange?: ProtocolRange | null;
  endpoint?: string | null;
  infoFile?: string | null;
  server?: number | null;
  serverRange?: ProtocolRange | null;
}
/**
 * A range of protocol versions.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProtocolRange".
 */
export interface ProtocolRange {
  max: number;
  min: number;
}
/**
 * `PROVIDER_ACCOUNT_CHANGED`: the CLI (`harness`) is signed in to another account
 * (`accountHash`, when known); one that cannot be told apart (`reason: noAccountLabel`); a
 * recorded account that cannot be read (`reason: stateUnreadable`, its `cause`); a change that
 * already waits (`reason: changeWaiting`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderAccountChanged".
 */
export interface ProviderAccountChanged {
  accountHash?: string | null;
  cause?: string | null;
  harness?: string | null;
  reason?: string | null;
}
/**
 * `PROVIDER_AMBIGUOUS` (fc §4.5): several plugins provide `capability`, no layer sets
 * `defaults.provider.<capability>` and no bundled one decides; `candidates` are their ids.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderAmbiguous".
 */
export interface ProviderAmbiguous {
  candidates: string[];
  capability: string;
}
/**
 * `PROVIDER_AUTH`: a CLI (`harness`) not signed in or refused (`reason`: `signedOut`,
 * `notLoggedIn`, `noAccount`, `unsupportedAccount` with its `authMethod`, `unsupportedProvider`
 * with the `provider`), a failed turn's facts; no OpenRouter key (`provider`), or one refused
 * (`status`, `providerCode`, `reason: credits`); a session not running gets no key (`sessionId`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderAuth".
 */
export interface ProviderAuth {
  authMethod?: string | null;
  codexErrorInfo?: string | null;
  harness?: string | null;
  provider?: string | null;
  providerCode?: unknown;
  reason?: string | null;
  sessionId?: string | null;
  status?: number | null;
  subtype?: string | null;
  terminalReason?: string | null;
}
/**
 * `PROVIDER_EXITED`: the provider process exited (`code`, `signal`, null when not known) or never
 * started; its input closed before a `method` was sent or answered (`reason`: `eof`, `closed`);
 * no transcript to resume (`reason: transcriptLost`, Codex's `threadId`, Claude Code's `detail`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderExited".
 */
export interface ProviderExited {
  code?: number | null;
  detail?: string | null;
  harness?: string | null;
  instance?: string | null;
  method?: string | null;
  reason?: string | null;
  signal?: string | null;
  threadId?: string | null;
}
/**
 * `PROVIDER_OVERLOADED`: a failed turn's facts; a model stream that failed (`status`,
 * `providerCode`), was cut short (`cause`, the error's name), or stalled for `idleMs`; a stream
 * that ended with an error sends `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderOverloaded".
 */
export interface ProviderOverloaded {
  cause?: string | null;
  codexErrorInfo?: string | null;
  harness?: string | null;
  idleMs?: number | null;
  providerCode?: unknown;
  status?: number | null;
  subtype?: string | null;
  terminalReason?: string | null;
}
/**
 * `PROVIDER_PROTOCOL`: a CLI's or model server's message Finisher cannot map. A line that does
 * not fit (`what`, `issue`, `got`, `length`, `maxBytes`, `error`, `keys`), a JSON-RPC message
 * (`method`, `id`, `requestId`, `reason`, `rpcError`: Codex's error object), a tool run without
 * approval (`tool`, `why`), a step that did not answer (`step`, `timeoutMs`, `exitCode`), a turn
 * that ended in an unknown `turnStatus`, an event `type` the contract refuses; the model server's
 * refusal (`status`, `providerCode`) or a list too large (`max`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderProtocol".
 */
export interface ProviderProtocol {
  error?: string | null;
  exitCode?: number | null;
  got?: string | null;
  harness?: string | null;
  /**
   * A request's id (a string or an integer).
   */
  id?: unknown;
  issue?: string | null;
  keys?: string[] | null;
  kind?: string | null;
  length?: number | null;
  max?: number | null;
  maxBytes?: number | null;
  method?: string | null;
  providerCode?: unknown;
  reason?: string | null;
  /**
   * The id of the server request that could not be decoded (a string or an integer).
   */
  requestId?: unknown;
  /**
   * Codex's JSON-RPC error object, as it sent it.
   */
  rpcError?: unknown;
  sessionId?: string | null;
  status?: number | null;
  step?: string | null;
  timeoutMs?: number | null;
  tool?: string | null;
  turnStatus?: string | null;
  type?: string | null;
  what?: string | null;
  why?: string | null;
}
/**
 * `PROVIDER_RATE_LIMITED`: a failed turn's facts; the model server's (`retryAfterMs`, null when
 * it named no wait).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderRateLimited".
 */
export interface ProviderRateLimited {
  codexErrorInfo?: string | null;
  harness?: string | null;
  providerCode?: unknown;
  retryAfterMs?: number | null;
  status?: number | null;
  subtype?: string | null;
  terminalReason?: string | null;
}
/**
 * `PROVIDER_UNAVAILABLE`: a provider that cannot be used now (`reason`: `disabled`,
 * `notBundled`, `previousProcessAlive`, `rollbackNotBuilt`, `turnError`, …), named by `harness`
 * (a CLI) or `provider` (`local`, `openrouter`); a model server's base URL (`preset`,
 * `protocol`) or answer (`status`); a process that would not run (`cause`, `syscall`, `name`,
 * `exitCode`); a CLI home that reaches a session's folders (`folder`, `at`, a home variable's
 * `name`); Codex's exec-policy allows (`count`, `files`); Codex's code-mode host (`at`, the path
 * checked; for a mismatch the `version` Codex reports and the one its install `reported`, #831);
 * Claude Code's auto mode (`reported`, `version`) or Git Bash (`gitBash`); a failed turn's facts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderUnavailable".
 */
export interface ProviderUnavailable {
  at?: string | null;
  cause?: string | null;
  codexErrorInfo?: string | null;
  count?: number | null;
  exitCode?: number | null;
  files?: ExecPolicyFile[] | null;
  folder?: string | null;
  gitBash?: string | null;
  harness?: string | null;
  instance?: string | null;
  name?: string | null;
  preset?: string | null;
  protocol?: string | null;
  provider?: string | null;
  reason?: string | null;
  reported?: string | null;
  status?: number | null;
  subtype?: string | null;
  syscall?: string | null;
  terminalReason?: string | null;
  version?: string | null;
}
/**
 * One Codex exec-policy rules file with allow rules (`codex/exec-rules.ts` `AllowRulesFile`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExecPolicyFile".
 */
export interface ExecPolicyFile {
  count: number;
  /**
   * Why the file counts as one allow without being read through.
   */
  failed?: string | null;
  /**
   * Where `path` is relative to: `system`, `codexHome`, `workspace`.
   */
  in: string;
  path: string;
}
/**
 * `PROVIDER_VERSION`: the CLI (`harness`) below its `floor`, not the `pinned` one, or lacking
 * what Finisher needs (`missing`, the `item`, the `version` it reports): an isolation gap (a
 * layer's `kind`, `path`, `name`), a thread's sandbox plan (`reason`, `mode`, `sandbox`,
 * `approvalPolicy`, `approvalsReviewer`), a refused thread start (`rpcError`, its message), a
 * probe that did not answer in `timeoutMs`, an MCP server's `status`, a version it `got`, the
 * protocol types or paths a Codex schema `changed` against the pinned one (#874).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProviderVersion".
 */
export interface ProviderVersion {
  approvalPolicy?: string | null;
  approvalsReviewer?: string | null;
  changed?: string[] | null;
  /**
   * The probe's exit (`code`, `signal`) before its answer, init or result; the probe turn's
   * `cost` (USD).
   */
  code?: number | null;
  cost?: number | null;
  floor?: string | null;
  got?: string | null;
  harness?: string | null;
  item?: string | null;
  kind?: string | null;
  missing?: string | null;
  mode?: string | null;
  name?: string | null;
  path?: string | null;
  pinned?: string | null;
  reason?: string | null;
  rpcError?: string | null;
  sandbox?: string | null;
  signal?: string | null;
  status?: string | null;
  timeoutMs?: number | null;
  userAgent?: string | null;
  version?: string | null;
}
/**
 * `PROXY_UNAVAILABLE` (6B-1 Task 14): the `tier` proxy of `asset` is being made, by `job` when
 * the caller may see it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ProxyUnavailable".
 */
export interface ProxyUnavailable {
  asset: string;
  fix?: string | null;
  job?: string | null;
  tier: string;
}
/**
 * `REBUILD_DEFERRED`: a damaged database (`projectId`'s at `path`, `problem`) or a seed that
 * differs waits for the project folder to read in full; `importError` the import's error
 * (any JSON: an error of its own).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RebuildDeferred".
 */
export interface RebuildDeferred {
  asset?: string | null;
  fix?: string | null;
  importError: unknown;
  job?: string | null;
  path?: string | null;
  problem?: string | null;
  projectId?: string | null;
}
/**
 * `REBUILD_WOULD_LOSE`: a rebuild from the folder would drop `missing` records this database
 * exported (through `exportedThrough`; the folder rebuilds through `rebuiltThrough`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RebuildWouldLose".
 */
export interface RebuildWouldLose {
  asset?: string | null;
  exportedThrough: number;
  fix?: string | null;
  job?: string | null;
  missing: number;
  rebuiltThrough: number;
}
/**
 * `RECORD_TOO_LARGE` (export): record `txId` at `seq` on `branch` is `bytes` long, past a
 * segment's `limit`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RecordTooLarge".
 */
export interface RecordTooLarge {
  asset?: string | null;
  branch: string;
  bytes: number;
  fix?: string | null;
  job?: string | null;
  limit: number;
  seq: number;
  txId: string;
}
/**
 * `REGISTRY_AMBIGUOUS`: several `registries` list plugin `id`, or the `registry` it was
 * installed from has another root now (`reason: rootChanged`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryAmbiguous".
 */
export interface RegistryAmbiguous {
  id: string;
  reason?: string | null;
  registries?: string[] | null;
  registry?: string | null;
}
/**
 * `REGISTRY_EXISTS`: a registry `id` is added already; the editor's folder holds one (`{}`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryExists".
 */
export interface RegistryExists {
  id?: string | null;
}
/**
 * `REGISTRY_INVALID`: a registry whose metadata or files break a rule, by `reason` (`parse`
 * of `role`, `tooLarge` over `max` at `path`, `tooManyRoots`, `tooManyDelegations`, `badPath`,
 * `layout`, `custom` and `package` of `target`, `advisories` of `target` and its `field`,
 * `config`, `freshness`, `id`, `noRoot`, `rootSha256`, `trustStore`, `inUse` by registry `id`,
 * …). Every key is optional: `registry.list` names a registry it cannot open with
 * `{id, code, message}` only, which reads as `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryInvalid".
 */
export interface RegistryInvalid {
  /**
   * The advisory's field; `null` when the file does not parse.
   */
  field?: string | null;
  id?: string | null;
  max?: number | null;
  path?: string | null;
  reason?: string | null;
  role?: string | null;
  target?: string | null;
}
/**
 * `REGISTRY_NOT_FOUND`: no registry `id`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryNotFound".
 */
export interface RegistryNotFound {
  id: string;
}
/**
 * `REGISTRY_STALE` (a warning): `role`'s metadata expired `days` ago, within the relaxed
 * policy's `maxStaleDays`; in `fin plugin ls`, `plugin`'s `registry` is `days` past its expiry.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryStale".
 */
export interface RegistryStale {
  days: number;
  maxStaleDays?: number | null;
  plugin?: string | null;
  registry?: string | null;
  role?: string | null;
}
/**
 * `REGISTRY_UNREACHABLE`: the registry's file `path` is missing (`reason: notFound`) or
 * cannot be read (`reason`: the transport's words).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryUnreachable".
 */
export interface RegistryUnreachable {
  path?: string | null;
  reason?: string | null;
  /**
   * The role being fetched, when a transport error is wrapped in a TUF one
   * (`fin-registry` `tuf/error.rs` adds it to whatever the inner error maps to).
   */
  role?: string | null;
}
/**
 * `REGISTRY_UNTRUSTED`: the root's SHA-256 is `got`, not the pinned `expected`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RegistryUntrusted".
 */
export interface RegistryUntrusted {
  expected: string;
  got: string;
}
/**
 * `REPLAY_FAILED`: committed tx `txId` does not replay (`cause`, the replay's error: any
 * JSON, an error of its own), or a stored record is not the row it is stored as (`seq`,
 * `branch` against the record's `recordSeq`, `recordTxId`, `recordBranch`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReplayFailed".
 */
export interface ReplayFailed {
  asset?: string | null;
  branch?: string | null;
  cause?: unknown;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  recordBranch?: string | null;
  recordSeq?: number | null;
  recordTxId?: string | null;
  segment?: string | null;
  seq?: number | null;
  txId: string;
}
/**
 * `RESOURCE_STUCK`: a resource `pool` (`io:…`) that abandoned processes hold, at submit; or a
 * queued `job` whose last attempt's process did not exit (`reason: abandoned`) within
 * `waitedMs`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ResourceStuck".
 */
export interface ResourceStuck {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  pool?: string | null;
  reason?: string | null;
  waitedMs?: number | null;
}
/**
 * `RESULT_TOO_LARGE` (fin-jobs): a worker's answer too large for the envelope (`{}`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ResultTooLarge".
 */
export interface ResultTooLarge {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `REVIEW_CLOSED`: the item and the state it is in.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewClosed".
 */
export interface ReviewClosed {
  itemId: string;
  state: string;
}
/**
 * `REVIEW_HAS_CONFLICTS`: the item and the merge's `CONFLICT` `conflicts`, as the store made them.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewHasConflicts".
 */
export interface ReviewHasConflicts {
  conflicts: unknown;
  itemId: string;
}
/**
 * `REVIEW_LIMIT`: a project's open items (`projectId`), or an item's comments (`itemId`,
 * `reason: comments`), and the `max`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewLimit".
 */
export interface ReviewLimit {
  itemId?: string | null;
  max: number;
  projectId?: string | null;
  reason?: string | null;
}
/**
 * `REVIEW_NOT_FOUND`: the item's id as asked (`null` when the request named none that is text).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewNotFound".
 */
export interface ReviewNotFound {
  itemId?: string | null;
}
/**
 * `REVIEW_STALE`: a decision on an old view (`snapshot` the item's, `stale`, the `plan` it
 * lists now), or `reason`: `replan` (a planner's moving branch names `source` and `target`,
 * and the item only when it has one), `rewound`, `truncated`, `scopeChanged`,
 * `acceptedDropped` and `rejectedUndropped` (`txIds`), `dropUnknown` (`txId`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewStale".
 */
export interface ReviewStale {
  itemId?: string | null;
  /**
   * The review's plan as it stands (the `reviews` contract's `ReviewPlan`), or `null`.
   */
  plan?: unknown;
  reason?: string | null;
  /**
   * The item's snapshot (`{sourceSeq, targetSeq, …}`), `null` before its first.
   */
  snapshot?: unknown;
  source?: string | null;
  stale?: boolean | null;
  target?: string | null;
  txId?: string | null;
  txIds?: string[] | null;
}
/**
 * `REVIEW_UNDECIDED`: the item, its count of undecided transactions, and `reason:
 * nothingAccepted` when none is accepted (`fin review merge` reads it for its fix).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ReviewUndecided".
 */
export interface ReviewUndecided {
  itemId: string;
  pending: number;
  reason?: string | null;
}
/**
 * `REV_GAP` (`fin-wasm` `core::session`): a subscribed item is not the session's next revision,
 * so nothing was applied. The client reads the branch again (`snapshot.get`) and subscribes from
 * its rev; `packages/preview` does that by itself.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RevGap".
 */
export interface RevGap {
  /**
   * The item's rev.
   */
  got: number;
  /**
   * The session's rev.
   */
  have: number;
}
/**
 * `REV_UNAVAILABLE` (fin-store `project_at`): `branch` cannot be read at `rev` (its `head`
 * rev), `reason` `afterHead` or `folded`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RevUnavailable".
 */
export interface RevUnavailable {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  head: number;
  job?: string | null;
  reason: string;
  rev: number;
}
/**
 * `ROLE_INVALID`: the role `file`'s `field` (`""` for the file) is wrong (`reason`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RoleInvalid".
 */
export interface RoleInvalid {
  field: string;
  file: string;
  reason: string;
}
/**
 * `ROLE_UNKNOWN`: no `role` of that name, or one the `parentRole` may not spawn; `roles`, the
 * ones that may be named.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RoleUnknown".
 */
export interface RoleUnknown {
  parentRole?: string | null;
  role: string;
  roles: string[];
}
/**
 * `ROLLBACK_INCOMPLETE` (#571): an `agent rollback` undid the session's transactions, but
 * what follows them failed after a retry; a warning in the rollback's answer.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RollbackIncomplete".
 */
export interface RollbackIncomplete {
  /**
   * Each write that failed, with its error.
   */
  failed: string[];
  /**
   * The session rolled back.
   */
  session: string;
}
/**
 * `ROOT_DROP_SUSPECT`: the files live before the listing and those it would mark gone; none as a warning.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RootDropSuspect".
 */
export interface RootDropSuspect {
  gone?: number | null;
  live?: number | null;
}
/**
 * `ROOT_UNMOUNTED`: (a `library.status` warning) the directory that is not mounted; none for the root.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RootUnmounted".
 */
export interface RootUnmounted {
  asset?: string | null;
  dir?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
}
/**
 * `ROOT_VOLUME_CHANGED`: (a `library.status` warning) the directory on another volume; none for the root.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RootVolumeChanged".
 */
export interface RootVolumeChanged {
  asset?: string | null;
  dir?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
}
/**
 * `RULE_DENIED`: a command rule refuses `command` (`rule`, its `layer` and `source`; `matchedAs`,
 * the old or sibling name it matched through); a workspace tool's call in the provider requests'
 * words (`builtin/workspace-rules.ts`: `reason`, and `rule` and `layer` when a rule decided).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "RuleDenied".
 */
export interface RuleDenied {
  command?: string | null;
  layer?: string | null;
  matchedAs?: string | null;
  reason?: string | null;
  rule?: string | null;
  source?: string | null;
}
/**
 * `SANDBOX_DISABLED`: a warning; the `profile` runs unconfined on this `os` (`reason`:
 * `landlockDisabled`, `profileNotReady`, `spawnerUnconfined`); the worker profile's names the
 * job host's spawner (`sandbox`); a CLI session whose home cannot be granted (`reason:
 * cliHomeNotGranted`, `cliHome: notGranted`, the owner `question` it waits on;
 * `agent/sandbox.ts` `cliHomeWarning`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SandboxDisabled".
 */
export interface SandboxDisabled {
  cliHome?: string | null;
  os: string;
  profile: string;
  question?: string | null;
  reason: string;
  sandbox?: string | null;
}
/**
 * `SANDBOX_ENV` (7C): the environment a session's process or a probe would run with is wrong
 * (a variable that never passes, a wrong value, a missing `HOME` or `TMPDIR`): a bug, refused
 * before the process starts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SandboxEnv".
 */
export interface SandboxEnv {
  /**
   * The variable.
   */
  name: string;
  /**
   * What is wrong with it.
   */
  reason?: string | null;
  /**
   * The session, when one is starting.
   */
  sessionId?: string | null;
}
/**
 * `SANDBOX_NETWORK_UNFILTERED` (#441): on Windows the no-network firewall filter is missing (or
 * its state cannot be read), so a sandboxed container without network can tell an open port of
 * the host from a closed one. A warning; the fix is `finisherd sandbox network install`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SandboxNetworkUnfiltered".
 */
export interface SandboxNetworkUnfiltered {
  /**
   * The engine's error, for `statusUnreadable`.
   */
  error?: string | null;
  /**
   * The host's OS (`windows`).
   */
  os: string;
  reason: NetworkUnfilteredReason;
}
/**
 * `SANDBOX_UNAVAILABLE`: the `profile`'s sandbox cannot be applied on this `os`, which lacks
 * `need` (a CLI session's, with its `harness` and `sessionId`; a process that could not start,
 * the `program`; a warm worker's grant, the `step`); the job host's spawner refused a helper
 * (fin-node's `host_error`, relayed unchanged by `jobs/helpers.ts`: `reason`, `error`); the Windows no-network filter could not be changed (the console's `exit`, `status` or
 * `installed`, and `stderr`); a warning's relays (`enabled`, `sandbox`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SandboxUnavailable".
 */
export interface SandboxUnavailable {
  asset?: string | null;
  enabled?: number | null;
  error?: string | null;
  exit?: number | null;
  fix?: string | null;
  harness?: string | null;
  installed?: boolean | null;
  job?: string | null;
  need?: string | null;
  os?: string | null;
  profile?: string | null;
  program?: string | null;
  reason?: string | null;
  sandbox?: string | null;
  sessionId?: string | null;
  status?: string | null;
  stderr?: string | null;
  step?: string | null;
}
/**
 * `SAVED_PROMPT_UNKNOWN`: no saved prompt `name`; `prompts`, the ones there are.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SavedPromptUnknown".
 */
export interface SavedPromptUnknown {
  name: string;
  prompts: string[];
}
/**
 * `SCHEMA_VERSION`: a document of a model schema this code cannot read or upgrade: a
 * `kind` (`record`, `snapshot`, …) at `schemaVersion` with no step to `supported`, or one
 * that is a pre-release format (`txId` as stored: any JSON); a transaction or ops at
 * `actual` where `expected` is read (`reason` `skewBreaking`, `assetLocation`,
 * `newInSchema9`; the `op` and `opIndex` it fails at); a project file's (`path`); `fin`'s
 * probed `field`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SchemaVersion".
 */
export interface SchemaVersion {
  actual?: number | null;
  asset?: string | null;
  baseRev?: number | null;
  expected?: number | null;
  field?: string | null;
  fix?: string | null;
  job?: string | null;
  kind?: string | null;
  line?: number | null;
  op?: string | null;
  opIndex?: number | null;
  path?: string | null;
  reason?: string | null;
  schemaVersion?: number | null;
  segment?: string | null;
  seq?: number | null;
  supported?: number | null;
  txId?: unknown;
}
/**
 * `SCOPE_DENIED`: the RPC `tag`, the `scopes` it needed that the credential lacks (empty when
 * the refusal is not a missing scope), the `principal` kind, and `reason` (`principalKind`
 * with the kinds `allowed`, `reach`, `evalTag`, `noSession`, `agentSession`, a rollback's or
 * resume's own reasons, a resume's `statusReason`, `serverDefaultKey`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ScopeDenied".
 */
export interface ScopeDenied {
  allowed?: string[] | null;
  principal?: string | null;
  reason?: string | null;
  scopes?: string[] | null;
  statusReason?: string | null;
  tag?: string | null;
}
/**
 * `SEARCH_QUERY_INVALID`: the most terms and characters a query may have.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SearchQueryInvalid".
 */
export interface SearchQueryInvalid {
  maxChars: number;
  maxTerms: number;
}
/**
 * `SECRETS_FILE_STORE` (a `server.status` warning): why the secrets are in files, and whether
 * a key wraps them.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretsFileStore".
 */
export interface SecretsFileStore {
  reason: string;
  wrapped: boolean;
}
/**
 * `SECRETS_KEYCHAIN_UNAVAILABLE` (a `server.status` warning): the vault's reason.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretsKeychainUnavailable".
 */
export interface SecretsKeychainUnavailable {
  reason: string;
}
/**
 * `SECRETS_KEY_INVALID`: why the key does not open the secret files.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretsKeyInvalid".
 */
export interface SecretsKeyInvalid {
  reason: string;
}
/**
 * `SECRET_CORRUPT`: the entry that does not open (`id`, `null` when it names none that is
 * text), a vault file's `name`, or `reason: identityNotAKey`; none for a store that does not
 * parse.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretCorrupt".
 */
export interface SecretCorrupt {
  id?: string | null;
  name?: string | null;
  reason?: string | null;
}
/**
 * `SECRET_INVALID`: the field refused (`key`, `label`, `projectId`, `value`). Never the value.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretInvalid".
 */
export interface SecretInvalid {
  field: string;
}
/**
 * `SECRET_NOT_FOUND`: the key's id.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretNotFound".
 */
export interface SecretNotFound {
  id: string;
}
/**
 * `SECRET_STORE_UNAVAILABLE`: the keychain or secrets folder cannot be used (`reason`; the
 * folder's `what` and I/O error `kind`; the server's `platform`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretStoreUnavailable".
 */
export interface SecretStoreUnavailable {
  kind?: string | null;
  platform?: string | null;
  reason?: string | null;
  what?: string | null;
}
/**
 * `SECRET_STORE_UNSAFE`: `what` is not private (`dir`, `file`), with the DACL's `problems`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SecretStoreUnsafe".
 */
export interface SecretStoreUnsafe {
  problems?: string[] | null;
  what: string;
}
/**
 * `SEED_DIFFERS`, a status warning: the folder snapshots this database was rebuilt from
 * differ from the log's replay at `seqs` (branch → seq: any JSON); `readOnly` the branches
 * that wait; the rebuild is `rebuild` (`waiting`, `due`, with how many seeds it `discarded`)
 * or `rebuildFailed` (its code).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SeedDiffers".
 */
export interface SeedDiffers {
  asset?: string | null;
  compactionWaits: boolean;
  discarded?: number | null;
  fix?: string | null;
  job?: string | null;
  readOnly: string[];
  rebuild?: string | null;
  rebuildFailed?: string | null;
  seqs: unknown;
}
/**
 * `SEED_PARTIAL`, a status warning: seeds at `seqs` (branch → seq: any JSON) this Finisher
 * reads only in part; their supersede waits.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SeedPartial".
 */
export interface SeedPartial {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  seqs: unknown;
  supersedeWaits: boolean;
}
/**
 * `SEED_UNCOMPARED`, a status warning: the replay comparing the seeds at `seqs` (branch →
 * seq: any JSON) is pending, its last step on `branch` failed (`replayFailed`, its code).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SeedUncompared".
 */
export interface SeedUncompared {
  asset?: string | null;
  branch: string;
  compactionWaits: boolean;
  fix?: string | null;
  job?: string | null;
  replayFailed: string;
  seqs: unknown;
}
/**
 * `SEGMENT_COLLISION` (export): the segment at `path` of `branch` is another one (`reason`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SegmentCollision".
 */
export interface SegmentCollision {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  job?: string | null;
  path: string;
  reason: string;
}
/**
 * `SERVER_DATA_NOT_LOCAL`: the folder, where it resolves, its filesystem, and the variable
 * that allows it anyway.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerDataNotLocal".
 */
export interface ServerDataNotLocal {
  asset?: string | null;
  filesystem: string;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  override: string;
  path: string;
  resolved: string;
}
/**
 * `SERVER_DATA_UNSAFE`: the folder (`path`; the start checks name none for a symlink, a file
 * or another owner), an I/O `cause`, or the DACL's `problems` (Windows).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerDataUnsafe".
 */
export interface ServerDataUnsafe {
  cause?: string | null;
  path?: string | null;
  problems?: string[] | null;
}
/**
 * `SERVER_ID_SHARED`: the server id's tag another live server uses.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerIdShared".
 */
export interface ServerIdShared {
  asset?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  tag: string;
}
/**
 * `SERVER_RUNNING`: the lock file another server holds (none from the transport).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerRunning".
 */
export interface ServerRunning {
  path?: string | null;
}
/**
 * `SERVER_START_FAILED`: the lock file or pipe that could not be made, and the `cause` (an I/O
 * error kind, a Node error's code or name).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerStartFailed".
 */
export interface ServerStartFailed {
  cause?: string | null;
  path?: string | null;
  pipe?: string | null;
}
/**
 * `SERVER_TIMEOUT`: `fin`'s wait (`endpoint`, `timeoutMs`; the run's `deadline` in seconds),
 * a server wait (`waitedMs` for a font `key` or an `asset`), the preview client's call (`tag`,
 * `timeoutMs`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerTimeout".
 */
export interface ServerTimeout {
  asset?: string | null;
  deadline?: number | null;
  detail?: unknown;
  endpoint?: string | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  key?: string | null;
  tag?: string | null;
  timeoutMs?: number | null;
  txId?: string | null;
  waitedMs?: number | null;
}
/**
 * `SERVER_TOO_OLD` (#720): a client one model step ahead of its server, whose edits that server
 * cannot read (a breaking step ahead, or the server's own `SCHEMA_VERSION` refusal of the
 * client's newer stamp). Final: the copy follows read-only; the fix is to update the server.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerTooOld".
 */
export interface ServerTooOld {
  /**
   * The model schema the client writes.
   */
  clientSchema: number;
  /**
   * The model schema the server runs.
   */
  serverSchema: number;
}
/**
 * `SERVER_UNAVAILABLE`: `fin` found no server (`reason`, the `endpoint`, discovery's
 * `serverData` and `infoFile`, the variable `env` to set) or runs offline (`mode`,
 * `operation`); the server lacks a part (`feature`, or `reason`: `agentRuntimeBooting`,
 * `noRollback`); the console's `reason`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerUnavailable".
 */
export interface ServerUnavailable {
  asset?: string | null;
  detail?: unknown;
  endpoint?: string | null;
  env?: string | null;
  feature?: string | null;
  fix?: string | null;
  infoFile?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  mode?: string | null;
  operation?: string | null;
  reason?: string | null;
  serverData?: string | null;
  txId?: string | null;
}
/**
 * `SERVER_UNTRUSTED`: why the server's proof did not hold, and (from `fin`) the endpoint.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ServerUntrusted".
 */
export interface ServerUntrusted {
  endpoint?: string | null;
  reason?: string | null;
}
/**
 * `SESSION_BUSY`: the session's `status` takes no run now; a provider `instance` with a turn
 * running (`reason: runEnded`, a steer that came too late); a rollback with live `children`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SessionBusy".
 */
export interface SessionBusy {
  children?: string[] | null;
  instance?: string | null;
  reason?: string | null;
  status?: string | null;
}
/**
 * `SESSION_ENDED`: the session (`sessionId`, or the parent's) ended or is ending (`status`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SessionEnded".
 */
export interface SessionEnded {
  sessionId?: string | null;
  status?: string | null;
}
/**
 * `SESSION_INTERRUPTED`: the session (`status`) or its run (`runId`) is interrupted, a provider
 * `instance` is closed, a tool or model call was stopped (`{}`, or `reason: noRun`); a Claude Code
 * turn that ended while Finisher interrupted it carries the adapter's turn facts, the API's error
 * status as `httpStatus` (`status` is the session's here).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SessionInterrupted".
 */
export interface SessionInterrupted {
  harness?: string | null;
  httpStatus?: number | null;
  instance?: string | null;
  reason?: string | null;
  runId?: string | null;
  sessionId?: string | null;
  status?: string | null;
  subtype?: string | null;
  terminalReason?: string | null;
}
/**
 * `SESSION_NOT_FOUND`: no agent session `sessionId` the caller may see; a credential that is no
 * session's sends `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SessionNotFound".
 */
export interface SessionNotFound {
  sessionId?: string | null;
}
/**
 * `SETTINGS_INVALID`: why, the settings `key` and the `file`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SettingsInvalid".
 */
export interface SettingsInvalid {
  file?: string | null;
  key?: string | null;
  reason?: string | null;
}
/**
 * `SETTINGS_WRITE_FAILED`: the file and the write's `cause`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SettingsWriteFailed".
 */
export interface SettingsWriteFailed {
  cause?: string | null;
  file: string;
}
/**
 * `SHM_REFUSED` (sub-project 6 spec §17): a job's mapped or staged `file` failed `fin-shm`'s
 * checks; `reason`: `link`, `hardLinked`, `notRegular`, `overCap`, `sizeMismatch`, `truncated`,
 * `changed`, `exists`, `cancelled`, `io` (with the OS error as `cause`) …. A staged matte chunk
 * names its `producer` (or null), `media.matte.encode` a chunk's `size` and the `cap`. A job's
 * commit names the file relative to the job; a worker adds its `fix`, a frame feed's job the
 * `job`. `cleanup: "failed"` says something the refused commit made could not be removed and
 * may remain (a confined export commit, #1057).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ShmRefused".
 */
export interface ShmRefused {
  asset?: string | null;
  cap?: number | null;
  cause?: string | null;
  cleanup?: string | null;
  file: string;
  fix?: string | null;
  job?: string | null;
  producer?: string | null;
  reason: string;
  size?: number | null;
}
/**
 * `SLIDE_BLOCKED` (`item.slide`): no room to slide by `delta`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SlideBlocked".
 */
export interface SlideBlocked {
  asset?: string | null;
  baseRev?: number | null;
  delta: Rational;
  fix?: string | null;
  item: string;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  txId?: string | null;
}
/**
 * `SLOT_UNKNOWN` (`params::item`): a graphic slot template `asset` lacks, or one of a `kind`
 * that cannot be set; `slots` the template's.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SlotUnknown".
 */
export interface SlotUnknown {
  asset: string;
  baseRev?: number | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  kind?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  slot: string;
  slots: string[];
  txId?: string | null;
}
/**
 * `SOCKET_PATH_TOO_LONG`: the socket path, its length in bytes and the platform's most.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SocketPathTooLong".
 */
export interface SocketPathTooLong {
  bytes: number;
  max: number;
  path: string;
}
/**
 * `SOURCE_OUT_OF_RANGE` (an export's warning, spec §10.2): `item`'s source `time` fell outside
 * its original's frames at the timeline's `at`, so its first or last frame was drawn.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SourceOutOfRange".
 */
export interface SourceOutOfRange {
  asset?: string | null;
  at: string;
  fix?: string | null;
  item: string;
  /**
   * An export preflight's layer verdicts of this code (`export/preflight/items.rs`).
   */
  items?: ExportSkipRow[] | null;
  job?: string | null;
  time: string;
}
/**
 * `SRT_EMPTY_CUE`, a warning of the SRT import: the cue at timing `line` holds only tags
 * and was dropped.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SrtEmptyCue".
 */
export interface SrtEmptyCue {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  line: number;
}
/**
 * `SRT_INVALID`: an SRT file breaking the format at `line` (1-based), or one `fin caption`
 * cannot read as UTF-8 (`path`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SrtInvalid".
 */
export interface SrtInvalid {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  path?: string | null;
}
/**
 * `SRT_OVERLAP_TRIMMED`, a warning of the SRT import: the cue at timing `line` ended after
 * the next started and now ends there.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SrtOverlapTrimmed".
 */
export interface SrtOverlapTrimmed {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  line: number;
}
/**
 * `SRT_SHORT_CUE`, a warning of the SRT import: the cue at timing `line` is shorter than a
 * frame and was dropped.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SrtShortCue".
 */
export interface SrtShortCue {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
  line: number;
}
/**
 * `STAGE_HELD`: the library stage held and why (an open string: `needsPerson` today).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "StageHeld".
 */
export interface StageHeld {
  /**
   * Why it is held: `needsPerson` (no person who reaches the library turned it on).
   */
  reason: string;
  /**
   * The stage's name.
   */
  stage: string;
}
/**
 * `STYLE_IN_USE` (`style.remove`): the captions that use the style.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "StyleInUse".
 */
export interface StyleInUse {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  style: string;
  txId?: string | null;
}
/**
 * `SVG_INVALID` (6D Decision 13): the SVG does not parse or convert, is not UTF-8 or has no
 * size in px (`reason`, the text cut to 200 characters, with the worker's `fix` where it gave
 * one), or `media.svgCheck` crashed or hung on it (`reason: crashed|hung`, with the `job` and
 * its end's code as `cause`); `finisherd` adds the `fingerprint` checked. A look's skip carries
 * the `reason` only; an export's render failure adds `at`, `frame` and `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SvgInvalid".
 */
export interface SvgInvalid {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  fingerprint?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  reason: string;
}
/**
 * `SVG_UNCHECKED` (6D Task 14): the SVG of `fingerprint` has no verdict, `reason`: how its check
 * ended (`workerUnavailable`, `cancelled`, `timeout`, `failed`, `interrupted`, `changed`) or
 * `backedOff`; `cause` is the code the check ended with, when it recorded one.
 * `asset.svgVerdict` adds `retryable: true` and `retryAfterMs`, the time left before it checks
 * again.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SvgUnchecked".
 */
export interface SvgUnchecked {
  asset?: string | null;
  cause?: string | null;
  fingerprint: string;
  fix?: string | null;
  job?: string | null;
  reason: string;
  retryAfterMs?: number | null;
  retryable?: boolean | null;
}
/**
 * `SVG_UNSAFE` (6D Decision 13): the pre-pass or the conversion refused the SVG (`reason`, the
 * refusal's text cut to 200 characters, with the worker's `fix`), or `media.svgCheck` ran out
 * of memory (`reason: memory`, with the `job` and its end's code as `cause`); `finisherd` adds
 * the `fingerprint` checked. A look's skip carries the `reason` only; an export's render
 * failure adds `at`, `frame` and `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "SvgUnsafe".
 */
export interface SvgUnsafe {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  fingerprint?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  reason: string;
}
/**
 * `TEMPLATE_INVALID` (6D Decisions 17 and 27): thorvg or the reader refused the Lottie template
 * (`reason`: `loadFailed` with thorvg's `result` code or the reader's `why`; `slots` with the
 * `result` and, from `media.templateCheck`, the `slot` refused alone; `renderFailed`), or its
 * check crashed, hung or ran out of memory (`reason: crashed|hung|memory`, with the `job` and
 * its end's code as `cause`). A sized check, and a look past a kept refusal of that size class,
 * name the class as `side`. The worker's `fix` rides in the job row's details. `finisherd` adds
 * the `fingerprint` checked and, at commit (the template gate), the `asset`; a look's skip of a
 * refused size class names both. An export's render failure adds `at`, `frame` and `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TemplateInvalid".
 */
export interface TemplateInvalid {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  fingerprint?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: ExportSkipRow[] | null;
  job?: string | null;
  lines?: string[] | null;
  picked?: ExportTemplatePick | null;
  reason: string;
  /**
   * As the export's first preflight refusal: the whole report (`media/render.ts`) and
   * `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
   */
  refusals?: ReportError[] | null;
  result?: number | null;
  side?: number | null;
  slot?: string | null;
  warnings?: ReportError[] | null;
  why?: string | null;
}
/**
 * `TEMPLATE_UNCHECKED` (6D Decision 27): the template of `fingerprint` has no verdict. At
 * `asset.probe` and at commit (which names the `asset`), `reason` is how its check ended
 * (`workerUnavailable`, `cancelled`, `timeout`, `failed`, `interrupted`), with that end's code
 * as `cause`. A look's skip names the `asset` and whether it is `retryable`, with `reason:
 * noVerdict|otherBytes`, or `reason: sizeUnchecked` and the size class `side`. An export's
 * render failure adds `at`, `frame` and `items`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TemplateUnchecked".
 */
export interface TemplateUnchecked {
  asset?: string | null;
  at?: string | null;
  cause?: string | null;
  fingerprint: string;
  fix?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  reason: string;
  retryable?: boolean | null;
  side?: number | null;
}
/**
 * `THIRD_PARTY_CODE_NOT_ACCEPTED` (8A Task 9b): a plan of third-party code that runs
 * unconfined (`confined: false`) approved without accepting it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ThirdPartyCodeNotAccepted".
 */
export interface ThirdPartyCodeNotAccepted {
  confined: boolean;
}
/**
 * `TICKET_LIMIT`: `rateLimited` or `full`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TicketLimit".
 */
export interface TicketLimit {
  reason: string;
}
/**
 * `TIMELINE_NESTED` (`timeline.remove`): the nested items that show it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TimelineNested".
 */
export interface TimelineNested {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  timeline: string;
  txId?: string | null;
}
/**
 * `TIMELINE_NOT_EMPTY` (`timeline.set` of the rate): the items it holds.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TimelineNotEmpty".
 */
export interface TimelineNotEmpty {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  timeline: string;
  txId?: string | null;
}
/**
 * `TIME_OVERFLOW`: a rational time or a sample index past 64 bits; `input` the time as
 * written when a parse overflowed (`fin` adds the flag's `field`), else `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TimeOverflow".
 */
export interface TimeOverflow {
  asset?: string | null;
  baseRev?: number | null;
  field?: string | null;
  fix?: string | null;
  input?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `TLS_FILES_INVALID`: why the certificate files cannot be used (`unreadable`, `expired`, the check's reason).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TlsFilesInvalid".
 */
export interface TlsFilesInvalid {
  reason: string;
}
/**
 * `TOKEN_RATE_LIMITED`: when to try again (`retryAfterS`, also the `Retry-After` header).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TokenRateLimited".
 */
export interface TokenRateLimited {
  retryAfterS: number;
}
/**
 * `TOOL_NAME_COLLISION`: two command `names` map to one `toolName`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ToolNameCollision".
 */
export interface ToolNameCollision {
  names: string[];
  toolName: string;
}
/**
 * `TOOL_TIMEOUT`: the built-in agent's `fin` call ran past `timeoutMs`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ToolTimeout".
 */
export interface ToolTimeout {
  timeoutMs: number;
}
/**
 * `TOO_MANY_PLANS` (8A Task 9b): the principal's kind may hold `limit` open plans.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TooManyPlans".
 */
export interface TooManyPlans {
  limit: number;
}
/**
 * `TOO_MANY_SUGGESTIONS` (8A Task 12a): the principal's kind may hold `limit` suggestions per
 * project.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TooManySuggestions".
 */
export interface TooManySuggestions {
  limit: number;
}
/**
 * `TOO_MANY_WATCHES`: the most at once, and (a session's waits) how many run.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TooManyWatches".
 */
export interface TooManyWatches {
  limit: number;
  waits?: number | null;
}
/**
 * `TRACK_KIND_MISMATCH`: an item, effect, mask, transition or asset stream that does not fit
 * the track's kind (`trackKind`); `kind` the item's, effect's or transition's kind;
 * `reason: notYet` for a generator, whose track rule is the client's alone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TrackKindMismatch".
 */
export interface TrackKindMismatch {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  kind?: string | null;
  line?: number | null;
  opIndex?: number | null;
  reason?: string | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  trackKind: string;
  txId?: string | null;
}
/**
 * `TRACK_LOCKED` (`ops::util::lock`): an item op on a locked track (`item` the item it
 * names, null for a track-wide op).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TrackLocked".
 */
export interface TrackLocked {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  txId?: string | null;
}
/**
 * `TRACK_NOT_EMPTY` (`track.remove` without `withItems`): the items it holds.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TrackNotEmpty".
 */
export interface TrackNotEmpty {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  items: string[];
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  txId?: string | null;
}
/**
 * `TRANSIENT_TOO_LARGE` (arch D50, #321): a drag's transient overlay (`fin-wasm`
 * `core::transient`) holds more than 16 ops or 16 KiB of op JSON. It never fits on a retry:
 * describe the drag with fewer ops. Nothing changed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TransientTooLarge".
 */
export interface TransientTooLarge {
  /**
   * What the overlay holds.
   */
  have: number;
  /**
   * The bound.
   */
  limit: number;
  /**
   * What is counted: `ops`, or `bytes` of op JSON as passed.
   */
  what: "ops" | "bytes";
}
/**
 * `TRANSITION_EXISTS` (`transition.set`): the cut `between` holds `transition` already.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TransitionExists".
 */
export interface TransitionExists {
  asset?: string | null;
  baseRev?: number | null;
  between: string[];
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  transition: string;
  txId?: string | null;
}
/**
 * `TRANSITION_INVALID` (`ops::util::prune`): a transition left invalid by the transaction.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TransitionInvalid".
 */
export interface TransitionInvalid {
  asset?: string | null;
  baseRev?: number | null;
  between: string[];
  fix?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  track: string;
  transition: string;
  txId?: string | null;
}
/**
 * `TRANSITION_NO_HANDLES` (`transition.set`): the item on `side` (`out` or `in`) has `have`
 * seconds of source past the cut; the transition reads `need`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TransitionNoHandles".
 */
export interface TransitionNoHandles {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  have: Rational;
  item: string;
  job?: string | null;
  line?: number | null;
  need: Rational;
  opIndex?: number | null;
  segment?: string | null;
  seq?: number | null;
  side: string;
  txId?: string | null;
}
/**
 * `TUF_DELEGATION`: delegated `role` breaks the registry's delegation rules, or lists `target`
 * outside its path.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufDelegation".
 */
export interface TufDelegation {
  role: string;
  target?: string | null;
}
/**
 * `TUF_EXPIRED`: `role`'s metadata expired; past the freshness policy, `days` ago (and
 * `maxStaleDays`, the relaxed policy's allowance).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufExpired".
 */
export interface TufExpired {
  days?: number | null;
  maxStaleDays?: number | null;
  role: string;
}
/**
 * `TUF_ROLLBACK`: `role`'s version `got` is older than the `trusted` one, or not the one its
 * parent names (`reason: mixAndMatch`); a role the snapshot no longer lists (`reason:
 * roleMissing`, no versions).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufRollback".
 */
export interface TufRollback {
  got?: number | null;
  reason?: string | null;
  role: string;
  trusted?: number | null;
}
/**
 * `TUF_SIGNATURE`: `role`'s metadata has no valid signature.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufSignature".
 */
export interface TufSignature {
  role: string;
}
/**
 * `TUF_TARGET_MISMATCH`: `target` (a metadata file of `role` when the transport found it)
 * does not match its signed `reason` (`hash`, `length`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufTargetMismatch".
 */
export interface TufTargetMismatch {
  reason: string;
  role?: string | null;
  target?: string | null;
}
/**
 * `TUF_THRESHOLD`: `role` has `valid` valid signatures, `threshold` needed.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TufThreshold".
 */
export interface TufThreshold {
  role: string;
  threshold: number;
  valid: number;
}
/**
 * `TX_SET_ASIDE` (`fin`'s retry): transaction `txId` committed once but was set aside on
 * `branch` for `reason` (`origin` the set-aside's).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TxSetAside".
 */
export interface TxSetAside {
  asset?: string | null;
  branch: string;
  fix?: string | null;
  job?: string | null;
  origin: string;
  reason: string;
  txId: string;
}
/**
 * `TX_TOO_LARGE`: transaction `txId` is `bytes` long as a record, past `limit`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "TxTooLarge".
 */
export interface TxTooLarge {
  asset?: string | null;
  bytes: number;
  fix?: string | null;
  job?: string | null;
  limit: number;
  line?: number | null;
  txId: string;
}
/**
 * `UI_ACTION_REF_INVALID` (fc §5.4, §5.14; 8K Task 10): a surface write with no action
 * reference (`missing`), one the server never minted or no longer knows (`unknown`), one ended
 * (a fifth render since, the surface withdrawn, the plugin disabled, updated or its grants
 * changed, the connection closed, or minted on a history generation the branch has left, also
 * when the store answers `HISTORY_REWOUND`: `ended`), or one minted for another connection, or
 * for a panel a command or target its instance holds none for (`mismatch`, `field`). Nothing
 * ran; re-render the surface.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiActionRefInvalid".
 */
export interface UiActionRefInvalid {
  field?: UiActionRefField | null;
  reason: UiActionRefReason;
}
/**
 * `UI_AGENT_PARITY` (fc §5.1 U7; 8K Task 6, Decision 4): a surface, tool, menu entry, card,
 * panel or keybinding (`surface`: its id, or its pointer under `contributes.ui` when it has
 * none) reaches `command`, which writes and which an agent cannot call; `path` is the JSON
 * pointer of the command's name. Refused at validation, for every source.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiAgentParity".
 */
export interface UiAgentParity {
  command: string;
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  path?: string | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
  surface: string;
}
/**
 * `UI_CONFIRMATION_INVALID` (fc §5.4; 8K Task 10): a `plugin.ui.confirm` whose token is unknown,
 * past its 60 s, or bound to another action reference, instance, connection or principal.
 * Nothing ran; act again for a new token.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiConfirmationInvalid".
 */
export interface UiConfirmationInvalid {
  reason: UiConfirmationReason;
}
/**
 * `UI_CONFIRMATION_REQUIRED` (fc §5.4; 8K Task 10): a write a surface started (`plugin.ui.act`)
 * that the host confirms with the person: a `writes: true` command from a surface of a plugin
 * without the project's surfaces-edit record, or of an agent's origin (a reveal it raised, a
 * card on a result its call produced) whatever the record says. The client draws the
 * confirmation from these fields (the command's own `title` message key and the resolved
 * `args`, never the button's label) and, on the person's yes, sends `plugin.ui.confirm` with
 * `token` on the same connection; nothing ran.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiConfirmationRequired".
 */
export interface UiConfirmationRequired {
  /**
   * The arguments the write would run with, resolved from the reference's record and the inputs.
   */
  args: unknown;
  /**
   * The command's name in its manifest.
   */
  command: string;
  /**
   * Who the write comes from, by the server's record.
   */
  origin: "person" | "agent";
  /**
   * The plugin that owns the command.
   */
  plugin: string;
  /**
   * The command's `title`, a message key of the plugin's catalogue.
   */
  title: string;
  /**
   * One-use, 60 s.
   */
  token: string;
  /**
   * Where it was started, for display only: `<kind>:<id, pointer or job>` (`pane:takes`,
   * `statusItem:level`, `menus:/menus/0`, `card:<job id>`, `panel:<command>`).
   */
  via: string;
}
/**
 * `UI_INPUT_INVALID` (fc §5.4; 8K Task 10): a surface write's gesture input `name` that its
 * action does not declare, or whose value is outside the declared schema (`problems`, as the
 * argument schema subset reports them, pointers into the command's arguments), or an id that
 * does not resolve on the reference's branch. Nothing ran.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiInputInvalid".
 */
export interface UiInputInvalid {
  name: string;
  problems: UiStateProblem[];
}
/**
 * One way a state document (or a surface write's input, `UI_INPUT_INVALID`) misses its schema:
 * where (an RFC 6901 pointer into the document, or the command's arguments), why (the schema
 * subset's reason) and a message; never the value itself.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiStateProblem".
 */
export interface UiStateProblem {
  message: string;
  path: string;
  reason: string;
}
/**
 * `UI_LABEL_MISSING` (fc §5.16; 8K Task 6): a button, tool, handle or rail item without a
 * `label` message key, at JSON pointer `path`; `surface` is the control's id, or the pane's or
 * card's that holds the button. Refused at validation (the accessibility lint).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiLabelMissing".
 */
export interface UiLabelMissing {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  path?: string | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
  surface: string;
}
/**
 * `UI_RATE_LIMITED` (fc §6.4, §9; 8K Task 9): a plugin's `ui.state.set` passed 4 a second for one
 * surface, or its `ui.notify` and `ui.reveal` passed their shared budget (1 per 10 s, 6 a minute).
 * The call is dropped and counted; `retryAfterMs` says when one would be taken. Also a surface
 * write (`plugin.ui.act`, 8K Task 10) on a connection whose 32 confirmation tokens are all
 * confirmed and still answering: nothing is reserved until one ends.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiRateLimited".
 */
export interface UiRateLimited {
  /**
   * The host call (`ui.state.set`, `ui.notify`, `ui.reveal`) or RPC (`plugin.ui.reveal`, `plugin.ui.act`).
   */
  method: string;
  /**
   * The plugin's id.
   */
  plugin: string;
  retryAfterMs: number;
}
/**
 * `UI_SPACE_UNKNOWN` (fc §5.12; 8K Task 3): a handle, tool or overlay names a coordinate space
 * outside the closed table (`canvas item source time itemTime track`), at JSON pointer `path`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiSpaceUnknown".
 */
export interface UiSpaceUnknown {
  dir?: string | null;
  errors?: ManifestProblem[] | null;
  path?: string | null;
  plugin?: string | null;
  problems?: ManifestProblem[] | null;
  space: string;
}
/**
 * `UI_STATE_INVALID` (fc §5.4; 8K Task 8): the state document a `plugin.ui` render answered is
 * outside its surface's declared `state` schema, or over 64 KiB serialised (one problem, `path`
 * empty, `reason: size`). Nothing is cached or shown. The render's answer (people only) carries
 * every problem; the failed job's error, which any `jobs.read` caller sees, keeps each problem's
 * `reason` alone, its `path` and `message` empty (they name the document's keys and values).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiStateInvalid".
 */
export interface UiStateInvalid {
  /**
   * The plugin's id.
   */
  plugin: string;
  problems: UiStateProblem[];
  /**
   * The surface's id.
   */
  surface: string;
}
/**
 * `UI_SURFACE_UNKNOWN` (fc §5.4; 8K Task 8, the first to raise it): a request names a surface
 * the plugin's installed version does not declare (a status item or pane, by `id`; for
 * `ui.notify` a toast). `reason: notRevealable` (8K Task 9, fc §5.15): a reveal, or the open of
 * one, names a surface that does not declare `revealable: true` (any more).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiSurfaceUnknown".
 */
export interface UiSurfaceUnknown {
  /**
   * The plugin's id.
   */
  plugin: string;
  reason?: UiSurfaceReason | null;
  surface: string;
}
/**
 * `UI_TOOL_GESTURE_UNSUPPORTED` (fc §5.12; 8K Task 3): a client that does not draw a tool's
 * gesture skips the tool and says so in `plugin.ui.contributions` (`fin-plugin-api`
 * `manifest::ui::tools::unsupported`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UiToolGestureUnsupported".
 */
export interface UiToolGestureUnsupported {
  /**
   * The gesture (`point drag rect path range pick`).
   */
  gesture: string;
  plugin?: string | null;
  /**
   * The tool's id.
   */
  tool: string;
}
/**
 * `UNAUTHENTICATED`: why (`reason`: the handshake's `noProof`, `badProof` …; the console's
 * `noCredential`; `fin`'s `noCredential` and `credentialUnusable` with the `endpoint`, or
 * `credentialUnsafe` with the file's `path`, its `problem` and its `mode` (Unix) or the
 * DACL's `acl` problems (Windows)).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "Unauthenticated".
 */
export interface Unauthenticated {
  /**
   * The DACL's problems, as SIDs (Windows).
   */
  acl?: unknown;
  endpoint?: string | null;
  mode?: string | null;
  path?: string | null;
  problem?: string | null;
  reason?: string | null;
}
/**
 * `UNBOUND_PLACEHOLDER`: a placeholder no earlier op of the transaction binds, or one a
 * stored record has no binding for (replay, `record`, a migration: `opIndex` and `rev`);
 * an item's parameter check names the `item`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UnboundPlaceholder".
 */
export interface UnboundPlaceholder {
  asset?: string | null;
  baseRev?: number | null;
  fix?: string | null;
  item?: string | null;
  job?: string | null;
  line?: number | null;
  opIndex?: number | null;
  placeholder: string;
  rev?: number | null;
  segment?: string | null;
  seq?: number | null;
  txId?: string | null;
}
/**
 * `UNKNOWN_MESSAGE` (fin-jobhost): the host's reply to a message type it does not know from a
 * newer worker or plugin (`{}`); a worker that fails its job with it passes it on.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UnknownMessage".
 */
export interface UnknownMessage {
  asset?: string | null;
  fix?: string | null;
  job?: string | null;
}
/**
 * `UNSUPPORTED_CONTAINER` (spec §17): a file this build does not read. `fin-container` names the
 * `format` and the `reason` (`contentEncoding`, or the refusal's text, which `fin-probe` copies
 * from the message when the container gave none); `fin-probe` names a file no reader takes
 * (`reason`, `path`); the image decoder a file that is no image (`kind: image`); the browser
 * preview a proxy that is not one plain MP4 (`container`, `fragmented`). Relayed as the module
 * docs say.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UnsupportedContainer".
 */
export interface UnsupportedContainer {
  asset?: string | null;
  at?: string | null;
  container?: string | null;
  file?: string | null;
  fix?: string | null;
  format?: string | null;
  fragmented?: boolean | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  kind?: string | null;
  message?: string | null;
  path?: string | null;
  reason?: string | null;
}
/**
 * `UNSUPPORTED_PIXEL_FORMAT`: a picture no compositor reads (its `format` and why, `reason`;
 * a caption quad's index `quad`), a JPEG coding or `colourSpace` (CMYK, YCCK) the image
 * decoder refuses, or a dav1d picture `layout` and `bitDepth` (with its `backend`). An
 * export's refusal adds the module's frame keys.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UnsupportedPixelFormat".
 */
export interface UnsupportedPixelFormat {
  asset?: string | null;
  at?: string | null;
  backend?: string | null;
  bitDepth?: number | null;
  colourSpace?: string | null;
  fix?: string | null;
  format?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  layout?: string | null;
  message?: string | null;
  quad?: number | null;
  reason?: string | null;
}
/**
 * `UNSUPPORTED_TRANSFORM` (sub-project 6 spec §17): an MP4 track `matrix` that is not a rotation
 * by a multiple of 90° (its nine fixed-point values), or a Matroska video track with a 360°
 * projection or a pose (`projectionType`). Relayed as the module docs say.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "UnsupportedTransform".
 */
export interface UnsupportedTransform {
  asset?: string | null;
  at?: string | null;
  file?: string | null;
  fix?: string | null;
  frame?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  matrix?: number[] | null;
  message?: string | null;
  path?: string | null;
  projectionType?: number | null;
}
/**
 * `VERIFY_FAILED` (`fin project verify`): the checks that `failed` (by name) and the whole
 * `report` (any JSON: `project.verify`'s answer).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "VerifyFailed".
 */
export interface VerifyFailed {
  asset?: string | null;
  failed: string[];
  fix?: string | null;
  job?: string | null;
  report: unknown;
}
/**
 * `WAIT_TIMEOUT`: what was waited for did not end in `timeoutMs`: the `jobs` (`fin wait`,
 * `jobs.wait`), a media request's `job` (its waiter adds it) or a probe's file `path`, an agent's
 * children (`ids`, with each one's state as `children`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WaitTimeout".
 */
export interface WaitTimeout {
  asset?: string | null;
  children?: WaitChild[] | null;
  fix?: string | null;
  ids?: string[] | null;
  job?: string | null;
  jobs?: string[] | null;
  path?: string | null;
  timeoutMs?: number | null;
}
/**
 * One child of an agent's wait (`WAIT_TIMEOUT.children`): its session id, status, and whether it
 * is still queued.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WaitChild".
 */
export interface WaitChild {
  child: string;
  queued?: boolean | null;
  status: string;
}
/**
 * `WATCH_LAGGING`, every stream's: the `buffer` it outgrew (an agent watch's `bufferSize`, with
 * the `lastSeq` to watch again after), and the project or session it watched.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WatchLagging".
 */
export interface WatchLagging {
  asset?: string | null;
  buffer?: number | null;
  bufferSize?: number | null;
  fix?: string | null;
  /**
   * The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
   */
  job?: string | null;
  /**
   * The node at `lastSeq` (`agent.watch`'s relay, `agent/rpc.ts` `lagging`: `fromNode`).
   */
  lastNode?: string | null;
  lastSeq?: number | null;
  projectId?: string | null;
  sessionId?: string | null;
}
/**
 * `WORD_RANGE_INVALID` (fin-core `analysis::words`, `compose`): `words` is what the caller
 * addressed (a range or a quote); `reason`: `syntax`, `reversed`, `outOfRange`
 * (`transcriptWords`), `outsideClip` (`clip`), `quoteNotFound` / `quoteAmbiguous`
 * (`candidates`, a few, and `count`), `remapEmpty` / `remapAmbiguous` (`sourceMs`, `current`,
 * `remapped`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WordRangeInvalid".
 */
export interface WordRangeInvalid {
  asset?: string | null;
  candidates?: string[] | null;
  clip?: string | null;
  count?: number | null;
  /**
   * The current transcript's ref.
   */
  current?: string | null;
  fix?: string | null;
  job?: string | null;
  /**
   * `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
   */
  line?: number | null;
  reason: string;
  /**
   * The caption was remapped from another transcript.
   */
  remapped?: boolean | null;
  /**
   * The old range's source span `[startMs, endMs]`.
   *
   * @minItems 2
   * @maxItems 2
   */
  sourceMs?: [number, number] | null;
  transcriptWords?: number | null;
  words: string;
}
/**
 * `WORKER_CRASHED`: the job's worker died or broke the envelope. The host's exit verdict gives
 * the exit's facts and the last of its `stderrTail`, `resourceFault: true` (a mapped file or
 * disk failed under it), `abandoned: true` (it did not exit when killed), or `killed` (the
 * host's kill reason: `shutdown`, `recycle`, `helperFailed`, ...). A broken envelope names
 * `protocol` (the exit's `what`, `readyBeforeAnswer`, or an item report the engine refused:
 * `itemTooLong`/`itemLimit` with `limit`, `itemUnknown` with `item`, `itemTooLarge` with
 * `scope` (`item`, `job`), `limit` and for an item its `bytes`). A test-hooks worker that
 * started processes gives `foreign`; a warm worker that held job files past its ready gives
 * `heldFiles` (empty, with `checkFailed`, when they could not be listed). Batch isolation adds
 * `isolation: budget`, `crashRuns` and `poisoned` when no single item explains the crashes
 * (over the last failure's details: a `WORKER_OOM`'s `used` and `sampled` too, `jobs/retry.ts`);
 * a crash the kind's `resourceHealthy` answered false for adds `resourceHealthy: false`. A
 * worker's own (a caught panic, fin-jobs `JobError::crashed`) sends `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkerCrashed".
 */
export interface WorkerCrashed {
  abandoned?: boolean | null;
  asset?: string | null;
  bytes?: number | null;
  checkFailed?: string | null;
  crashRuns?: number | null;
  exitCode?: number | null;
  fix?: string | null;
  foreign?: number | null;
  heldFiles?: string[] | null;
  isolation?: string | null;
  item?: string | null;
  job?: string | null;
  killed?: string | null;
  limit?: number | null;
  poisoned?: number | null;
  protocol?: string | null;
  resourceFault?: boolean | null;
  resourceHealthy?: boolean | null;
  sampled?: boolean | null;
  scope?: string | null;
  signal?: string | null;
  stderrTail?: string | null;
  used?: number | null;
}
/**
 * `WORKER_HUNG`: the worker stopped answering or stopped reading its input; the host killed it
 * (the exit's facts, when it had them).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkerHung".
 */
export interface WorkerHung {
  asset?: string | null;
  exitCode?: number | null;
  fix?: string | null;
  job?: string | null;
  signal?: string | null;
}
/**
 * `WORKER_OOM`: the job's processes passed their memory limit (the exit's facts), with the
 * group's peak as `used` (bytes) when the host knows it and `sampled: true` when the host's
 * sampler, not the kernel, decided it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkerOom".
 */
export interface WorkerOom {
  asset?: string | null;
  exitCode?: number | null;
  fix?: string | null;
  job?: string | null;
  sampled?: boolean | null;
  signal?: string | null;
  used?: number | null;
}
/**
 * `WORKER_PROTOCOL_MISMATCH`: a worker built for another envelope. `expected` and `got` are
 * heterogeneous (`serde_json::Value`): the envelope's protocol versions as strings when the
 * host refused the `hello`, or the `hello` the kind needs and the one the worker sent as
 * objects (`role`, `family` (or null), `kind`, `version`, `kinds`, `warm`) when it serves
 * another family or kind. A plugin of another plugin protocol major gives the `host`'s and the
 * `plugin`'s versions instead.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkerProtocolMismatch".
 */
export interface WorkerProtocolMismatch {
  asset?: string | null;
  expected?: unknown;
  fix?: string | null;
  got?: unknown;
  host?: string | null;
  job?: string | null;
  plugin?: string | null;
}
/**
 * `WORKER_UNAVAILABLE`: no worker could be started or used. `reason`: the job host's
 * (fin-node, with its `error` text: `noBroker`, `processLimit`, `program`, `spawner`, `spawn`,
 * ...), `spawnFailed` (with the exit's `what`), `noHello`, `warmExited`, `program` (a warm
 * family without a program), `warmReach` (the job reads `count` files its project's warm worker
 * cannot), `notWarm` (with the `family`), `closing`. A job naming no resource `pool` gives the
 * pool; a library scan that could not be submitted its library `id`. A worker's own (fin-workers'
 * SVG check that could not limit its memory) sends `{}`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkerUnavailable".
 */
export interface WorkerUnavailable {
  asset?: string | null;
  count?: number | null;
  error?: string | null;
  family?: string | null;
  fix?: string | null;
  id?: string | null;
  job?: string | null;
  pool?: string | null;
  reason?: string | null;
  what?: string | null;
}
/**
 * `WORKFLOW_CHANGED` (a status warning, fc §3.9, §9; plan 8L Task 11, Task 14): the enabled
 * workflow `id` no longer matches its pinned content hash, so its triggers stopped firing until
 * a person enables it again.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkflowChanged".
 */
export interface WorkflowChanged {
  /**
   * Qualified workflow id whose content changed from its pin.
   */
  id: string;
}
/**
 * `WORKFLOW_NOT_ENABLED` (fc §3.9, §9; plan 8L Task 11, Tasks 14–16): a workflow trigger is not
 * enabled in the project, or cannot run because the enabler lost rights (`reason: enabler`) or
 * read reach on the base (`reason: baseReach`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkflowNotEnabled".
 */
export interface WorkflowNotEnabled {
  reason?: string | null;
}
/**
 * `WORKFLOW_STEP_FAILED` (fc §3.9, §9; plan 8L Task 11, Task 13): step `step` (0-based index)
 * of a workflow failed with underlying error `code` (e.g. `APPROVAL_REQUIRED`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkflowStepFailed".
 */
export interface WorkflowStepFailed {
  /**
   * Underlying error code returned by the step.
   */
  code: string;
  /**
   * 0-based index of the step that failed.
   */
  step: number;
}
/**
 * `WORKFLOW_UNKNOWN` (fc §3.9, §9; plan 8L Task 11, Task 14): no installed, enabled pack defines
 * the requested workflow.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkflowUnknown".
 */
export interface WorkflowUnknown {
  /**
   * Qualified workflow id (`@publisher/name:<workflow>`), when given.
   */
  id?: string | null;
}
/**
 * `WORKSPACE_FULL`: the session's workspace would hold `used` bytes, past its `limit`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "WorkspaceFull".
 */
export interface WorkspaceFull {
  limit: number;
  used: number;
}

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : never) : never;
/**
 * A value Rust has validated, passed through: any object, kept whole (its keys are never
 * dropped), typed as its generated type `name`. Its JSON Schema is the output conventions'
 * stored boundary (`x-stored`, #740): typed by that definition, its members outside the
 * conventions' rules (`STORED_DEFS` in `scripts/output-conventions.mjs` lists the names).
 */
export const stored = <A>(name: string): Schema.Codec<A> =>
  Schema.Record(Schema.String, Schema.Unknown)
    .check(Schema.makeFilter(() => true, { toJsonSchema: () => ({ "x-stored": name }) }))
    .pipe(Schema.decodeTo(Schema.Unknown, SchemaTransformation.passthrough({ strict: false }))) as unknown as Schema.Codec<A>;

export const AccountConfirmStaleSchema = Schema.Struct({
  accountHash: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.String,
  shown: Schema.String,
});
export const accountConfirmStaleMatches: Same<typeof AccountConfirmStaleSchema.Type, AccountConfirmStale> = true;
export const AgentArgsSchema = Schema.Struct({
  field: Schema.String,
  max: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  min: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  params: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  prompt: Schema.String,
  reason: Schema.String,
  values: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const agentArgsMatches: Same<typeof AgentArgsSchema.Type, AgentArgs> = true;
export const AlreadyExistsSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const alreadyExistsMatches: Same<typeof AlreadyExistsSchema.Type, AlreadyExists> = true;
export const AlreadyLinkedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  link: Schema.String,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const alreadyLinkedMatches: Same<typeof AlreadyLinkedSchema.Type, AlreadyLinked> = true;
export const AnalysisFailedSchema = Schema.Struct({
  artifact: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  model: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stage: Schema.String,
});
export const analysisFailedMatches: Same<typeof AnalysisFailedSchema.Type, AnalysisFailed> = true;
export const AnalysisLanguageNotChosenSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  available: Schema.mutable(Schema.Array(Schema.String)),
  detected: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.String,
});
export const analysisLanguageNotChosenMatches: Same<typeof AnalysisLanguageNotChosenSchema.Type, AnalysisLanguageNotChosen> = true;
export const AnalysisLanguageUnsupportedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  language: Schema.String,
  supported: Schema.mutable(Schema.Array(Schema.String)),
});
export const analysisLanguageUnsupportedMatches: Same<typeof AnalysisLanguageUnsupportedSchema.Type, AnalysisLanguageUnsupported> = true;
export const AnalyzerNotFoundSchema = Schema.Struct({
  analyzer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  language: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const analyzerNotFoundMatches: Same<typeof AnalyzerNotFoundSchema.Type, AnalyzerNotFound> = true;
export const ApplyInvalidSchema = Schema.Struct({
  error: Schema.Unknown,
  index: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const applyInvalidMatches: Same<typeof ApplyInvalidSchema.Type, ApplyInvalid> = true;
export const ApprovalDeniedSchema = Schema.Struct({
  approval: Schema.String,
  by: Schema.optionalKey(Schema.NullOr(Schema.String)),
  decision: Schema.String,
});
export const approvalDeniedMatches: Same<typeof ApprovalDeniedSchema.Type, ApprovalDenied> = true;
export const ApprovalExpiredSchema = Schema.Struct({
  id: Schema.String,
});
export const approvalExpiredMatches: Same<typeof ApprovalExpiredSchema.Type, ApprovalExpired> = true;
export const ApprovalLimitSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  open: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  scope: Schema.String,
  waits: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const approvalLimitMatches: Same<typeof ApprovalLimitSchema.Type, ApprovalLimit> = true;
export const ApprovalNotFoundSchema = Schema.Struct({
  id: Schema.String,
});
export const approvalNotFoundMatches: Same<typeof ApprovalNotFoundSchema.Type, ApprovalNotFound> = true;
export const ApprovalPendingSchema = Schema.Struct({
  approval: Schema.String,
  command: Schema.String,
  expiresAt: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reused: Schema.Boolean,
  tag: Schema.String,
});
export const approvalPendingMatches: Same<typeof ApprovalPendingSchema.Type, ApprovalPending> = true;
export const ApprovalRequiredSchema = Schema.Struct({
  approvalId: Schema.String,
  reason: Schema.String,
  tag: Schema.String,
});
export const approvalRequiredMatches: Same<typeof ApprovalRequiredSchema.Type, ApprovalRequired> = true;
export const ArtifactNotFoundSchema = Schema.Struct({
  artifact: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  retryable: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
});
export const artifactNotFoundMatches: Same<typeof ArtifactNotFoundSchema.Type, ArtifactNotFound> = true;
export const ArtifactStaleSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  artifact: Schema.String,
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  current: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  wordRange: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  words: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const artifactStaleMatches: Same<typeof ArtifactStaleSchema.Type, ArtifactStale> = true;
export const RefreshableSchema = Schema.Literals(["auto", "confirm", "no"]);
export const refreshableMatches: Same<typeof RefreshableSchema.Type, Refreshable> = true;
export const ChangedAssetSchema = Schema.Struct({
  asset: Schema.String,
  refreshable: Schema.optionalKey(Schema.NullOr(RefreshableSchema)),
});
export const changedAssetMatches: Same<typeof ChangedAssetSchema.Type, ChangedAsset> = true;
export const ExportTemplatePickSchema = Schema.Struct({
  aspect: Schema.String,
  reason: Schema.String,
  template: Schema.String,
  wanted: Schema.String,
  why: Schema.String,
});
export const exportTemplatePickMatches: Same<typeof ExportTemplatePickSchema.Type, ExportTemplatePick> = true;
export const ReportErrorSchema = Schema.Struct({
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  details: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.String,
});
export const reportErrorMatches: Same<typeof ReportErrorSchema.Type, ReportError> = true;
export const AssetChangedSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ChangedAssetSchema)))),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const assetChangedMatches: Same<typeof AssetChangedSchema.Type, AssetChanged> = true;
export const AssetHashMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetHashMissingMatches: Same<typeof AssetHashMissingSchema.Type, AssetHashMissing> = true;
export const AssetInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clips: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.String,
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pins: Schema.mutable(Schema.Array(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetInUseMatches: Same<typeof AssetInUseSchema.Type, AssetInUse> = true;
export const AssetNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetNotFoundMatches: Same<typeof AssetNotFoundSchema.Type, AssetNotFound> = true;
export const AssetRootUnmappedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  root: Schema.Unknown,
});
export const assetRootUnmappedMatches: Same<typeof AssetRootUnmappedSchema.Type, AssetRootUnmapped> = true;
export const AssetTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const assetTooLargeMatches: Same<typeof AssetTooLargeSchema.Type, AssetTooLarge> = true;
export const AssetTypeUnsupportedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  detected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  firstPts: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetTypeUnsupportedMatches: Same<typeof AssetTypeUnsupportedSchema.Type, AssetTypeUnsupported> = true;
export const AssetUnreadableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetUnreadableMatches: Same<typeof AssetUnreadableSchema.Type, AssetUnreadable> = true;
export const AssetUpdateInvalidSchema = Schema.Struct({
  asset: Schema.String,
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bySlot: Schema.optionalKey(Schema.Unknown),
  fields: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  from: Schema.optionalKey(Schema.Unknown),
  got: Schema.optionalKey(Schema.Unknown),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.Unknown),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keys: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  missing: Schema.optionalKey(Schema.Unknown),
  needed: Schema.optionalKey(Schema.Unknown),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.String,
  slots: Schema.optionalKey(Schema.Unknown),
  streams: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  to: Schema.optionalKey(Schema.Unknown),
  transitions: Schema.optionalKey(Schema.Unknown),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetUpdateInvalidMatches: Same<typeof AssetUpdateInvalidSchema.Type, AssetUpdateInvalid> = true;
export const ExportSkippedEffectSchema = Schema.Struct({
  effect: Schema.String,
  item: Schema.String,
  kind: Schema.String,
});
export const exportSkippedEffectMatches: Same<typeof ExportSkippedEffectSchema.Type, ExportSkippedEffect> = true;
export const AudioEffectUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(ExportSkippedEffectSchema)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const audioEffectUnavailableMatches: Same<typeof AudioEffectUnavailableSchema.Type, AudioEffectUnavailable> = true;
export const AudioNonFiniteSchema = Schema.Struct({
  asset: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  samples: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const audioNonFiniteMatches: Same<typeof AudioNonFiniteSchema.Type, AudioNonFinite> = true;
export const AudioStretchExtremeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  speed: Schema.String,
});
export const audioStretchExtremeMatches: Same<typeof AudioStretchExtremeSchema.Type, AudioStretchExtreme> = true;
export const BaseRevAheadSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  branch: Schema.String,
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fromRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  head: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  seenRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const baseRevAheadMatches: Same<typeof BaseRevAheadSchema.Type, BaseRevAhead> = true;
export const BinCycleSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bin: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  parent: Schema.String,
  path: Schema.mutable(Schema.Array(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const binCycleMatches: Same<typeof BinCycleSchema.Type, BinCycle> = true;
export const BinNotEmptySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.mutable(Schema.Array(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bin: Schema.String,
  bins: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const binNotEmptyMatches: Same<typeof BinNotEmptySchema.Type, BinNotEmpty> = true;
export const BindingsMismatchSchema = Schema.Struct({
  allocated: Schema.Unknown,
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  recorded: Schema.Unknown,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const bindingsMismatchMatches: Same<typeof BindingsMismatchSchema.Type, BindingsMismatch> = true;
export const BranchAmbiguousSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  candidates: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.String,
});
export const branchAmbiguousMatches: Same<typeof BranchAmbiguousSchema.Type, BranchAmbiguous> = true;
export const BranchArchivedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.String,
});
export const branchArchivedMatches: Same<typeof BranchArchivedSchema.Type, BranchArchived> = true;
export const BranchInUseSchema = Schema.Struct({
  branch: Schema.String,
  sessionId: Schema.String,
});
export const branchInUseMatches: Same<typeof BranchInUseSchema.Type, BranchInUse> = true;
export const BranchNotAllowedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const branchNotAllowedMatches: Same<typeof BranchNotAllowedSchema.Type, BranchNotAllowed> = true;
export const BranchNotFoundSchema = Schema.Struct({
  alternatives: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const branchNotFoundMatches: Same<typeof BranchNotFoundSchema.Type, BranchNotFound> = true;
export const BranchProtectedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const branchProtectedMatches: Same<typeof BranchProtectedSchema.Type, BranchProtected> = true;
export const BudgetNeededSchema = Schema.Struct({
  moneyMicros: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  tokens: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  wallMs: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const budgetNeededMatches: Same<typeof BudgetNeededSchema.Type, BudgetNeeded> = true;
export const BudgetExceededSchema = Schema.Struct({
  approval: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asked: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  clearsAt: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.String,
  limit: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  needed: Schema.optionalKey(Schema.NullOr(BudgetNeededSchema)),
  remaining: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  scope: Schema.optionalKey(Schema.NullOr(Schema.String)),
  session: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  used: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const budgetExceededMatches: Same<typeof BudgetExceededSchema.Type, BudgetExceeded> = true;
export const CacheIoSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cache: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  freeBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  neededBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.String,
});
export const cacheIoMatches: Same<typeof CacheIoSchema.Type, CacheIo> = true;
export const CallLimitSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const callLimitMatches: Same<typeof CallLimitSchema.Type, CallLimit> = true;
export const CallTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  method: Schema.String,
});
export const callTooLargeMatches: Same<typeof CallTooLargeSchema.Type, CallTooLarge> = true;
export const CancelledSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  detail: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const cancelledMatches: Same<typeof CancelledSchema.Type, Cancelled> = true;
export const CaptionOverflowSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  lines: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  maxLines: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  maxWidth: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  missing: Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.Number,
});
export const captionOverflowMatches: Same<typeof CaptionOverflowSchema.Type, CaptionOverflow> = true;
export const CaptionTooLongSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  words: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const captionTooLongMatches: Same<typeof CaptionTooLongSchema.Type, CaptionTooLong> = true;
export const MatteViaSchema = Schema.Struct({
  mask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.String,
  track: Schema.String,
});
export const matteViaMatches: Same<typeof MatteViaSchema.Type, MatteVia> = true;
export const ExportSkipRowSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  details: Schema.optionalKey(Schema.Unknown),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  transition: Schema.optionalKey(Schema.NullOr(Schema.String)),
  transitionKind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  via: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(MatteViaSchema)))),
});
export const exportSkipRowMatches: Same<typeof ExportSkipRowSchema.Type, ExportSkipRow> = true;
export const ExportCaptionItemSchema = Schema.Union([Schema.String, ExportSkipRowSchema]);
export const exportCaptionItemMatches: Same<typeof ExportCaptionItemSchema.Type, ExportCaptionItem> = true;
export const ExportUnmeasuredCaptionSchema = Schema.Struct({
  item: Schema.String,
  keys: Schema.mutable(Schema.Array(Schema.String)),
  reason: Schema.String,
});
export const exportUnmeasuredCaptionMatches: Same<typeof ExportUnmeasuredCaptionSchema.Type, ExportUnmeasuredCaption> = true;
export const CaptionsUnmeasuredSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  captions: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportUnmeasuredCaptionSchema)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportCaptionItemSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keys: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const captionsUnmeasuredMatches: Same<typeof CaptionsUnmeasuredSchema.Type, CaptionsUnmeasured> = true;
export const CatalogArgNotCloneableSchema = Schema.Struct({
  at: Schema.String,
  type: Schema.String,
});
export const catalogArgNotCloneableMatches: Same<typeof CatalogArgNotCloneableSchema.Type, CatalogArgNotCloneable> = true;
export const CatalogArgsInvalidSchema = Schema.Struct({
  at: Schema.String,
});
export const catalogArgsInvalidMatches: Same<typeof CatalogArgsInvalidSchema.Type, CatalogArgsInvalid> = true;
export const CatalogExtensionUnknownSchema = Schema.Struct({
  ext: Schema.String,
});
export const catalogExtensionUnknownMatches: Same<typeof CatalogExtensionUnknownSchema.Type, CatalogExtensionUnknown> = true;
export const CatalogNotOpenSchema = Schema.Struct({
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const catalogNotOpenMatches: Same<typeof CatalogNotOpenSchema.Type, CatalogNotOpen> = true;
export const CatalogOpFailedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sqlite: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const catalogOpFailedMatches: Same<typeof CatalogOpFailedSchema.Type, CatalogOpFailed> = true;
export const CatalogOpUnknownSchema = Schema.Struct({
  ext: Schema.optionalKey(Schema.NullOr(Schema.String)),
  method: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  query: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const catalogOpUnknownMatches: Same<typeof CatalogOpUnknownSchema.Type, CatalogOpUnknown> = true;
export const CatalogResultNotCloneableSchema = Schema.Struct({
  cause: Schema.String,
});
export const catalogResultNotCloneableMatches: Same<typeof CatalogResultNotCloneableSchema.Type, CatalogResultNotCloneable> = true;
export const CatalogTestFaultSchema = Schema.Struct({
  transaction: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const catalogTestFaultMatches: Same<typeof CatalogTestFaultSchema.Type, CatalogTestFault> = true;
export const CatalogThreadExitedSchema = Schema.Struct({
  exitCode: Schema.Number.check(Schema.isInt()),
});
export const catalogThreadExitedMatches: Same<typeof CatalogThreadExitedSchema.Type, CatalogThreadExited> = true;
export const CatalogThreadFailedSchema = Schema.Struct({
  cause: Schema.String,
});
export const catalogThreadFailedMatches: Same<typeof CatalogThreadFailedSchema.Type, CatalogThreadFailed> = true;
export const CatalogTooNewSchema = Schema.Struct({
  extensions: Schema.optionalKey(Schema.Unknown),
});
export const catalogTooNewMatches: Same<typeof CatalogTooNewSchema.Type, CatalogTooNew> = true;
export const CatalogueInvalidSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const catalogueInvalidMatches: Same<typeof CatalogueInvalidSchema.Type, CatalogueInvalid> = true;
export const CheckpointTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const checkpointTooLargeMatches: Same<typeof CheckpointTooLargeSchema.Type, CheckpointTooLarge> = true;
export const RationalSchema = Schema.String.check(Schema.isPattern(new RegExp("^(0|-?[1-9]\\d*(/([2-9]\\d*|1\\d+))?)$", "u")));
export const rationalMatches: Same<typeof RationalSchema.Type, Rational> = true;
export const ClipEmptySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clip: Schema.String,
  duration: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const clipEmptyMatches: Same<typeof ClipEmptySchema.Type, ClipEmpty> = true;
export const ClipNegativeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clip: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sourceIn: RationalSchema,
  start: RationalSchema,
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const clipNegativeMatches: Same<typeof ClipNegativeSchema.Type, ClipNegative> = true;
export const ClipOverlapSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clips: Schema.mutable(Schema.Array(Schema.String)),
  end: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  start: RationalSchema,
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const clipOverlapMatches: Same<typeof ClipOverlapSchema.Type, ClipOverlap> = true;
export const ClockSuspectSchema = Schema.Struct({
  lastRefreshAt: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  now: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const clockSuspectMatches: Same<typeof ClockSuspectSchema.Type, ClockSuspect> = true;
export const CodecAdapterSchema = Schema.Struct({
  deviceId: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  driverMajor: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  vendorId: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const codecAdapterMatches: Same<typeof CodecAdapterSchema.Type, CodecAdapter> = true;
export const SkipOfFrameSchema = Schema.Struct({
  code: Schema.String,
  details: Schema.Unknown,
  item: Schema.String,
  kind: Schema.String,
});
export const skipOfFrameMatches: Same<typeof SkipOfFrameSchema.Type, SkipOfFrame> = true;
export const UndecodedSourceSchema = Schema.Struct({
  asset: Schema.String,
  codec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  direction: Schema.optionalKey(Schema.NullOr(Schema.String)),
  probeError: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const undecodedSourceMatches: Same<typeof UndecodedSourceSchema.Type, UndecodedSource> = true;
export const CodecUnavailableSchema = Schema.Struct({
  applied: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(UndecodedSourceSchema)))),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bitDepth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bitrate: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  channelConfiguration: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  channels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  config: Schema.optionalKey(Schema.NullOr(Schema.String)),
  direction: Schema.optionalKey(Schema.NullOr(Schema.String)),
  during: Schema.optionalKey(Schema.NullOr(Schema.String)),
  failure: Schema.optionalKey(Schema.Unknown),
  family: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fourcc: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  guidance: Schema.optionalKey(Schema.Unknown),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  hresult: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  monochrome: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  objectType: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  os: Schema.optionalKey(Schema.NullOr(Schema.String)),
  outputLayout: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  profile: Schema.optionalKey(Schema.Unknown),
  purpose: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rate: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refHeight: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  refWidth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  shift: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))))),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  tier: Schema.optionalKey(Schema.NullOr(Schema.String)),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  where: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const codecUnavailableMatches: Same<typeof CodecUnavailableSchema.Type, CodecUnavailable> = true;
export const ColourProfileUnsupportedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  chunk: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.String,
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const colourProfileUnsupportedMatches: Same<typeof ColourProfileUnsupportedSchema.Type, ColourProfileUnsupported> = true;
export const CommandRetiredSchema = Schema.Struct({
  command: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  use: Schema.String,
});
export const commandRetiredMatches: Same<typeof CommandRetiredSchema.Type, CommandRetired> = true;
export const ConfirmationRequiredSchema = Schema.Struct({
  reason: Schema.String,
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
  where: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const confirmationRequiredMatches: Same<typeof ConfirmationRequiredSchema.Type, ConfirmationRequired> = true;
export const RedoFailedSchema = Schema.Struct({
  branch: Schema.String,
  code: Schema.String,
});
export const redoFailedMatches: Same<typeof RedoFailedSchema.Type, RedoFailed> = true;
export const ConflictDetailsSchema = Schema.Struct({
  afterSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  againstTx: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  author: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  conflicts: Schema.optionalKey(Schema.Unknown),
  conflictsFrom: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  conflictsNext: Schema.optionalKey(Schema.NullOr(Schema.String)),
  conflictsTotal: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  dropTx: Schema.optionalKey(Schema.NullOr(Schema.String)),
  droppedBy: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expectHead: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expected: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  got: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  head: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  itemId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  late: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  ops: Schema.optionalKey(Schema.Unknown),
  partial: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  redoFailed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(RedoFailedSchema)))),
  redone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  rev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seen: Schema.optionalKey(Schema.Unknown),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeline: Schema.optionalKey(Schema.NullOr(Schema.String)),
  toRun: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  tx: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  undone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const conflictDetailsMatches: Same<typeof ConflictDetailsSchema.Type, ConflictDetails> = true;
export const ConsentUiOnlySchema = Schema.Struct({
  principal: Schema.String,
  purpose: Schema.String,
  tag: Schema.String,
  value: Schema.String,
  where: Schema.String,
});
export const consentUiOnlyMatches: Same<typeof ConsentUiOnlySchema.Type, ConsentUiOnly> = true;
export const ConsoleNeedsTtySchema = Schema.Struct({
  command: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const consoleNeedsTtyMatches: Same<typeof ConsoleNeedsTtySchema.Type, ConsoleNeedsTty> = true;
export const ControlDbBusySchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const controlDbBusyMatches: Same<typeof ControlDbBusySchema.Type, ControlDbBusy> = true;
export const ControlDbTooNewSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  chains: Schema.optionalKey(Schema.Unknown),
});
export const controlDbTooNewMatches: Same<typeof ControlDbTooNewSchema.Type, ControlDbTooNew> = true;
export const CopyleftNotAcceptedSchema = Schema.Struct({
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  spdx: Schema.String,
});
export const copyleftNotAcceptedMatches: Same<typeof CopyleftNotAcceptedSchema.Type, CopyleftNotAccepted> = true;
export const CredentialExpiredSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const credentialExpiredMatches: Same<typeof CredentialExpiredSchema.Type, CredentialExpired> = true;
export const CredentialLimitSchema = Schema.Struct({
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const credentialLimitMatches: Same<typeof CredentialLimitSchema.Type, CredentialLimit> = true;
export const CredentialRevokedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  credential: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  principal: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const credentialRevokedMatches: Same<typeof CredentialRevokedSchema.Type, CredentialRevoked> = true;
export const CursorInvalidSchema = Schema.Struct({
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const cursorInvalidMatches: Same<typeof CursorInvalidSchema.Type, CursorInvalid> = true;
export const CustomiseLayerSchema = Schema.Literals(["kernel", "bundled", "plugin", "server", "user", "folder", "project", "local", "managed"]);
export const customiseLayerMatches: Same<typeof CustomiseLayerSchema.Type, CustomiseLayer> = true;
export const CustomiseEditedSchema = Schema.Struct({
  keys: Schema.mutable(Schema.Array(Schema.String)),
  layer: CustomiseLayerSchema,
});
export const customiseEditedMatches: Same<typeof CustomiseEditedSchema.Type, CustomiseEdited> = true;
export const CustomiseKeyUnknownSchema = Schema.Struct({
  key: Schema.String,
});
export const customiseKeyUnknownMatches: Same<typeof CustomiseKeyUnknownSchema.Type, CustomiseKeyUnknown> = true;
export const CustomiseLockedBySchema = Schema.Literal("managed");
export const customiseLockedByMatches: Same<typeof CustomiseLockedBySchema.Type, CustomiseLockedBy> = true;
export const CustomiseLockedSchema = Schema.Struct({
  by: CustomiseLockedBySchema,
  key: Schema.String,
});
export const customiseLockedMatches: Same<typeof CustomiseLockedSchema.Type, CustomiseLocked> = true;
export const CustomiseNotProjectSettableSchema = Schema.Struct({
  key: Schema.String,
});
export const customiseNotProjectSettableMatches: Same<typeof CustomiseNotProjectSettableSchema.Type, CustomiseNotProjectSettable> = true;
export const CustomiseValueTooLargeSchema = Schema.Struct({
  key: Schema.String,
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  size: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const customiseValueTooLargeMatches: Same<typeof CustomiseValueTooLargeSchema.Type, CustomiseValueTooLarge> = true;
export const DbCorruptSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  problem: Schema.String,
});
export const dbCorruptMatches: Same<typeof DbCorruptSchema.Type, DbCorrupt> = true;
export const DbErrorSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  folder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  found: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  loop: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const dbErrorMatches: Same<typeof DbErrorSchema.Type, DbError> = true;
export const DbInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lock: Schema.String,
});
export const dbInUseMatches: Same<typeof DbInUseSchema.Type, DbInUse> = true;
export const DbTooNewSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dbVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  minReaderVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  path: Schema.String,
  supported: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const dbTooNewMatches: Same<typeof DbTooNewSchema.Type, DbTooNew> = true;
export const DecodeFailedSchema = Schema.Struct({
  arrayHeight: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  arrayWidth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asked: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  buffer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bufferBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  call: Schema.optionalKey(Schema.NullOr(Schema.String)),
  channels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  chromaRows: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  codec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  config: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  configs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  detail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  direction: Schema.optionalKey(Schema.NullOr(Schema.String)),
  during: Schema.optionalKey(Schema.NullOr(Schema.String)),
  error: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  extent: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  got: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  headers: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  hr: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hresult: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lumaRows: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxPixels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  packet: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pitch: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pixels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  rate: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  row: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  rows: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  slot: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  staging: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  surface: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  tier: Schema.optionalKey(Schema.NullOr(Schema.String)),
  where: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const decodeFailedMatches: Same<typeof DecodeFailedSchema.Type, DecodeFailed> = true;
export const DecoderHungSchema = Schema.Struct({
  adapter: Schema.optionalKey(Schema.NullOr(CodecAdapterSchema)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const decoderHungMatches: Same<typeof DecoderHungSchema.Type, DecoderHung> = true;
export const DepthExceededSchema = Schema.Struct({
  children: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  depth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  kind: Schema.String,
  live: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  role: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rootSession: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const depthExceededMatches: Same<typeof DepthExceededSchema.Type, DepthExceeded> = true;
export const DeviceLimitSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const deviceLimitMatches: Same<typeof DeviceLimitSchema.Type, DeviceLimit> = true;
export const DeviceTagCollisionSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  devices: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.String,
});
export const deviceTagCollisionMatches: Same<typeof DeviceTagCollisionSchema.Type, DeviceTagCollision> = true;
export const DirEmptySuspectSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const dirEmptySuspectMatches: Same<typeof DirEmptySuspectSchema.Type, DirEmptySuspect> = true;
export const DpopInvalidSchema = Schema.Struct({
  reason: Schema.String,
});
export const dpopInvalidMatches: Same<typeof DpopInvalidSchema.Type, DpopInvalid> = true;
export const DpopNonceSchema = Schema.Struct({
  reason: Schema.String,
});
export const dpopNonceMatches: Same<typeof DpopNonceSchema.Type, DpopNonce> = true;
export const DuplicateIdSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.String,
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const duplicateIdMatches: Same<typeof DuplicateIdSchema.Type, DuplicateId> = true;
export const DuplicatePlaceholderSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  placeholder: Schema.String,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const duplicatePlaceholderMatches: Same<typeof DuplicatePlaceholderSchema.Type, DuplicatePlaceholder> = true;
export const EditTooNewSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  clientSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  serverSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const editTooNewMatches: Same<typeof EditTooNewSchema.Type, EditTooNew> = true;
export const EncoderHungSchema = Schema.Struct({
  adapter: Schema.optionalKey(Schema.NullOr(CodecAdapterSchema)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const encoderHungMatches: Same<typeof EncoderHungSchema.Type, EncoderHung> = true;
export const EngineBusySchema = Schema.Struct({
  operation: Schema.String,
  sinceMs: Schema.Number.check(Schema.isInt()),
});
export const engineBusyMatches: Same<typeof EngineBusySchema.Type, EngineBusy> = true;
export const EngineClosedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const engineClosedMatches: Same<typeof EngineClosedSchema.Type, EngineClosed> = true;
export const EventInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kv: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const eventInvalidMatches: Same<typeof EventInvalidSchema.Type, EventInvalid> = true;
export const EventKindUnknownSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kv: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const eventKindUnknownMatches: Same<typeof EventKindUnknownSchema.Type, EventKindUnknown> = true;
export const EventTooLargeSchema = Schema.Struct({
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  kind: Schema.String,
});
export const eventTooLargeMatches: Same<typeof EventTooLargeSchema.Type, EventTooLarge> = true;
export const ExecPolicyFileSchema = Schema.Struct({
  count: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  failed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  in: Schema.String,
  path: Schema.String,
});
export const execPolicyFileMatches: Same<typeof ExecPolicyFileSchema.Type, ExecPolicyFile> = true;
export const ExportViewportSchema = Schema.Struct({
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  x: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  y: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const exportViewportMatches: Same<typeof ExportViewportSchema.Type, ExportViewport> = true;
export const ExportAspectFitSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  template: Schema.String,
  timeline: Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])),
  viewport: ExportViewportSchema,
});
export const exportAspectFitMatches: Same<typeof ExportAspectFitSchema.Type, ExportAspectFit> = true;
export const ExportFileRefSchema = Schema.Struct({
  external: Schema.Boolean,
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const exportFileRefMatches: Same<typeof ExportFileRefSchema.Type, ExportFileRef> = true;
export const ExportSpaceShortSchema = Schema.Struct({
  free: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  needed: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  volume: Schema.String,
});
export const exportSpaceShortMatches: Same<typeof ExportSpaceShortSchema.Type, ExportSpaceShort> = true;
export const ExportDestinationSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(ExportFileRefSchema)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reasons: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  session: Schema.optionalKey(Schema.NullOr(Schema.String)),
  space: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSpaceShortSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const exportDestinationMatches: Same<typeof ExportDestinationSchema.Type, ExportDestination> = true;
export const ExportEncodeGapSchema = Schema.Struct({
  batch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bitrate: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  codec: Schema.String,
  direction: Schema.String,
  guidance: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  level: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  profile: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const exportEncodeGapMatches: Same<typeof ExportEncodeGapSchema.Type, ExportEncodeGap> = true;
export const ExportMissingOriginalSchema = Schema.Struct({
  asset: Schema.String,
  proxy: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  reason: Schema.String,
});
export const exportMissingOriginalMatches: Same<typeof ExportMissingOriginalSchema.Type, ExportMissingOriginal> = true;
export const ExportQualityLowSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lu: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  psnr: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  ssim: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  what: Schema.String,
});
export const exportQualityLowMatches: Same<typeof ExportQualityLowSchema.Type, ExportQualityLow> = true;
export const ExportTemplateUnsupportedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backends: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  bps: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  checking: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  missing: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportEncodeGapSchema)))),
  needs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  offer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  size: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  template: Schema.optionalKey(Schema.NullOr(Schema.String)),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const exportTemplateUnsupportedMatches: Same<typeof ExportTemplateUnsupportedSchema.Type, ExportTemplateUnsupported> = true;
export const FailedJobSchema = Schema.Struct({
  code: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.String,
  state: Schema.String,
});
export const failedJobMatches: Same<typeof FailedJobSchema.Type, FailedJob> = true;
export const FeedGpuIdSchema = Schema.Struct({
  backend: Schema.String,
  device: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  driverId: Schema.String,
  name: Schema.String,
  software: Schema.Boolean,
  vendor: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const feedGpuIdMatches: Same<typeof FeedGpuIdSchema.Type, FeedGpuId> = true;
export const FetchTargetSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fetchTargetMatches: Same<typeof FetchTargetSchema.Type, FetchTarget> = true;
export const FetchingModelSchema = Schema.Struct({
  attribution: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  id: Schema.String,
  licence: Schema.String,
});
export const fetchingModelMatches: Same<typeof FetchingModelSchema.Type, FetchingModel> = true;
export const FileChangedSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileChangedMatches: Same<typeof FileChangedSchema.Type, FileChanged> = true;
export const FileCloudOnlySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileCloudOnlyMatches: Same<typeof FileCloudOnlySchema.Type, FileCloudOnly> = true;
export const FileInputTooLargeSchema = Schema.Struct({
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const fileInputTooLargeMatches: Same<typeof FileInputTooLargeSchema.Type, FileInputTooLarge> = true;
export const FileNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fp: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileNotFoundMatches: Same<typeof FileNotFoundSchema.Type, FileNotFound> = true;
export const FileNotListedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileNotListedMatches: Same<typeof FileNotListedSchema.Type, FileNotListed> = true;
export const FileOutputInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const fileOutputInvalidMatches: Same<typeof FileOutputInvalidSchema.Type, FileOutputInvalid> = true;
export const FileTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  path: Schema.String,
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const fileTooLargeMatches: Same<typeof FileTooLargeSchema.Type, FileTooLarge> = true;
export const FileTypeRefusedSchema = Schema.Struct({
  accepts: Schema.mutable(Schema.Array(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileTypeRefusedMatches: Same<typeof FileTypeRefusedSchema.Type, FileTypeRefused> = true;
export const FontCatalogInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  family: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  rule: Schema.String,
});
export const fontCatalogInvalidMatches: Same<typeof FontCatalogInvalidSchema.Type, FontCatalogInvalid> = true;
export const FontFetchFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  got: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  retryAt: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  sha256: Schema.optionalKey(Schema.NullOr(Schema.String)),
  style: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fontFetchFailedMatches: Same<typeof FontFetchFailedSchema.Type, FontFetchFailed> = true;
export const FontInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  styles: Schema.mutable(Schema.Array(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fontInUseMatches: Same<typeof FontInUseSchema.Type, FontInUse> = true;
export const FontMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.String,
  reason: Schema.String,
  sha256: Schema.String,
});
export const fontMissingMatches: Same<typeof FontMissingSchema.Type, FontMissing> = true;
export const FontNotInCatalogSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  catalogVersion: Schema.optionalKey(Schema.NullOr(Schema.String)),
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  families: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  family: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  italic: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  requested: Schema.optionalKey(Schema.NullOr(Schema.String)),
  script: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sha256: Schema.optionalKey(Schema.NullOr(Schema.String)),
  style: Schema.optionalKey(Schema.NullOr(Schema.String)),
  weight: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  weights: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))))),
});
export const fontNotInCatalogMatches: Same<typeof FontNotInCatalogSchema.Type, FontNotInCatalog> = true;
export const FontPinnedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sha256: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  wanted: Schema.String,
});
export const fontPinnedMatches: Same<typeof FontPinnedSchema.Type, FontPinned> = true;
export const FontUnpinnedItemSchema = Schema.Union([Schema.String, SkipOfFrameSchema]);
export const fontUnpinnedItemMatches: Same<typeof FontUnpinnedItemSchema.Type, FontUnpinnedItem> = true;
export const FontUnpinnedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  families: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(FontUnpinnedItemSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fontUnpinnedMatches: Same<typeof FontUnpinnedSchema.Type, FontUnpinned> = true;
export const FontsDamagedSchema = Schema.Struct({
  error: Schema.Unknown,
});
export const fontsDamagedMatches: Same<typeof FontsDamagedSchema.Type, FontsDamaged> = true;
export const FormatTemplateInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  column: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  reason: Schema.String,
  template: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const formatTemplateInvalidMatches: Same<typeof FormatTemplateInvalidSchema.Type, FormatTemplateInvalid> = true;
export const FrameTooLargeSchema = Schema.Struct({
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const frameTooLargeMatches: Same<typeof FrameTooLargeSchema.Type, FrameTooLarge> = true;
export const GenesisShownSchema = Schema.Struct({
  name: Schema.String,
  rate: Schema.String,
});
export const genesisShownMatches: Same<typeof GenesisShownSchema.Type, GenesisShown> = true;
export const GenesisMismatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.String,
  files: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  found: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  from: Schema.optionalKey(Schema.NullOr(Schema.String)),
  genesis: Schema.optionalKey(Schema.NullOr(GenesisShownSchema)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const genesisMismatchMatches: Same<typeof GenesisMismatchSchema.Type, GenesisMismatch> = true;
export const GpuDeviceLostSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const gpuDeviceLostMatches: Same<typeof GpuDeviceLostSchema.Type, GpuDeviceLost> = true;
export const GpuOutOfMemorySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  error: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const gpuOutOfMemoryMatches: Same<typeof GpuOutOfMemorySchema.Type, GpuOutOfMemory> = true;
export const GpuUnavailableSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(FeedGpuIdSchema)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  attempts: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  call: Schema.optionalKey(Schema.NullOr(Schema.String)),
  choice: Schema.optionalKey(Schema.NullOr(Schema.String)),
  env: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(FeedGpuIdSchema)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  hr: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pinned: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  reason: Schema.String,
  seen: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  stalledMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  value: Schema.optionalKey(Schema.NullOr(Schema.String)),
  wanted: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const gpuUnavailableMatches: Same<typeof GpuUnavailableSchema.Type, GpuUnavailable> = true;
export const GuideTopicUnknownSchema = Schema.Struct({
  topic: Schema.String,
  topics: Schema.mutable(Schema.Array(Schema.String)),
});
export const guideTopicUnknownMatches: Same<typeof GuideTopicUnknownSchema.Type, GuideTopicUnknown> = true;
export const HarnessUnknownSchema = Schema.Struct({
  harness: Schema.String,
});
export const harnessUnknownMatches: Same<typeof HarnessUnknownSchema.Type, HarnessUnknown> = true;
export const HelperFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  helper: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const helperFailedMatches: Same<typeof HelperFailedSchema.Type, HelperFailed> = true;
export const RewoundSetAsideSchema = Schema.Struct({
  origin: Schema.String,
  reason: Schema.String,
});
export const rewoundSetAsideMatches: Same<typeof RewoundSetAsideSchema.Type, RewoundSetAside> = true;
export const HistoryRewoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expectedIncarnation: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  generation: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  incarnation: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  seenRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  setAside: Schema.optionalKey(Schema.NullOr(RewoundSetAsideSchema)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const historyRewoundMatches: Same<typeof HistoryRewoundSchema.Type, HistoryRewound> = true;
export const HookBlockedSchema = Schema.Struct({
  disabledBy: Schema.optionalKey(Schema.NullOr(Schema.String)),
  event: Schema.String,
  failure: Schema.optionalKey(Schema.NullOr(Schema.String)),
  handler: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hook: Schema.String,
  layer: Schema.String,
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pluginState: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  timeoutS: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const hookBlockedMatches: Same<typeof HookBlockedSchema.Type, HookBlocked> = true;
export const HookTimeoutSchema = Schema.Struct({
  event: Schema.String,
  hook: Schema.String,
  layer: Schema.String,
  timeoutS: Schema.Number,
});
export const hookTimeoutMatches: Same<typeof HookTimeoutSchema.Type, HookTimeout> = true;
export const HostGoneSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const hostGoneMatches: Same<typeof HostGoneSchema.Type, HostGone> = true;
export const HumanOnlySchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  principal: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  scope: Schema.optionalKey(Schema.NullOr(Schema.String)),
  session: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.String,
  where: Schema.String,
});
export const humanOnlyMatches: Same<typeof HumanOnlySchema.Type, HumanOnly> = true;
export const IdemKeyReusedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  author: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  committedOps: Schema.optionalKey(Schema.Unknown),
  committedOpsTotal: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expected: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  genesis: Schema.optionalKey(Schema.Unknown),
  groupId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  idemKey: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  jobId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mergeId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  records: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  requested: Schema.optionalKey(Schema.NullOr(Schema.String)),
  requestedAuthor: Schema.optionalKey(Schema.NullOr(Schema.String)),
  requestedBranch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  requestedStack: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  stack: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const idemKeyReusedMatches: Same<typeof IdemKeyReusedSchema.Type, IdemKeyReused> = true;
export const IdentityMismatchSchema = Schema.Struct({
  reason: Schema.String,
});
export const identityMismatchMatches: Same<typeof IdentityMismatchSchema.Type, IdentityMismatch> = true;
export const IngestBusySchema = Schema.Struct({
  session: Schema.String,
});
export const ingestBusyMatches: Same<typeof IngestBusySchema.Type, IngestBusy> = true;
export const IngestChunkHashSchema = Schema.Struct({
  offset: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const ingestChunkHashMatches: Same<typeof IngestChunkHashSchema.Type, IngestChunkHash> = true;
export const IngestExpiredSchema = Schema.Struct({
  session: Schema.String,
});
export const ingestExpiredMatches: Same<typeof IngestExpiredSchema.Type, IngestExpired> = true;
export const IngestHashMismatchSchema = Schema.Struct({
  actual: Schema.String,
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const ingestHashMismatchMatches: Same<typeof IngestHashMismatchSchema.Type, IngestHashMismatch> = true;
export const IngestNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  session: Schema.String,
});
export const ingestNotFoundMatches: Same<typeof IngestNotFoundSchema.Type, IngestNotFound> = true;
export const IngestOffsetSchema = Schema.Struct({
  expected: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const ingestOffsetMatches: Same<typeof IngestOffsetSchema.Type, IngestOffset> = true;
export const IngestPausedSchema = Schema.Struct({
  projectId: Schema.String,
});
export const ingestPausedMatches: Same<typeof IngestPausedSchema.Type, IngestPaused> = true;
export const IngestPlaceReasonSchema = Schema.Literals(["symlink", "notAFolder", "outsideRoot", "rootMoved", "name"]);
export const ingestPlaceReasonMatches: Same<typeof IngestPlaceReasonSchema.Type, IngestPlaceReason> = true;
export const IngestPlaceRefusedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: IngestPlaceReasonSchema,
});
export const ingestPlaceRefusedMatches: Same<typeof IngestPlaceRefusedSchema.Type, IngestPlaceRefused> = true;
export const IngestQuotaReasonSchema = Schema.Literals(["file", "device", "server", "disk"]);
export const ingestQuotaReasonMatches: Same<typeof IngestQuotaReasonSchema.Type, IngestQuotaReason> = true;
export const IngestQuotaSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  needed: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reason: IngestQuotaReasonSchema,
});
export const ingestQuotaMatches: Same<typeof IngestQuotaSchema.Type, IngestQuota> = true;
export const IngestTooManySchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const ingestTooManyMatches: Same<typeof IngestTooManySchema.Type, IngestTooMany> = true;
export const InsertInsideClipSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: RationalSchema,
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clip: Schema.String,
  end: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  nearest: RationalSchema,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  start: RationalSchema,
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const insertInsideClipMatches: Same<typeof InsertInsideClipSchema.Type, InsertInsideClip> = true;
export const InvalidArgsSchema = Schema.Struct({
  collect: Schema.optionalKey(Schema.NullOr(Schema.String)),
  failed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stores: Schema.optionalKey(Schema.Unknown),
});
export const invalidArgsMatches: Same<typeof InvalidArgsSchema.Type, InvalidArgs> = true;
export const InvalidArgumentSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  call: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  from: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sample: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  to: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  value: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const invalidArgumentMatches: Same<typeof InvalidArgumentSchema.Type, InvalidArgument> = true;
export const InvalidFormatSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  schemaVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.Unknown),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const invalidFormatMatches: Same<typeof InvalidFormatSchema.Type, InvalidFormat> = true;
export const InvalidIdSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  prefix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  ref: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const invalidIdMatches: Same<typeof InvalidIdSchema.Type, InvalidId> = true;
export const InvalidNameSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const invalidNameMatches: Same<typeof InvalidNameSchema.Type, InvalidName> = true;
export const InvalidOpSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  afterSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  archived: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  artifact: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assetKind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  between: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  canonical: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codePoint: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  effect: Schema.optionalKey(Schema.NullOr(Schema.String)),
  end: Schema.optionalKey(Schema.NullOr(RationalSchema)),
  face: Schema.optionalKey(Schema.NullOr(Schema.String)),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  from: Schema.optionalKey(Schema.NullOr(Schema.String)),
  generator: Schema.optionalKey(Schema.NullOr(Schema.String)),
  group: Schema.optionalKey(Schema.NullOr(Schema.String)),
  head: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  into: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  itemKind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxNameBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  mirrorOf: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  owner: Schema.optionalKey(Schema.NullOr(Schema.String)),
  parent: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.Unknown),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  ref: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sha256: Schema.optionalKey(Schema.NullOr(Schema.String)),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  source: Schema.optionalKey(Schema.Unknown),
  stack: Schema.optionalKey(Schema.NullOr(Schema.String)),
  start: Schema.optionalKey(Schema.NullOr(RationalSchema)),
  step: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  style: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeline: Schema.optionalKey(Schema.NullOr(Schema.String)),
  to: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  transition: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  with: Schema.optionalKey(Schema.NullOr(Schema.String)),
  word: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  wordRange: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))))),
});
export const invalidOpMatches: Same<typeof InvalidOpSchema.Type, InvalidOp> = true;
export const PatchKindSchema = Schema.Literals(["asset", "bin", "style", "timeline", "track", "item"]);
export const patchKindMatches: Same<typeof PatchKindSchema.Type, PatchKind> = true;
export const InvalidPatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: PatchKindSchema,
  reason: Schema.String,
});
export const invalidPatchMatches: Same<typeof InvalidPatchSchema.Type, InvalidPatch> = true;
export const InvalidPathSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const invalidPathMatches: Same<typeof InvalidPathSchema.Type, InvalidPath> = true;
export const InvalidTimeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  canonical: Schema.optionalKey(Schema.NullOr(Schema.String)),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  value: Schema.optionalKey(Schema.Unknown),
});
export const invalidTimeMatches: Same<typeof InvalidTimeSchema.Type, InvalidTime> = true;
export const IoErrorSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  credentialId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  revoked: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  step: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const ioErrorMatches: Same<typeof IoErrorSchema.Type, IoError> = true;
export const JobCancelledSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hook: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  state: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobCancelledMatches: Same<typeof JobCancelledSchema.Type, JobCancelled> = true;
export const JobEndedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.String,
  state: Schema.String,
});
export const jobEndedMatches: Same<typeof JobEndedSchema.Type, JobEnded> = true;
export const JobFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  failed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(FailedJobSchema)))),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  helper: Schema.optionalKey(Schema.NullOr(Schema.String)),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  jobs: Schema.optionalKey(Schema.Unknown),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keys: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plan: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  state: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const jobFailedMatches: Same<typeof JobFailedSchema.Type, JobFailed> = true;
export const SvgCheckFaceSchema = Schema.Struct({
  face: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sha256: Schema.String,
});
export const svgCheckFaceMatches: Same<typeof SvgCheckFaceSchema.Type, SvgCheckFace> = true;
export const JobInputInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  faces: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SvgCheckFaceSchema)))),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  first: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  found: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frames: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  loaded: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.mutable(Schema.Tuple([Schema.String, Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))))),
  producer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sourceFrames: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  version: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const jobInputInvalidMatches: Same<typeof JobInputInvalidSchema.Type, JobInputInvalid> = true;
export const JobInterruptedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobInterruptedMatches: Same<typeof JobInterruptedSchema.Type, JobInterrupted> = true;
export const JobKindUnknownSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  family: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobKindUnknownMatches: Same<typeof JobKindUnknownSchema.Type, JobKindUnknown> = true;
export const JobNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.String,
});
export const jobNotFoundMatches: Same<typeof JobNotFoundSchema.Type, JobNotFound> = true;
export const JobParamsInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  side: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  videoEnd: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobParamsInvalidMatches: Same<typeof JobParamsInvalidSchema.Type, JobParamsInvalid> = true;
export const JobQueueFullSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobQueueFullMatches: Same<typeof JobQueueFullSchema.Type, JobQueueFull> = true;
export const JobStalledSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const jobStalledMatches: Same<typeof JobStalledSchema.Type, JobStalled> = true;
export const JobTimeoutSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hook: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutS: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const jobTimeoutMatches: Same<typeof JobTimeoutSchema.Type, JobTimeout> = true;
export const JobhostStateSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  error: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const jobhostStateMatches: Same<typeof JobhostStateSchema.Type, JobhostState> = true;
export const JournalTimeoutSchema = Schema.Struct({
  failed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  stores: Schema.optionalKey(Schema.Unknown),
});
export const journalTimeoutMatches: Same<typeof JournalTimeoutSchema.Type, JournalTimeout> = true;
export const JournalUnavailableSchema = Schema.Struct({
  failed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  report: Schema.optionalKey(Schema.Unknown),
  stores: Schema.optionalKey(Schema.Unknown),
});
export const journalUnavailableMatches: Same<typeof JournalUnavailableSchema.Type, JournalUnavailable> = true;
export const KeyFileInvalidSchema = Schema.Struct({
  path: Schema.String,
});
export const keyFileInvalidMatches: Same<typeof KeyFileInvalidSchema.Type, KeyFileInvalid> = true;
export const KeyframeExistsSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: RationalSchema,
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  existing: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const keyframeExistsMatches: Same<typeof KeyframeExistsSchema.Type, KeyframeExists> = true;
export const LayerUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  causeReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  detail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  families: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  layer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  mask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  retryable: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sourceDrawn: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sourceMask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  transition: Schema.optionalKey(Schema.NullOr(Schema.String)),
  transitionKind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  via: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(MatteViaSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const layerUnavailableMatches: Same<typeof LayerUnavailableSchema.Type, LayerUnavailable> = true;
export const LeaseLostSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const leaseLostMatches: Same<typeof LeaseLostSchema.Type, LeaseLost> = true;
export const LeaseTakeoverRefusedSchema = Schema.Struct({
  ageServerMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  epoch: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  holder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const leaseTakeoverRefusedMatches: Same<typeof LeaseTakeoverRefusedSchema.Type, LeaseTakeoverRefused> = true;
export const LevelRaisedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  derived: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.String,
  written: Schema.String,
});
export const levelRaisedMatches: Same<typeof LevelRaisedSchema.Type, LevelRaised> = true;
export const LibraryBatchInvalidSchema = Schema.Struct({
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.String,
  row: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const libraryBatchInvalidMatches: Same<typeof LibraryBatchInvalidSchema.Type, LibraryBatchInvalid> = true;
export const LibraryBatchRefusedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const libraryBatchRefusedMatches: Same<typeof LibraryBatchRefusedSchema.Type, LibraryBatchRefused> = true;
export const LibraryIdTakenSchema = Schema.Struct({
  id: Schema.String,
});
export const libraryIdTakenMatches: Same<typeof LibraryIdTakenSchema.Type, LibraryIdTaken> = true;
export const LibraryMetadataOnlySchema = Schema.Struct({
  id: Schema.String,
});
export const libraryMetadataOnlyMatches: Same<typeof LibraryMetadataOnlySchema.Type, LibraryMetadataOnly> = true;
export const LibraryNameTakenSchema = Schema.Struct({
  name: Schema.String,
});
export const libraryNameTakenMatches: Same<typeof LibraryNameTakenSchema.Type, LibraryNameTaken> = true;
export const LibraryNotFoundSchema = Schema.Struct({
  id: Schema.String,
});
export const libraryNotFoundMatches: Same<typeof LibraryNotFoundSchema.Type, LibraryNotFound> = true;
export const LibraryOfflineSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  state: Schema.optionalKey(Schema.Unknown),
});
export const libraryOfflineMatches: Same<typeof LibraryOfflineSchema.Type, LibraryOffline> = true;
export const LibraryOverlapSchema = Schema.Struct({
  libraryId: Schema.String,
});
export const libraryOverlapMatches: Same<typeof LibraryOverlapSchema.Type, LibraryOverlap> = true;
export const LibraryPausedSchema = Schema.Struct({
  id: Schema.String,
});
export const libraryPausedMatches: Same<typeof LibraryPausedSchema.Type, LibraryPaused> = true;
export const LibraryRootInvalidSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const libraryRootInvalidMatches: Same<typeof LibraryRootInvalidSchema.Type, LibraryRootInvalid> = true;
export const LibraryRootSuspectSchema = Schema.Struct({
  id: Schema.String,
  state: Schema.String,
});
export const libraryRootSuspectMatches: Same<typeof LibraryRootSuspectSchema.Type, LibraryRootSuspect> = true;
export const LibraryRootUnreadableSchema = Schema.Struct({
  code: Schema.String,
  path: Schema.String,
});
export const libraryRootUnreadableMatches: Same<typeof LibraryRootUnreadableSchema.Type, LibraryRootUnreadable> = true;
export const LinkLegsOverlapSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const linkLegsOverlapMatches: Same<typeof LinkLegsOverlapSchema.Type, LinkLegsOverlap> = true;
export const ListenNeedsTlsSchema = Schema.Struct({
  listen: Schema.String,
});
export const listenNeedsTlsMatches: Same<typeof ListenNeedsTlsSchema.Type, ListenNeedsTls> = true;
export const LocalEndpointUnencryptedSchema = Schema.Struct({
  preset: Schema.String,
});
export const localEndpointUnencryptedMatches: Same<typeof LocalEndpointUnencryptedSchema.Type, LocalEndpointUnencrypted> = true;
export const LoginPathUnreadSchema = Schema.Struct({
  attempts: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  retryInMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  shell: Schema.String,
});
export const loginPathUnreadMatches: Same<typeof LoginPathUnreadSchema.Type, LoginPathUnread> = true;
export const LoudnessTargetUnreachableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  measured: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  target: Schema.Number,
});
export const loudnessTargetUnreachableMatches: Same<typeof LoudnessTargetUnreachableSchema.Type, LoudnessTargetUnreachable> = true;
export const LutInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keyword: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  maxBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  open: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.String,
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const lutInvalidMatches: Same<typeof LutInvalidSchema.Type, LutInvalid> = true;
export const ManifestProblemSchema = Schema.Struct({
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  details: Schema.Unknown,
  message: Schema.String,
});
export const manifestProblemMatches: Same<typeof ManifestProblemSchema.Type, ManifestProblem> = true;
export const ManifestTooLargeSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
});
export const manifestTooLargeMatches: Same<typeof ManifestTooLargeSchema.Type, ManifestTooLarge> = true;
export const MaskCycleSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.String,
  tracks: Schema.mutable(Schema.Array(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const maskCycleMatches: Same<typeof MaskCycleSchema.Type, MaskCycle> = true;
export const MaskSourceInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mask: Schema.String,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const maskSourceInUseMatches: Same<typeof MaskSourceInUseSchema.Type, MaskSourceInUse> = true;
export const MatteMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  decode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  item: Schema.String,
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  mask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  matte: Schema.String,
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  open: Schema.optionalKey(Schema.NullOr(Schema.String)),
  openDetails: Schema.optionalKey(Schema.Unknown),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.String,
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sourceDrawn: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sourceMask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  via: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(MatteViaSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const matteMissingMatches: Same<typeof MatteMissingSchema.Type, MatteMissing> = true;
export const MatteProducerUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.String,
});
export const matteProducerUnavailableMatches: Same<typeof MatteProducerUnavailableSchema.Type, MatteProducerUnavailable> = true;
export const MediaBusySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  budget: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mount: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  permits: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stalled: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  waitedMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const mediaBusyMatches: Same<typeof MediaBusySchema.Type, MediaBusy> = true;
export const TileSpanSchema = Schema.Struct({
  end: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  expected: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  start: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  total: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tileSpanMatches: Same<typeof TileSpanSchema.Type, TileSpan> = true;
export const MediaCorruptSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.Unknown),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  box: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  check: Schema.optionalKey(Schema.NullOr(Schema.String)),
  chunk: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  declared: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  during: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  frames: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  granule: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  hresult: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxChunks: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxHeight: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxWidth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  offset: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  padding: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  parser: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  previous: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  priming: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pts: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refHeight: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  refWidth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sample: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  samples: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sequence: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  slot: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  tiles: Schema.optionalKey(Schema.NullOr(TileSpanSchema)),
  timescale: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  value: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const mediaCorruptMatches: Same<typeof MediaCorruptSchema.Type, MediaCorrupt> = true;
export const MediaFetchFailedSchema = Schema.Struct({
  status: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  target: FetchTargetSchema,
});
export const mediaFetchFailedMatches: Same<typeof MediaFetchFailedSchema.Type, MediaFetchFailed> = true;
export const MediaLimitSchema = Schema.Struct({
  allowed: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  budget: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  inProcessLimit: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.String,
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  mask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  maxBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxPixels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxSide: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  needed: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  quad: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sourceDrawn: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sourceMask: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeline: Schema.optionalKey(Schema.NullOr(Schema.String)),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  value: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  via: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(MatteViaSchema)))),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
  width: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const mediaLimitMatches: Same<typeof MediaLimitSchema.Type, MediaLimit> = true;
export const ModeForbidsSchema = Schema.Struct({
  command: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.String,
});
export const modeForbidsMatches: Same<typeof ModeForbidsSchema.Type, ModeForbids> = true;
export const ModeInvalidSchema = Schema.Struct({
  ceiling: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.String,
  parentMode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.String,
});
export const modeInvalidMatches: Same<typeof ModeInvalidSchema.Type, ModeInvalid> = true;
export const ModelContextExceededSchema = Schema.Struct({
  compaction: Schema.optionalKey(Schema.NullOr(Schema.String)),
  providerCode: Schema.optionalKey(Schema.Unknown),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  tokens: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  window: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const modelContextExceededMatches: Same<typeof ModelContextExceededSchema.Type, ModelContextExceeded> = true;
export const ModelDownloadFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.String,
  reason: Schema.String,
});
export const modelDownloadFailedMatches: Same<typeof ModelDownloadFailedSchema.Type, ModelDownloadFailed> = true;
export const ModelHashMismatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const modelHashMismatchMatches: Same<typeof ModelHashMismatchSchema.Type, ModelHashMismatch> = true;
export const ModelInUseSchema = Schema.Struct({
  model: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stage: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const modelInUseMatches: Same<typeof ModelInUseSchema.Type, ModelInUse> = true;
export const ModelLicenceRefusedSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  license: Schema.String,
  model: Schema.String,
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
});
export const modelLicenceRefusedMatches: Same<typeof ModelLicenceRefusedSchema.Type, ModelLicenceRefused> = true;
export const ModelMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  models: Schema.mutable(Schema.Array(Schema.String)),
});
export const modelMissingMatches: Same<typeof ModelMissingSchema.Type, ModelMissing> = true;
export const ModelUnknownSchema = Schema.Struct({
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.optionalKey(Schema.NullOr(Schema.String)),
  providerCode: Schema.optionalKey(Schema.Unknown),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const modelUnknownMatches: Same<typeof ModelUnknownSchema.Type, ModelUnknown> = true;
export const ModelsFetchingSchema = Schema.Struct({
  analyzer: Schema.String,
  artifact: Schema.String,
  asset: Schema.String,
  models: Schema.mutable(Schema.Array(FetchingModelSchema)),
});
export const modelsFetchingMatches: Same<typeof ModelsFetchingSchema.Type, ModelsFetching> = true;
export const MountCacheUnsafeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fsType: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  options: Schema.mutable(Schema.Array(Schema.String)),
});
export const mountCacheUnsafeMatches: Same<typeof MountCacheUnsafeSchema.Type, MountCacheUnsafe> = true;
export const MoveIntoItselfSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: RationalSchema,
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  end: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  start: RationalSchema,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const moveIntoItselfMatches: Same<typeof MoveIntoItselfSchema.Type, MoveIntoItself> = true;
export const NameChangeReasonSchema = Schema.Literals(["dropped", "retiredEarly", "revived", "noAlias", "removedEarly", "notRemoved"]);
export const nameChangeReasonMatches: Same<typeof NameChangeReasonSchema.Type, NameChangeReason> = true;
export const NameChangeSchema = Schema.Struct({
  command: Schema.String,
  name: Schema.String,
  reason: NameChangeReasonSchema,
});
export const nameChangeMatches: Same<typeof NameChangeSchema.Type, NameChange> = true;
export const NameCollisionSchema = Schema.Struct({
  count: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const nameCollisionMatches: Same<typeof NameCollisionSchema.Type, NameCollision> = true;
export const NameTakenSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.String,
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const nameTakenMatches: Same<typeof NameTakenSchema.Type, NameTaken> = true;
export const NameUnqualifiedReasonSchema = Schema.Literal("noDefault");
export const nameUnqualifiedReasonMatches: Same<typeof NameUnqualifiedReasonSchema.Type, NameUnqualifiedReason> = true;
export const NameUnqualifiedSchema = Schema.Struct({
  candidates: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  kind: Schema.String,
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(NameUnqualifiedReasonSchema)),
});
export const nameUnqualifiedMatches: Same<typeof NameUnqualifiedSchema.Type, NameUnqualified> = true;
export const NestedCycleSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  depth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxDepth: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timelines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const nestedCycleMatches: Same<typeof NestedCycleSchema.Type, NestedCycle> = true;
export const NestedTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timelines: Schema.mutable(Schema.Array(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const nestedTooLargeMatches: Same<typeof NestedTooLargeSchema.Type, NestedTooLarge> = true;
export const NetworkUnfilteredReasonSchema = Schema.Literals(["filterMissing", "statusUnreadable"]);
export const networkUnfilteredReasonMatches: Same<typeof NetworkUnfilteredReasonSchema.Type, NetworkUnfilteredReason> = true;
export const NewerFormatSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  minSchemaVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  recordKind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  schemaVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sinceRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sinceSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  supported: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const newerFormatMatches: Same<typeof NewerFormatSchema.Type, NewerFormat> = true;
export const NotAProjectDbSchema = Schema.Struct({
  applicationId: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  minReaderVersion: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  userVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
});
export const notAProjectDbMatches: Same<typeof NotAProjectDbSchema.Type, NotAProjectDb> = true;
export const NotAdjacentSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  between: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  edge: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  neighbour: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  with: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const notAdjacentMatches: Same<typeof NotAdjacentSchema.Type, NotAdjacent> = true;
export const NotFoundTargetSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const notFoundTargetMatches: Same<typeof NotFoundTargetSchema.Type, NotFoundTarget> = true;
export const NotFoundDetailsSchema = Schema.Struct({
  alternatives: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  alternativesTotal: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  available: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  didYouMean: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fromNode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  group: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  known: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  placeholder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  ref: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  target: Schema.optionalKey(Schema.NullOr(NotFoundTargetSchema)),
  template: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const notFoundDetailsMatches: Same<typeof NotFoundDetailsSchema.Type, NotFoundDetails> = true;
export const NothingToRedoSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  author: Schema.String,
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  partial: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  redoFailed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(RedoFailedSchema)))),
  redone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stack: Schema.optionalKey(Schema.NullOr(Schema.String)),
  toRun: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  undo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  undoAuthor: Schema.optionalKey(Schema.NullOr(Schema.String)),
  undone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const nothingToRedoMatches: Same<typeof NothingToRedoSchema.Type, NothingToRedo> = true;
export const NothingToUndoSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  author: Schema.String,
  branch: Schema.String,
  checkpointSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  partial: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  redoFailed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(RedoFailedSchema)))),
  redone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stack: Schema.optionalKey(Schema.NullOr(Schema.String)),
  toRun: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  undone: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const nothingToUndoMatches: Same<typeof NothingToUndoSchema.Type, NothingToUndo> = true;
export const OriginalsMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportMissingOriginalSchema)))),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  root: Schema.optionalKey(Schema.Unknown),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
});
export const originalsMissingMatches: Same<typeof OriginalsMissingSchema.Type, OriginalsMissing> = true;
export const OverwriteSplitsItemSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  end: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  from: RationalSchema,
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  start: RationalSchema,
  to: RationalSchema,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const overwriteSplitsItemMatches: Same<typeof OverwriteSplitsItemSchema.Type, OverwriteSplitsItem> = true;
export const PackageTooLargeSchema = Schema.Struct({
  got: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reason: Schema.String,
});
export const packageTooLargeMatches: Same<typeof PackageTooLargeSchema.Type, PackageTooLarge> = true;
export const PackageUnsafeSchema = Schema.Struct({
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const packageUnsafeMatches: Same<typeof PackageUnsafeSchema.Type, PackageUnsafe> = true;
export const PairingRateLimitedSchema = Schema.Struct({
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  retryAfterS: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const pairingRateLimitedMatches: Same<typeof PairingRateLimitedSchema.Type, PairingRateLimited> = true;
export const ParamAnimatedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keyframes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const paramAnimatedMatches: Same<typeof ParamAnimatedSchema.Type, ParamAnimated> = true;
export const ParamNotAnimatableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const paramNotAnimatableMatches: Same<typeof ParamNotAnimatableSchema.Type, ParamNotAnimatable> = true;
export const ParamUnknownSchema = Schema.Struct({
  alternatives: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  effects: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  scope: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  specOnly: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const paramUnknownMatches: Same<typeof ParamUnknownSchema.Type, ParamUnknown> = true;
export const ParamWrongTypeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expected: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  got: Schema.optionalKey(Schema.NullOr(Schema.String)),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kinds: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.String,
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  specOnly: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const paramWrongTypeMatches: Same<typeof ParamWrongTypeSchema.Type, ParamWrongType> = true;
export const PathAmbiguousSchema = Schema.Struct({
  dirIds: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))))),
  fileIds: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))))),
  library: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pathAmbiguousMatches: Same<typeof PathAmbiguousSchema.Type, PathAmbiguous> = true;
export const PathNotAllowedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  root: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tried: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pathNotAllowedMatches: Same<typeof PathNotAllowedSchema.Type, PathNotAllowed> = true;
export const PendingDroppedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const pendingDroppedMatches: Same<typeof PendingDroppedSchema.Type, PendingDropped> = true;
export const PendingFullWhatSchema = Schema.Literals(["transactions", "bytes", "records", "overlays"]);
export const pendingFullWhatMatches: Same<typeof PendingFullWhatSchema.Type, PendingFullWhat> = true;
export const PendingFullSchema = Schema.Struct({
  have: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  what: PendingFullWhatSchema,
});
export const pendingFullMatches: Same<typeof PendingFullSchema.Type, PendingFull> = true;
export const PipeSquattedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pipe: Schema.String,
});
export const pipeSquattedMatches: Same<typeof PipeSquattedSchema.Type, PipeSquatted> = true;
export const PipeUnsupportedSchema = Schema.Struct({
  pipe: Schema.String,
});
export const pipeUnsupportedMatches: Same<typeof PipeUnsupportedSchema.Type, PipeUnsupported> = true;
export const PlanExpiredSchema = Schema.Struct({
  expiresAt: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  reason: Schema.String,
});
export const planExpiredMatches: Same<typeof PlanExpiredSchema.Type, PlanExpired> = true;
export const PlanMismatchSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.Unknown),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  assets: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  audio: Schema.optionalKey(Schema.Unknown),
  audioClass: Schema.optionalKey(Schema.NullOr(Schema.String)),
  audioDecoder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  checkVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  decoderClass: Schema.optionalKey(Schema.NullOr(Schema.String)),
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.Unknown),
  face: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  font: Schema.optionalKey(Schema.NullOr(Schema.String)),
  found: Schema.optionalKey(Schema.Unknown),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  got: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  layout: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  plan: Schema.optionalKey(Schema.Unknown),
  planned: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pool: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  retryable: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  shaped: Schema.optionalKey(Schema.Unknown),
  stale: Schema.optionalKey(Schema.NullOr(Schema.String)),
  table: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  value: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  want: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
  word: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  words: Schema.optionalKey(Schema.Unknown),
  workerCheckVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const planMismatchMatches: Same<typeof PlanMismatchSchema.Type, PlanMismatch> = true;
export const PluginAlreadyInstalledSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  installed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginAlreadyInstalledMatches: Same<typeof PluginAlreadyInstalledSchema.Type, PluginAlreadyInstalled> = true;
export const PluginAuthorityRetiredSchema = Schema.Struct({
  retryable: Schema.Boolean,
});
export const pluginAuthorityRetiredMatches: Same<typeof PluginAuthorityRetiredSchema.Type, PluginAuthorityRetired> = true;
export const PluginBundledSchema = Schema.Struct({
  id: Schema.String,
});
export const pluginBundledMatches: Same<typeof PluginBundledSchema.Type, PluginBundled> = true;
export const PluginBundledMismatchSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginBundledMismatchMatches: Same<typeof PluginBundledMismatchSchema.Type, PluginBundledMismatch> = true;
export const PluginCommandRenamedSchema = Schema.Struct({
  changes: Schema.mutable(Schema.Array(NameChangeSchema)),
  from: Schema.String,
  id: Schema.String,
  version: Schema.String,
});
export const pluginCommandRenamedMatches: Same<typeof PluginCommandRenamedSchema.Type, PluginCommandRenamed> = true;
export const RepointedNameSchema = Schema.Struct({
  command: Schema.String,
  name: Schema.String,
  was: Schema.String,
});
export const repointedNameMatches: Same<typeof RepointedNameSchema.Type, RepointedName> = true;
export const PluginCommandRepointedSchema = Schema.Struct({
  id: Schema.String,
  names: Schema.mutable(Schema.Array(RepointedNameSchema)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginCommandRepointedMatches: Same<typeof PluginCommandRepointedSchema.Type, PluginCommandRepointed> = true;
export const PluginContributionUnsupportedSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  feature: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hostApi: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.String,
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
});
export const pluginContributionUnsupportedMatches: Same<typeof PluginContributionUnsupportedSchema.Type, PluginContributionUnsupported> = true;
export const PluginCrashLoopSchema = Schema.Struct({
  libraryId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.String,
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginCrashLoopMatches: Same<typeof PluginCrashLoopSchema.Type, PluginCrashLoop> = true;
export const PluginCrashedSchema = Schema.Struct({
  abandoned: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.String,
  checkFailed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  crashRuns: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  foreign: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  heldFiles: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  isolation: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  killed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  poisoned: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  resourceFault: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  resourceHealthy: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sampled: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stderrTail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  used: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const pluginCrashedMatches: Same<typeof PluginCrashedSchema.Type, PluginCrashed> = true;
export const PluginDisabledSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginDisabledMatches: Same<typeof PluginDisabledSchema.Type, PluginDisabled> = true;
export const PluginDowngradeRefusedSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  installed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginDowngradeRefusedMatches: Same<typeof PluginDowngradeRefusedSchema.Type, PluginDowngradeRefused> = true;
export const PluginHostApiSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  host: Schema.String,
  missing: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  wanted: Schema.String,
});
export const pluginHostApiMatches: Same<typeof PluginHostApiSchema.Type, PluginHostApi> = true;
export const PluginHostTooOldSchema = Schema.Struct({
  id: Schema.String,
  keys: Schema.mutable(Schema.Array(Schema.String)),
  version: Schema.String,
});
export const pluginHostTooOldMatches: Same<typeof PluginHostTooOldSchema.Type, PluginHostTooOld> = true;
export const PluginManifestInvalidSchema = Schema.Struct({
  admits: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  column: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  command: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  event: Schema.optionalKey(Schema.NullOr(Schema.String)),
  feature: Schema.optionalKey(Schema.NullOr(Schema.String)),
  features: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  geometry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hook: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kinds: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  license: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  mediaType: Schema.optionalKey(Schema.NullOr(Schema.String)),
  method: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  needs: Schema.optionalKey(Schema.NullOr(Schema.String)),
  origins: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  owner: Schema.optionalKey(Schema.NullOr(Schema.String)),
  param: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pointer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sha256: Schema.optionalKey(Schema.NullOr(Schema.String)),
  shape: Schema.optionalKey(Schema.NullOr(Schema.String)),
  slot: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.optionalKey(Schema.Unknown),
  surface: Schema.optionalKey(Schema.NullOr(Schema.String)),
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
  value: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
  zone: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginManifestInvalidMatches: Same<typeof PluginManifestInvalidSchema.Type, PluginManifestInvalid> = true;
export const PluginNodeVersionSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  node: Schema.String,
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  wanted: Schema.String,
});
export const pluginNodeVersionMatches: Same<typeof PluginNodeVersionSchema.Type, PluginNodeVersion> = true;
export const PluginNotEnabledBySchema = Schema.Literals(["server", "managed", "profile", "projectFile", "person"]);
export const pluginNotEnabledByMatches: Same<typeof PluginNotEnabledBySchema.Type, PluginNotEnabledBy> = true;
export const PluginNotEnabledForProjectSchema = Schema.Struct({
  by: PluginNotEnabledBySchema,
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.String,
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginNotEnabledForProjectMatches: Same<typeof PluginNotEnabledForProjectSchema.Type, PluginNotEnabledForProject> = true;
export const PluginNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  available: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  installed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  registryId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginNotFoundMatches: Same<typeof PluginNotFoundSchema.Type, PluginNotFound> = true;
export const PluginNotInstalledSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginNotInstalledMatches: Same<typeof PluginNotInstalledSchema.Type, PluginNotInstalled> = true;
export const PluginPlatformSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  platform: Schema.String,
  platforms: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
});
export const pluginPlatformMatches: Same<typeof PluginPlatformSchema.Type, PluginPlatform> = true;
export const PluginRevokedSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginRevokedMatches: Same<typeof PluginRevokedSchema.Type, PluginRevoked> = true;
export const PluginRuntimeUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  method: Schema.optionalKey(Schema.NullOr(Schema.String)),
  need: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  runtime: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginRuntimeUnavailableMatches: Same<typeof PluginRuntimeUnavailableSchema.Type, PluginRuntimeUnavailable> = true;
export const PluginTimeoutSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  hook: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limitMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  surface: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutS: Schema.optionalKey(Schema.NullOr(Schema.Number)),
});
export const pluginTimeoutMatches: Same<typeof PluginTimeoutSchema.Type, PluginTimeout> = true;
export const TxProblemSchema = Schema.Struct({
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  details: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.String,
});
export const txProblemMatches: Same<typeof TxProblemSchema.Type, TxProblem> = true;
export const PluginTxInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(TxProblemSchema)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginTxInvalidMatches: Same<typeof PluginTxInvalidSchema.Type, PluginTxInvalid> = true;
export const PluginsUnconfinedSchema = Schema.Struct({
  enabled: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  os: Schema.String,
  profile: Schema.String,
  reason: Schema.String,
});
export const pluginsUnconfinedMatches: Same<typeof PluginsUnconfinedSchema.Type, PluginsUnconfined> = true;
export const PoisonItemSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const poisonItemMatches: Same<typeof PoisonItemSchema.Type, PoisonItem> = true;
export const PolicyBusySchema = Schema.Struct({
  projectId: Schema.String,
  waitedMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const policyBusyMatches: Same<typeof PolicyBusySchema.Type, PolicyBusy> = true;
export const PreviewStalledSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  millis: Schema.Number,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.String,
});
export const previewStalledMatches: Same<typeof PreviewStalledSchema.Type, PreviewStalled> = true;
export const PreviewUnsupportedSchema = Schema.Struct({
  missing: Schema.mutable(Schema.Array(Schema.String)),
});
export const previewUnsupportedMatches: Same<typeof PreviewUnsupportedSchema.Type, PreviewUnsupported> = true;
export const PricingUnknownSchema = Schema.Struct({
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.String,
  provider: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tier: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pricingUnknownMatches: Same<typeof PricingUnknownSchema.Type, PricingUnknown> = true;
export const PrivateFileUnsafeSchema = Schema.Struct({
  path: Schema.String,
  problems: Schema.mutable(Schema.Array(Schema.String)),
});
export const privateFileUnsafeMatches: Same<typeof PrivateFileUnsafeSchema.Type, PrivateFileUnsafe> = true;
export const ProfileChangedSchema = Schema.Struct({
  id: Schema.String,
  layer: CustomiseLayerSchema,
});
export const profileChangedMatches: Same<typeof ProfileChangedSchema.Type, ProfileChanged> = true;
export const ProfileUnknownSchema = Schema.Struct({
  id: Schema.String,
});
export const profileUnknownMatches: Same<typeof ProfileUnknownSchema.Type, ProfileUnknown> = true;
export const ProjectCopySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  original: Schema.String,
  path: Schema.String,
  projectId: Schema.String,
});
export const projectCopyMatches: Same<typeof ProjectCopySchema.Type, ProjectCopy> = true;
export const ProjectDbMismatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dbProjectId: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  projectId: Schema.String,
});
export const projectDbMismatchMatches: Same<typeof ProjectDbMismatchSchema.Type, ProjectDbMismatch> = true;
export const ProjectDbMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  projectId: Schema.String,
});
export const projectDbMissingMatches: Same<typeof ProjectDbMissingSchema.Type, ProjectDbMissing> = true;
export const ProjectDirUnwritableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  error: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  root: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const projectDirUnwritableMatches: Same<typeof ProjectDirUnwritableSchema.Type, ProjectDirUnwritable> = true;
export const ProjectExistsSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  root: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const projectExistsMatches: Same<typeof ProjectExistsSchema.Type, ProjectExists> = true;
export const ProjectHooksUntrustedSchema = Schema.Struct({
  projectId: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.String,
});
export const projectHooksUntrustedMatches: Same<typeof ProjectHooksUntrustedSchema.Type, ProjectHooksUntrusted> = true;
export const ProjectInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
});
export const projectInvalidMatches: Same<typeof ProjectInvalidSchema.Type, ProjectInvalid> = true;
export const ProjectNotFoundSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cwd: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const projectNotFoundMatches: Same<typeof ProjectNotFoundSchema.Type, ProjectNotFound> = true;
export const ProjectOriginalUnreachableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  original: Schema.String,
  originalMount: Schema.optionalKey(Schema.NullOr(Schema.String)),
  originalMountNetwork: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  originalParentReachable: Schema.Boolean,
  path: Schema.String,
  projectId: Schema.String,
});
export const projectOriginalUnreachableMatches: Same<typeof ProjectOriginalUnreachableSchema.Type, ProjectOriginalUnreachable> = true;
export const ProjectReadOnlySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branches: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  holder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  retryAfterMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  scope: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seedBranch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seedRebuildFailed: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const projectReadOnlyMatches: Same<typeof ProjectReadOnlySchema.Type, ProjectReadOnly> = true;
export const ProtocolErrorSchema = Schema.Struct({
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.Unknown),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const protocolErrorMatches: Same<typeof ProtocolErrorSchema.Type, ProtocolError> = true;
export const ProtocolRangeSchema = Schema.Struct({
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  min: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const protocolRangeMatches: Same<typeof ProtocolRangeSchema.Type, ProtocolRange> = true;
export const ProtocolMismatchSchema = Schema.Struct({
  client: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  clientRange: Schema.optionalKey(Schema.NullOr(ProtocolRangeSchema)),
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  infoFile: Schema.optionalKey(Schema.NullOr(Schema.String)),
  server: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  serverRange: Schema.optionalKey(Schema.NullOr(ProtocolRangeSchema)),
});
export const protocolMismatchMatches: Same<typeof ProtocolMismatchSchema.Type, ProtocolMismatch> = true;
export const ProviderAccountChangedSchema = Schema.Struct({
  accountHash: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerAccountChangedMatches: Same<typeof ProviderAccountChangedSchema.Type, ProviderAccountChanged> = true;
export const ProviderAmbiguousSchema = Schema.Struct({
  candidates: Schema.mutable(Schema.Array(Schema.String)),
  capability: Schema.String,
});
export const providerAmbiguousMatches: Same<typeof ProviderAmbiguousSchema.Type, ProviderAmbiguous> = true;
export const ProviderAuthSchema = Schema.Struct({
  authMethod: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  provider: Schema.optionalKey(Schema.NullOr(Schema.String)),
  providerCode: Schema.optionalKey(Schema.Unknown),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerAuthMatches: Same<typeof ProviderAuthSchema.Type, ProviderAuth> = true;
export const ProviderExitedSchema = Schema.Struct({
  code: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  detail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  instance: Schema.optionalKey(Schema.NullOr(Schema.String)),
  method: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  threadId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerExitedMatches: Same<typeof ProviderExitedSchema.Type, ProviderExited> = true;
export const ProviderOverloadedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  idleMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  providerCode: Schema.optionalKey(Schema.Unknown),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerOverloadedMatches: Same<typeof ProviderOverloadedSchema.Type, ProviderOverloaded> = true;
export const ProviderProtocolSchema = Schema.Struct({
  error: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  got: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.Unknown),
  issue: Schema.optionalKey(Schema.NullOr(Schema.String)),
  keys: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  length: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  maxBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  method: Schema.optionalKey(Schema.NullOr(Schema.String)),
  providerCode: Schema.optionalKey(Schema.Unknown),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  requestId: Schema.optionalKey(Schema.Unknown),
  rpcError: Schema.optionalKey(Schema.Unknown),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  step: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  tool: Schema.optionalKey(Schema.NullOr(Schema.String)),
  turnStatus: Schema.optionalKey(Schema.NullOr(Schema.String)),
  type: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerProtocolMatches: Same<typeof ProviderProtocolSchema.Type, ProviderProtocol> = true;
export const ProviderRateLimitedSchema = Schema.Struct({
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  providerCode: Schema.optionalKey(Schema.Unknown),
  retryAfterMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerRateLimitedMatches: Same<typeof ProviderRateLimitedSchema.Type, ProviderRateLimited> = true;
export const ProviderUnavailableSchema = Schema.Struct({
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  codexErrorInfo: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  files: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExecPolicyFileSchema)))),
  folder: Schema.optionalKey(Schema.NullOr(Schema.String)),
  gitBash: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  instance: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  preset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  protocol: Schema.optionalKey(Schema.NullOr(Schema.String)),
  provider: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reported: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  syscall: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerUnavailableMatches: Same<typeof ProviderUnavailableSchema.Type, ProviderUnavailable> = true;
export const ProviderVersionSchema = Schema.Struct({
  approvalPolicy: Schema.optionalKey(Schema.NullOr(Schema.String)),
  approvalsReviewer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  changed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  code: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  cost: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  floor: Schema.optionalKey(Schema.NullOr(Schema.String)),
  got: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  missing: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pinned: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rpcError: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sandbox: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  userAgent: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const providerVersionMatches: Same<typeof ProviderVersionSchema.Type, ProviderVersion> = true;
export const ProxyUnavailableSchema = Schema.Struct({
  asset: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tier: Schema.String,
});
export const proxyUnavailableMatches: Same<typeof ProxyUnavailableSchema.Type, ProxyUnavailable> = true;
export const RebuildDeferredSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  importError: Schema.Unknown,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const rebuildDeferredMatches: Same<typeof RebuildDeferredSchema.Type, RebuildDeferred> = true;
export const RebuildWouldLoseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exportedThrough: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  missing: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rebuiltThrough: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const rebuildWouldLoseMatches: Same<typeof RebuildWouldLoseSchema.Type, RebuildWouldLose> = true;
export const RecordTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  seq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  txId: Schema.String,
});
export const recordTooLargeMatches: Same<typeof RecordTooLargeSchema.Type, RecordTooLarge> = true;
export const RegistryAmbiguousSchema = Schema.Struct({
  id: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  registries: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  registry: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const registryAmbiguousMatches: Same<typeof RegistryAmbiguousSchema.Type, RegistryAmbiguous> = true;
export const RegistryExistsSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const registryExistsMatches: Same<typeof RegistryExistsSchema.Type, RegistryExists> = true;
export const RegistryInvalidSchema = Schema.Struct({
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.optionalKey(Schema.NullOr(Schema.String)),
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const registryInvalidMatches: Same<typeof RegistryInvalidSchema.Type, RegistryInvalid> = true;
export const RegistryNotFoundSchema = Schema.Struct({
  id: Schema.String,
});
export const registryNotFoundMatches: Same<typeof RegistryNotFoundSchema.Type, RegistryNotFound> = true;
export const RegistryStaleSchema = Schema.Struct({
  days: Schema.Number.check(Schema.isInt()),
  maxStaleDays: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  registry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const registryStaleMatches: Same<typeof RegistryStaleSchema.Type, RegistryStale> = true;
export const RegistryUnreachableSchema = Schema.Struct({
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const registryUnreachableMatches: Same<typeof RegistryUnreachableSchema.Type, RegistryUnreachable> = true;
export const RegistryUntrustedSchema = Schema.Struct({
  expected: Schema.String,
  got: Schema.String,
});
export const registryUntrustedMatches: Same<typeof RegistryUntrustedSchema.Type, RegistryUntrusted> = true;
export const ReplayFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  recordBranch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  recordSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  recordTxId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.String,
});
export const replayFailedMatches: Same<typeof ReplayFailedSchema.Type, ReplayFailed> = true;
export const ResourceStuckSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pool: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  waitedMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const resourceStuckMatches: Same<typeof ResourceStuckSchema.Type, ResourceStuck> = true;
export const ResultTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const resultTooLargeMatches: Same<typeof ResultTooLargeSchema.Type, ResultTooLarge> = true;
export const RevGapSchema = Schema.Struct({
  got: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  have: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const revGapMatches: Same<typeof RevGapSchema.Type, RevGap> = true;
export const RevUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  head: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  rev: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const revUnavailableMatches: Same<typeof RevUnavailableSchema.Type, RevUnavailable> = true;
export const ReviewClosedSchema = Schema.Struct({
  itemId: Schema.String,
  state: Schema.String,
});
export const reviewClosedMatches: Same<typeof ReviewClosedSchema.Type, ReviewClosed> = true;
export const ReviewHasConflictsSchema = Schema.Struct({
  conflicts: Schema.Unknown,
  itemId: Schema.String,
});
export const reviewHasConflictsMatches: Same<typeof ReviewHasConflictsSchema.Type, ReviewHasConflicts> = true;
export const ReviewLimitSchema = Schema.Struct({
  itemId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const reviewLimitMatches: Same<typeof ReviewLimitSchema.Type, ReviewLimit> = true;
export const ReviewNotFoundSchema = Schema.Struct({
  itemId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const reviewNotFoundMatches: Same<typeof ReviewNotFoundSchema.Type, ReviewNotFound> = true;
export const ReviewStaleSchema = Schema.Struct({
  itemId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plan: Schema.optionalKey(Schema.Unknown),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  snapshot: Schema.optionalKey(Schema.Unknown),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stale: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txIds: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const reviewStaleMatches: Same<typeof ReviewStaleSchema.Type, ReviewStale> = true;
export const ReviewUndecidedSchema = Schema.Struct({
  itemId: Schema.String,
  pending: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const reviewUndecidedMatches: Same<typeof ReviewUndecidedSchema.Type, ReviewUndecided> = true;
export const RoleInvalidSchema = Schema.Struct({
  field: Schema.String,
  file: Schema.String,
  reason: Schema.String,
});
export const roleInvalidMatches: Same<typeof RoleInvalidSchema.Type, RoleInvalid> = true;
export const RoleUnknownSchema = Schema.Struct({
  parentRole: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.String,
  roles: Schema.mutable(Schema.Array(Schema.String)),
});
export const roleUnknownMatches: Same<typeof RoleUnknownSchema.Type, RoleUnknown> = true;
export const RollbackIncompleteSchema = Schema.Struct({
  failed: Schema.mutable(Schema.Array(Schema.String)),
  session: Schema.String,
});
export const rollbackIncompleteMatches: Same<typeof RollbackIncompleteSchema.Type, RollbackIncomplete> = true;
export const RootDropSuspectSchema = Schema.Struct({
  gone: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  live: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const rootDropSuspectMatches: Same<typeof RootDropSuspectSchema.Type, RootDropSuspect> = true;
export const RootUnmountedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const rootUnmountedMatches: Same<typeof RootUnmountedSchema.Type, RootUnmounted> = true;
export const RootVolumeChangedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const rootVolumeChangedMatches: Same<typeof RootVolumeChangedSchema.Type, RootVolumeChanged> = true;
export const RuleDeniedSchema = Schema.Struct({
  command: Schema.optionalKey(Schema.NullOr(Schema.String)),
  layer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  matchedAs: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  source: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const ruleDeniedMatches: Same<typeof RuleDeniedSchema.Type, RuleDenied> = true;
export const SandboxDisabledSchema = Schema.Struct({
  cliHome: Schema.optionalKey(Schema.NullOr(Schema.String)),
  os: Schema.String,
  profile: Schema.String,
  question: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  sandbox: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sandboxDisabledMatches: Same<typeof SandboxDisabledSchema.Type, SandboxDisabled> = true;
export const SandboxEnvSchema = Schema.Struct({
  name: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sandboxEnvMatches: Same<typeof SandboxEnvSchema.Type, SandboxEnv> = true;
export const SandboxNetworkUnfilteredSchema = Schema.Struct({
  error: Schema.optionalKey(Schema.NullOr(Schema.String)),
  os: Schema.String,
  reason: NetworkUnfilteredReasonSchema,
});
export const sandboxNetworkUnfilteredMatches: Same<typeof SandboxNetworkUnfilteredSchema.Type, SandboxNetworkUnfiltered> = true;
export const SandboxUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  enabled: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  error: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exit: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  installed: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  need: Schema.optionalKey(Schema.NullOr(Schema.String)),
  os: Schema.optionalKey(Schema.NullOr(Schema.String)),
  profile: Schema.optionalKey(Schema.NullOr(Schema.String)),
  program: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sandbox: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stderr: Schema.optionalKey(Schema.NullOr(Schema.String)),
  step: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sandboxUnavailableMatches: Same<typeof SandboxUnavailableSchema.Type, SandboxUnavailable> = true;
export const SavedPromptUnknownSchema = Schema.Struct({
  name: Schema.String,
  prompts: Schema.mutable(Schema.Array(Schema.String)),
});
export const savedPromptUnknownMatches: Same<typeof SavedPromptUnknownSchema.Type, SavedPromptUnknown> = true;
export const SchemaVersionSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  expected: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  schemaVersion: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  supported: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.Unknown),
});
export const schemaVersionMatches: Same<typeof SchemaVersionSchema.Type, SchemaVersion> = true;
export const ScopeDeniedSchema = Schema.Struct({
  allowed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  principal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  scopes: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  statusReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const scopeDeniedMatches: Same<typeof ScopeDeniedSchema.Type, ScopeDenied> = true;
export const SearchQueryInvalidSchema = Schema.Struct({
  maxChars: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  maxTerms: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const searchQueryInvalidMatches: Same<typeof SearchQueryInvalidSchema.Type, SearchQueryInvalid> = true;
export const SecretCorruptSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const secretCorruptMatches: Same<typeof SecretCorruptSchema.Type, SecretCorrupt> = true;
export const SecretInvalidSchema = Schema.Struct({
  field: Schema.String,
});
export const secretInvalidMatches: Same<typeof SecretInvalidSchema.Type, SecretInvalid> = true;
export const SecretNotFoundSchema = Schema.Struct({
  id: Schema.String,
});
export const secretNotFoundMatches: Same<typeof SecretNotFoundSchema.Type, SecretNotFound> = true;
export const SecretStoreUnavailableSchema = Schema.Struct({
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  platform: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const secretStoreUnavailableMatches: Same<typeof SecretStoreUnavailableSchema.Type, SecretStoreUnavailable> = true;
export const SecretStoreUnsafeSchema = Schema.Struct({
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  what: Schema.String,
});
export const secretStoreUnsafeMatches: Same<typeof SecretStoreUnsafeSchema.Type, SecretStoreUnsafe> = true;
export const SecretsFileStoreSchema = Schema.Struct({
  reason: Schema.String,
  wrapped: Schema.Boolean,
});
export const secretsFileStoreMatches: Same<typeof SecretsFileStoreSchema.Type, SecretsFileStore> = true;
export const SecretsKeyInvalidSchema = Schema.Struct({
  reason: Schema.String,
});
export const secretsKeyInvalidMatches: Same<typeof SecretsKeyInvalidSchema.Type, SecretsKeyInvalid> = true;
export const SecretsKeychainUnavailableSchema = Schema.Struct({
  reason: Schema.String,
});
export const secretsKeychainUnavailableMatches: Same<typeof SecretsKeychainUnavailableSchema.Type, SecretsKeychainUnavailable> = true;
export const SeedDiffersSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  compactionWaits: Schema.Boolean,
  discarded: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  readOnly: Schema.mutable(Schema.Array(Schema.String)),
  rebuild: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rebuildFailed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seqs: Schema.Unknown,
});
export const seedDiffersMatches: Same<typeof SeedDiffersSchema.Type, SeedDiffers> = true;
export const SeedPartialSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seqs: Schema.Unknown,
  supersedeWaits: Schema.Boolean,
});
export const seedPartialMatches: Same<typeof SeedPartialSchema.Type, SeedPartial> = true;
export const SeedUncomparedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  compactionWaits: Schema.Boolean,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  replayFailed: Schema.String,
  seqs: Schema.Unknown,
});
export const seedUncomparedMatches: Same<typeof SeedUncomparedSchema.Type, SeedUncompared> = true;
export const SegmentCollisionSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  reason: Schema.String,
});
export const segmentCollisionMatches: Same<typeof SegmentCollisionSchema.Type, SegmentCollision> = true;
export const ServerDataNotLocalSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  filesystem: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  override: Schema.String,
  path: Schema.String,
  resolved: Schema.String,
});
export const serverDataNotLocalMatches: Same<typeof ServerDataNotLocalSchema.Type, ServerDataNotLocal> = true;
export const ServerDataUnsafeSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const serverDataUnsafeMatches: Same<typeof ServerDataUnsafeSchema.Type, ServerDataUnsafe> = true;
export const ServerIdSharedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.String,
});
export const serverIdSharedMatches: Same<typeof ServerIdSharedSchema.Type, ServerIdShared> = true;
export const ServerRunningSchema = Schema.Struct({
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const serverRunningMatches: Same<typeof ServerRunningSchema.Type, ServerRunning> = true;
export const ServerStartFailedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pipe: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const serverStartFailedMatches: Same<typeof ServerStartFailedSchema.Type, ServerStartFailed> = true;
export const ServerTimeoutSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  deadline: Schema.optionalKey(Schema.NullOr(Schema.Number)),
  detail: Schema.optionalKey(Schema.Unknown),
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  waitedMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const serverTimeoutMatches: Same<typeof ServerTimeoutSchema.Type, ServerTimeout> = true;
export const ServerTooOldSchema = Schema.Struct({
  clientSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  serverSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const serverTooOldMatches: Same<typeof ServerTooOldSchema.Type, ServerTooOld> = true;
export const ServerUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  detail: Schema.optionalKey(Schema.Unknown),
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  env: Schema.optionalKey(Schema.NullOr(Schema.String)),
  feature: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  infoFile: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  operation: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  serverData: Schema.optionalKey(Schema.NullOr(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const serverUnavailableMatches: Same<typeof ServerUnavailableSchema.Type, ServerUnavailable> = true;
export const ServerUntrustedSchema = Schema.Struct({
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const serverUntrustedMatches: Same<typeof ServerUntrustedSchema.Type, ServerUntrusted> = true;
export const SessionBusySchema = Schema.Struct({
  children: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  instance: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sessionBusyMatches: Same<typeof SessionBusySchema.Type, SessionBusy> = true;
export const SessionEndedSchema = Schema.Struct({
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sessionEndedMatches: Same<typeof SessionEndedSchema.Type, SessionEnded> = true;
export const SessionInterruptedSchema = Schema.Struct({
  harness: Schema.optionalKey(Schema.NullOr(Schema.String)),
  httpStatus: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  instance: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  runId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  status: Schema.optionalKey(Schema.NullOr(Schema.String)),
  subtype: Schema.optionalKey(Schema.NullOr(Schema.String)),
  terminalReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sessionInterruptedMatches: Same<typeof SessionInterruptedSchema.Type, SessionInterrupted> = true;
export const SessionNotFoundSchema = Schema.Struct({
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const sessionNotFoundMatches: Same<typeof SessionNotFoundSchema.Type, SessionNotFound> = true;
export const SettingsInvalidSchema = Schema.Struct({
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const settingsInvalidMatches: Same<typeof SettingsInvalidSchema.Type, SettingsInvalid> = true;
export const SettingsWriteFailedSchema = Schema.Struct({
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.String,
});
export const settingsWriteFailedMatches: Same<typeof SettingsWriteFailedSchema.Type, SettingsWriteFailed> = true;
export const ShmRefusedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cap: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cleanup: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  producer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const shmRefusedMatches: Same<typeof ShmRefusedSchema.Type, ShmRefused> = true;
export const SlideBlockedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  delta: RationalSchema,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const slideBlockedMatches: Same<typeof SlideBlockedSchema.Type, SlideBlocked> = true;
export const SlotUnknownSchema = Schema.Struct({
  asset: Schema.String,
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  slot: Schema.String,
  slots: Schema.mutable(Schema.Array(Schema.String)),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const slotUnknownMatches: Same<typeof SlotUnknownSchema.Type, SlotUnknown> = true;
export const SocketPathTooLongSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  max: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  path: Schema.String,
});
export const socketPathTooLongMatches: Same<typeof SocketPathTooLongSchema.Type, SocketPathTooLong> = true;
export const SourceOutOfRangeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  time: Schema.String,
});
export const sourceOutOfRangeMatches: Same<typeof SourceOutOfRangeSchema.Type, SourceOutOfRange> = true;
export const SrtEmptyCueSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const srtEmptyCueMatches: Same<typeof SrtEmptyCueSchema.Type, SrtEmptyCue> = true;
export const SrtInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const srtInvalidMatches: Same<typeof SrtInvalidSchema.Type, SrtInvalid> = true;
export const SrtOverlapTrimmedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const srtOverlapTrimmedMatches: Same<typeof SrtOverlapTrimmedSchema.Type, SrtOverlapTrimmed> = true;
export const SrtShortCueSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const srtShortCueMatches: Same<typeof SrtShortCueSchema.Type, SrtShortCue> = true;
export const StageHeldSchema = Schema.Struct({
  reason: Schema.String,
  stage: Schema.String,
});
export const stageHeldMatches: Same<typeof StageHeldSchema.Type, StageHeld> = true;
export const StyleInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  style: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const styleInUseMatches: Same<typeof StyleInUseSchema.Type, StyleInUse> = true;
export const SvgInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const svgInvalidMatches: Same<typeof SvgInvalidSchema.Type, SvgInvalid> = true;
export const SvgUncheckedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  retryAfterMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  retryable: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
});
export const svgUncheckedMatches: Same<typeof SvgUncheckedSchema.Type, SvgUnchecked> = true;
export const SvgUnsafeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
});
export const svgUnsafeMatches: Same<typeof SvgUnsafeSchema.Type, SvgUnsafe> = true;
export const TemplateInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ExportSkipRowSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lines: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  picked: Schema.optionalKey(Schema.NullOr(ExportTemplatePickSchema)),
  reason: Schema.String,
  refusals: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  result: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  side: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  slot: Schema.optionalKey(Schema.NullOr(Schema.String)),
  warnings: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ReportErrorSchema)))),
  why: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const templateInvalidMatches: Same<typeof TemplateInvalidSchema.Type, TemplateInvalid> = true;
export const TemplateUncheckedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fingerprint: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  retryable: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  side: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const templateUncheckedMatches: Same<typeof TemplateUncheckedSchema.Type, TemplateUnchecked> = true;
export const ThirdPartyCodeNotAcceptedSchema = Schema.Struct({
  confined: Schema.Boolean,
});
export const thirdPartyCodeNotAcceptedMatches: Same<typeof ThirdPartyCodeNotAcceptedSchema.Type, ThirdPartyCodeNotAccepted> = true;
export const TicketLimitSchema = Schema.Struct({
  reason: Schema.String,
});
export const ticketLimitMatches: Same<typeof TicketLimitSchema.Type, TicketLimit> = true;
export const TimeOverflowSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  input: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const timeOverflowMatches: Same<typeof TimeOverflowSchema.Type, TimeOverflow> = true;
export const TimelineNestedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const timelineNestedMatches: Same<typeof TimelineNestedSchema.Type, TimelineNested> = true;
export const TimelineNotEmptySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const timelineNotEmptyMatches: Same<typeof TimelineNotEmptySchema.Type, TimelineNotEmpty> = true;
export const TlsFilesInvalidSchema = Schema.Struct({
  reason: Schema.String,
});
export const tlsFilesInvalidMatches: Same<typeof TlsFilesInvalidSchema.Type, TlsFilesInvalid> = true;
export const TokenRateLimitedSchema = Schema.Struct({
  retryAfterS: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tokenRateLimitedMatches: Same<typeof TokenRateLimitedSchema.Type, TokenRateLimited> = true;
export const TooManyPlansSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tooManyPlansMatches: Same<typeof TooManyPlansSchema.Type, TooManyPlans> = true;
export const TooManySuggestionsSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tooManySuggestionsMatches: Same<typeof TooManySuggestionsSchema.Type, TooManySuggestions> = true;
export const TooManyWatchesSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  waits: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const tooManyWatchesMatches: Same<typeof TooManyWatchesSchema.Type, TooManyWatches> = true;
export const ToolNameCollisionSchema = Schema.Struct({
  names: Schema.mutable(Schema.Array(Schema.String)),
  toolName: Schema.String,
});
export const toolNameCollisionMatches: Same<typeof ToolNameCollisionSchema.Type, ToolNameCollision> = true;
export const ToolTimeoutSchema = Schema.Struct({
  timeoutMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const toolTimeoutMatches: Same<typeof ToolTimeoutSchema.Type, ToolTimeout> = true;
export const TrackKindMismatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  trackKind: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const trackKindMismatchMatches: Same<typeof TrackKindMismatchSchema.Type, TrackKindMismatch> = true;
export const TrackLockedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const trackLockedMatches: Same<typeof TrackLockedSchema.Type, TrackLocked> = true;
export const TrackNotEmptySchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const trackNotEmptyMatches: Same<typeof TrackNotEmptySchema.Type, TrackNotEmpty> = true;
export const TransientTooLargeWhatSchema = Schema.Literals(["ops", "bytes"]);
export const transientTooLargeWhatMatches: Same<typeof TransientTooLargeWhatSchema.Type, TransientTooLargeWhat> = true;
export const TransientTooLargeSchema = Schema.Struct({
  have: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  what: TransientTooLargeWhatSchema,
});
export const transientTooLargeMatches: Same<typeof TransientTooLargeSchema.Type, TransientTooLarge> = true;
export const TransitionExistsSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  between: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  transition: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const transitionExistsMatches: Same<typeof TransitionExistsSchema.Type, TransitionExists> = true;
export const TransitionInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  between: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
  transition: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const transitionInvalidMatches: Same<typeof TransitionInvalidSchema.Type, TransitionInvalid> = true;
export const TransitionNoHandlesSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  have: RationalSchema,
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  need: RationalSchema,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  side: Schema.String,
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const transitionNoHandlesMatches: Same<typeof TransitionNoHandlesSchema.Type, TransitionNoHandles> = true;
export const TufDelegationSchema = Schema.Struct({
  role: Schema.String,
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const tufDelegationMatches: Same<typeof TufDelegationSchema.Type, TufDelegation> = true;
export const TufExpiredSchema = Schema.Struct({
  days: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  maxStaleDays: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  role: Schema.String,
});
export const tufExpiredMatches: Same<typeof TufExpiredSchema.Type, TufExpired> = true;
export const TufRollbackSchema = Schema.Struct({
  got: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  role: Schema.String,
  trusted: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const tufRollbackMatches: Same<typeof TufRollbackSchema.Type, TufRollback> = true;
export const TufSignatureSchema = Schema.Struct({
  role: Schema.String,
});
export const tufSignatureMatches: Same<typeof TufSignatureSchema.Type, TufSignature> = true;
export const TufTargetMismatchSchema = Schema.Struct({
  reason: Schema.String,
  role: Schema.optionalKey(Schema.NullOr(Schema.String)),
  target: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const tufTargetMismatchMatches: Same<typeof TufTargetMismatchSchema.Type, TufTargetMismatch> = true;
export const TufThresholdSchema = Schema.Struct({
  role: Schema.String,
  threshold: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  valid: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tufThresholdMatches: Same<typeof TufThresholdSchema.Type, TufThreshold> = true;
export const TxSetAsideSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  origin: Schema.String,
  reason: Schema.String,
  txId: Schema.String,
});
export const txSetAsideMatches: Same<typeof TxSetAsideSchema.Type, TxSetAside> = true;
export const TxTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.String,
});
export const txTooLargeMatches: Same<typeof TxTooLargeSchema.Type, TxTooLarge> = true;
export const UiActionOriginSchema = Schema.Literals(["person", "agent"]);
export const uiActionOriginMatches: Same<typeof UiActionOriginSchema.Type, UiActionOrigin> = true;
export const UiActionRefFieldSchema = Schema.Literals(["connection", "command", "target"]);
export const uiActionRefFieldMatches: Same<typeof UiActionRefFieldSchema.Type, UiActionRefField> = true;
export const UiActionRefReasonSchema = Schema.Literals(["missing", "unknown", "ended", "mismatch"]);
export const uiActionRefReasonMatches: Same<typeof UiActionRefReasonSchema.Type, UiActionRefReason> = true;
export const UiActionRefInvalidSchema = Schema.Struct({
  field: Schema.optionalKey(Schema.NullOr(UiActionRefFieldSchema)),
  reason: UiActionRefReasonSchema,
});
export const uiActionRefInvalidMatches: Same<typeof UiActionRefInvalidSchema.Type, UiActionRefInvalid> = true;
export const UiAgentParitySchema = Schema.Struct({
  command: Schema.String,
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  surface: Schema.String,
});
export const uiAgentParityMatches: Same<typeof UiAgentParitySchema.Type, UiAgentParity> = true;
export const UiConfirmationReasonSchema = Schema.Literals(["expired", "unknown", "mismatch"]);
export const uiConfirmationReasonMatches: Same<typeof UiConfirmationReasonSchema.Type, UiConfirmationReason> = true;
export const UiConfirmationInvalidSchema = Schema.Struct({
  reason: UiConfirmationReasonSchema,
});
export const uiConfirmationInvalidMatches: Same<typeof UiConfirmationInvalidSchema.Type, UiConfirmationInvalid> = true;
export const UiConfirmationRequiredSchema = Schema.Struct({
  args: Schema.Unknown,
  command: Schema.String,
  origin: UiActionOriginSchema,
  plugin: Schema.String,
  title: Schema.String,
  token: Schema.String,
  via: Schema.String,
});
export const uiConfirmationRequiredMatches: Same<typeof UiConfirmationRequiredSchema.Type, UiConfirmationRequired> = true;
export const UiStateProblemSchema = Schema.Struct({
  message: Schema.String,
  path: Schema.String,
  reason: Schema.String,
});
export const uiStateProblemMatches: Same<typeof UiStateProblemSchema.Type, UiStateProblem> = true;
export const UiInputInvalidSchema = Schema.Struct({
  name: Schema.String,
  problems: Schema.mutable(Schema.Array(UiStateProblemSchema)),
});
export const uiInputInvalidMatches: Same<typeof UiInputInvalidSchema.Type, UiInputInvalid> = true;
export const UiLabelMissingSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  surface: Schema.String,
});
export const uiLabelMissingMatches: Same<typeof UiLabelMissingSchema.Type, UiLabelMissing> = true;
export const UiRateLimitedSchema = Schema.Struct({
  method: Schema.String,
  plugin: Schema.String,
  retryAfterMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const uiRateLimitedMatches: Same<typeof UiRateLimitedSchema.Type, UiRateLimited> = true;
export const UiSpaceUnknownSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  space: Schema.String,
});
export const uiSpaceUnknownMatches: Same<typeof UiSpaceUnknownSchema.Type, UiSpaceUnknown> = true;
export const UiStateInvalidSchema = Schema.Struct({
  plugin: Schema.String,
  problems: Schema.mutable(Schema.Array(UiStateProblemSchema)),
  surface: Schema.String,
});
export const uiStateInvalidMatches: Same<typeof UiStateInvalidSchema.Type, UiStateInvalid> = true;
export const UiSurfaceReasonSchema = Schema.Literal("notRevealable");
export const uiSurfaceReasonMatches: Same<typeof UiSurfaceReasonSchema.Type, UiSurfaceReason> = true;
export const UiSurfaceUnknownSchema = Schema.Struct({
  plugin: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(UiSurfaceReasonSchema)),
  surface: Schema.String,
});
export const uiSurfaceUnknownMatches: Same<typeof UiSurfaceUnknownSchema.Type, UiSurfaceUnknown> = true;
export const UiToolGestureUnsupportedSchema = Schema.Struct({
  gesture: Schema.String,
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tool: Schema.String,
});
export const uiToolGestureUnsupportedMatches: Same<typeof UiToolGestureUnsupportedSchema.Type, UiToolGestureUnsupported> = true;
export const UnauthenticatedSchema = Schema.Struct({
  acl: Schema.optionalKey(Schema.Unknown),
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unauthenticatedMatches: Same<typeof UnauthenticatedSchema.Type, Unauthenticated> = true;
export const UnboundPlaceholderSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  baseRev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  placeholder: Schema.String,
  rev: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  segment: Schema.optionalKey(Schema.NullOr(Schema.String)),
  seq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  txId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unboundPlaceholderMatches: Same<typeof UnboundPlaceholderSchema.Type, UnboundPlaceholder> = true;
export const UnknownMessageSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unknownMessageMatches: Same<typeof UnknownMessageSchema.Type, UnknownMessage> = true;
export const UnsupportedContainerSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  container: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fragmented: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unsupportedContainerMatches: Same<typeof UnsupportedContainerSchema.Type, UnsupportedContainer> = true;
export const UnsupportedPixelFormatSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bitDepth: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  colourSpace: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  layout: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  quad: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unsupportedPixelFormatMatches: Same<typeof UnsupportedPixelFormatSchema.Type, UnsupportedPixelFormat> = true;
export const UnsupportedTransformSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  matrix: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt()))))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  projectionType: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const unsupportedTransformMatches: Same<typeof UnsupportedTransformSchema.Type, UnsupportedTransform> = true;
export const VerifyFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  failed: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  report: Schema.Unknown,
});
export const verifyFailedMatches: Same<typeof VerifyFailedSchema.Type, VerifyFailed> = true;
export const WaitChildSchema = Schema.Struct({
  child: Schema.String,
  queued: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  status: Schema.String,
});
export const waitChildMatches: Same<typeof WaitChildSchema.Type, WaitChild> = true;
export const WaitTimeoutSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  children: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(WaitChildSchema)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  ids: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  jobs: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  timeoutMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const waitTimeoutMatches: Same<typeof WaitTimeoutSchema.Type, WaitTimeout> = true;
export const WatchLaggingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  buffer: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bufferSize: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lastNode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lastSeq: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  projectId: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sessionId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const watchLaggingMatches: Same<typeof WatchLaggingSchema.Type, WatchLagging> = true;
export const WordRangeInvalidSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  candidates: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  clip: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  current: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.String,
  remapped: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sourceMs: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  transcriptWords: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  words: Schema.String,
});
export const wordRangeInvalidMatches: Same<typeof WordRangeInvalidSchema.Type, WordRangeInvalid> = true;
export const WorkerCrashedSchema = Schema.Struct({
  abandoned: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  checkFailed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  crashRuns: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  foreign: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  heldFiles: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  isolation: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  killed: Schema.optionalKey(Schema.NullOr(Schema.String)),
  limit: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  poisoned: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  protocol: Schema.optionalKey(Schema.NullOr(Schema.String)),
  resourceFault: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  resourceHealthy: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sampled: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  scope: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stderrTail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  used: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const workerCrashedMatches: Same<typeof WorkerCrashedSchema.Type, WorkerCrashed> = true;
export const WorkerHungSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const workerHungMatches: Same<typeof WorkerHungSchema.Type, WorkerHung> = true;
export const WorkerOomSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  exitCode: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sampled: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  signal: Schema.optionalKey(Schema.NullOr(Schema.String)),
  used: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const workerOomMatches: Same<typeof WorkerOomSchema.Type, WorkerOom> = true;
export const WorkerProtocolMismatchSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  got: Schema.optionalKey(Schema.Unknown),
  host: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const workerProtocolMismatchMatches: Same<typeof WorkerProtocolMismatchSchema.Type, WorkerProtocolMismatch> = true;
export const WorkerUnavailableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  error: Schema.optionalKey(Schema.NullOr(Schema.String)),
  family: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  pool: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  what: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const workerUnavailableMatches: Same<typeof WorkerUnavailableSchema.Type, WorkerUnavailable> = true;
export const WorkflowChangedSchema = Schema.Struct({
  id: Schema.String,
});
export const workflowChangedMatches: Same<typeof WorkflowChangedSchema.Type, WorkflowChanged> = true;
export const WorkflowNotEnabledSchema = Schema.Struct({
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const workflowNotEnabledMatches: Same<typeof WorkflowNotEnabledSchema.Type, WorkflowNotEnabled> = true;
export const WorkflowStepFailedSchema = Schema.Struct({
  code: Schema.String,
  step: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const workflowStepFailedMatches: Same<typeof WorkflowStepFailedSchema.Type, WorkflowStepFailed> = true;
export const WorkflowUnknownSchema = Schema.Struct({
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const workflowUnknownMatches: Same<typeof WorkflowUnknownSchema.Type, WorkflowUnknown> = true;
export const WorkspaceFullSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  used: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const workspaceFullMatches: Same<typeof WorkspaceFullSchema.Type, WorkspaceFull> = true;

/** The Effect schema of each typed code's details, by code; an untyped code has none. */
export const ERROR_DETAILS_SCHEMA = {
  ACCOUNT_CONFIRM_STALE: AccountConfirmStaleSchema,
  AGENT_ARGS: AgentArgsSchema,
  ALREADY_EXISTS: AlreadyExistsSchema,
  ALREADY_LINKED: AlreadyLinkedSchema,
  ANALYSIS_FAILED: AnalysisFailedSchema,
  ANALYSIS_LANGUAGE_NOT_CHOSEN: AnalysisLanguageNotChosenSchema,
  ANALYSIS_LANGUAGE_UNSUPPORTED: AnalysisLanguageUnsupportedSchema,
  ANALYZER_NOT_FOUND: AnalyzerNotFoundSchema,
  APPLY_INVALID: ApplyInvalidSchema,
  APPROVAL_DENIED: ApprovalDeniedSchema,
  APPROVAL_EXPIRED: ApprovalExpiredSchema,
  APPROVAL_LIMIT: ApprovalLimitSchema,
  APPROVAL_NOT_FOUND: ApprovalNotFoundSchema,
  APPROVAL_PENDING: ApprovalPendingSchema,
  APPROVAL_REQUIRED: ApprovalRequiredSchema,
  ARTIFACT_NOT_FOUND: ArtifactNotFoundSchema,
  ARTIFACT_STALE: ArtifactStaleSchema,
  ASSET_CHANGED: AssetChangedSchema,
  ASSET_HASH_MISSING: AssetHashMissingSchema,
  ASSET_IN_USE: AssetInUseSchema,
  ASSET_NOT_FOUND: AssetNotFoundSchema,
  ASSET_ROOT_UNMAPPED: AssetRootUnmappedSchema,
  ASSET_TOO_LARGE: AssetTooLargeSchema,
  ASSET_TYPE_UNSUPPORTED: AssetTypeUnsupportedSchema,
  ASSET_UNREADABLE: AssetUnreadableSchema,
  ASSET_UPDATE_INVALID: AssetUpdateInvalidSchema,
  AUDIO_EFFECT_UNAVAILABLE: AudioEffectUnavailableSchema,
  AUDIO_NON_FINITE: AudioNonFiniteSchema,
  AUDIO_STRETCH_EXTREME: AudioStretchExtremeSchema,
  BASE_REV_AHEAD: BaseRevAheadSchema,
  BINDINGS_MISMATCH: BindingsMismatchSchema,
  BIN_CYCLE: BinCycleSchema,
  BIN_NOT_EMPTY: BinNotEmptySchema,
  BRANCH_AMBIGUOUS: BranchAmbiguousSchema,
  BRANCH_ARCHIVED: BranchArchivedSchema,
  BRANCH_IN_USE: BranchInUseSchema,
  BRANCH_NOT_ALLOWED: BranchNotAllowedSchema,
  BRANCH_NOT_FOUND: BranchNotFoundSchema,
  BRANCH_PROTECTED: BranchProtectedSchema,
  BUDGET_EXCEEDED: BudgetExceededSchema,
  CACHE_IO: CacheIoSchema,
  CALL_LIMIT: CallLimitSchema,
  CALL_TOO_LARGE: CallTooLargeSchema,
  CANCELLED: CancelledSchema,
  CAPTIONS_UNMEASURED: CaptionsUnmeasuredSchema,
  CAPTION_OVERFLOW: CaptionOverflowSchema,
  CAPTION_TOO_LONG: CaptionTooLongSchema,
  CATALOGUE_INVALID: CatalogueInvalidSchema,
  CATALOG_ARGS_INVALID: CatalogArgsInvalidSchema,
  CATALOG_ARG_NOT_CLONEABLE: CatalogArgNotCloneableSchema,
  CATALOG_EXTENSION_UNKNOWN: CatalogExtensionUnknownSchema,
  CATALOG_NOT_OPEN: CatalogNotOpenSchema,
  CATALOG_OP_FAILED: CatalogOpFailedSchema,
  CATALOG_OP_UNKNOWN: CatalogOpUnknownSchema,
  CATALOG_RESULT_NOT_CLONEABLE: CatalogResultNotCloneableSchema,
  CATALOG_TEST_FAULT: CatalogTestFaultSchema,
  CATALOG_THREAD_EXITED: CatalogThreadExitedSchema,
  CATALOG_THREAD_FAILED: CatalogThreadFailedSchema,
  CATALOG_TOO_NEW: CatalogTooNewSchema,
  CHECKPOINT_TOO_LARGE: CheckpointTooLargeSchema,
  CLIP_EMPTY: ClipEmptySchema,
  CLIP_NEGATIVE: ClipNegativeSchema,
  CLIP_OVERLAP: ClipOverlapSchema,
  CLOCK_SUSPECT: ClockSuspectSchema,
  CODEC_UNAVAILABLE: CodecUnavailableSchema,
  COLOUR_PROFILE_UNSUPPORTED: ColourProfileUnsupportedSchema,
  COMMAND_RETIRED: CommandRetiredSchema,
  CONFIRMATION_REQUIRED: ConfirmationRequiredSchema,
  CONFLICT: ConflictDetailsSchema,
  CONSENT_UI_ONLY: ConsentUiOnlySchema,
  CONSOLE_NEEDS_TTY: ConsoleNeedsTtySchema,
  CONTROL_DB_BUSY: ControlDbBusySchema,
  CONTROL_DB_TOO_NEW: ControlDbTooNewSchema,
  COPYLEFT_NOT_ACCEPTED: CopyleftNotAcceptedSchema,
  CREDENTIAL_EXPIRED: CredentialExpiredSchema,
  CREDENTIAL_LIMIT: CredentialLimitSchema,
  CREDENTIAL_REVOKED: CredentialRevokedSchema,
  CURSOR_INVALID: CursorInvalidSchema,
  CUSTOMISE_EDITED: CustomiseEditedSchema,
  CUSTOMISE_KEY_UNKNOWN: CustomiseKeyUnknownSchema,
  CUSTOMISE_LOCKED: CustomiseLockedSchema,
  CUSTOMISE_NOT_PROJECT_SETTABLE: CustomiseNotProjectSettableSchema,
  CUSTOMISE_VALUE_TOO_LARGE: CustomiseValueTooLargeSchema,
  DB_CORRUPT: DbCorruptSchema,
  DB_ERROR: DbErrorSchema,
  DB_IN_USE: DbInUseSchema,
  DB_TOO_NEW: DbTooNewSchema,
  DECODER_HUNG: DecoderHungSchema,
  DECODE_FAILED: DecodeFailedSchema,
  DEPTH_EXCEEDED: DepthExceededSchema,
  DEVICE_LIMIT: DeviceLimitSchema,
  DEVICE_TAG_COLLISION: DeviceTagCollisionSchema,
  DIR_EMPTY_SUSPECT: DirEmptySuspectSchema,
  DPOP_INVALID: DpopInvalidSchema,
  DPOP_NONCE: DpopNonceSchema,
  DUPLICATE_ID: DuplicateIdSchema,
  DUPLICATE_PLACEHOLDER: DuplicatePlaceholderSchema,
  EDIT_TOO_NEW: EditTooNewSchema,
  ENCODER_HUNG: EncoderHungSchema,
  ENGINE_BUSY: EngineBusySchema,
  ENGINE_CLOSED: EngineClosedSchema,
  EVENT_INVALID: EventInvalidSchema,
  EVENT_KIND_UNKNOWN: EventKindUnknownSchema,
  EVENT_TOO_LARGE: EventTooLargeSchema,
  EXPORT_ASPECT_FIT: ExportAspectFitSchema,
  EXPORT_DESTINATION: ExportDestinationSchema,
  EXPORT_QUALITY_LOW: ExportQualityLowSchema,
  EXPORT_TEMPLATE_UNSUPPORTED: ExportTemplateUnsupportedSchema,
  FILE_CHANGED: FileChangedSchema,
  FILE_CLOUD_ONLY: FileCloudOnlySchema,
  FILE_INPUT_TOO_LARGE: FileInputTooLargeSchema,
  FILE_NOT_FOUND: FileNotFoundSchema,
  FILE_NOT_LISTED: FileNotListedSchema,
  FILE_OUTPUT_INVALID: FileOutputInvalidSchema,
  FILE_TOO_LARGE: FileTooLargeSchema,
  FILE_TYPE_REFUSED: FileTypeRefusedSchema,
  FONTS_DAMAGED: FontsDamagedSchema,
  FONT_CATALOG_INVALID: FontCatalogInvalidSchema,
  FONT_FETCH_FAILED: FontFetchFailedSchema,
  FONT_IN_USE: FontInUseSchema,
  FONT_MISSING: FontMissingSchema,
  FONT_NOT_IN_CATALOG: FontNotInCatalogSchema,
  FONT_PINNED: FontPinnedSchema,
  FONT_UNPINNED: FontUnpinnedSchema,
  FORMAT_TEMPLATE_INVALID: FormatTemplateInvalidSchema,
  FRAME_TOO_LARGE: FrameTooLargeSchema,
  GENESIS_MISMATCH: GenesisMismatchSchema,
  GPU_DEVICE_LOST: GpuDeviceLostSchema,
  GPU_OUT_OF_MEMORY: GpuOutOfMemorySchema,
  GPU_UNAVAILABLE: GpuUnavailableSchema,
  GUIDE_TOPIC_UNKNOWN: GuideTopicUnknownSchema,
  HARNESS_UNKNOWN: HarnessUnknownSchema,
  HELPER_FAILED: HelperFailedSchema,
  HISTORY_REWOUND: HistoryRewoundSchema,
  HOOK_BLOCKED: HookBlockedSchema,
  HOOK_TIMEOUT: HookTimeoutSchema,
  HOST_GONE: HostGoneSchema,
  HUMAN_ONLY: HumanOnlySchema,
  IDEM_KEY_REUSED: IdemKeyReusedSchema,
  IDENTITY_MISMATCH: IdentityMismatchSchema,
  INGEST_BUSY: IngestBusySchema,
  INGEST_CHUNK_HASH: IngestChunkHashSchema,
  INGEST_EXPIRED: IngestExpiredSchema,
  INGEST_HASH_MISMATCH: IngestHashMismatchSchema,
  INGEST_NOT_FOUND: IngestNotFoundSchema,
  INGEST_OFFSET: IngestOffsetSchema,
  INGEST_PAUSED: IngestPausedSchema,
  INGEST_PLACE_REFUSED: IngestPlaceRefusedSchema,
  INGEST_QUOTA: IngestQuotaSchema,
  INGEST_TOO_MANY: IngestTooManySchema,
  INSERT_INSIDE_CLIP: InsertInsideClipSchema,
  INVALID_ARGS: InvalidArgsSchema,
  INVALID_ARGUMENT: InvalidArgumentSchema,
  INVALID_FORMAT: InvalidFormatSchema,
  INVALID_ID: InvalidIdSchema,
  INVALID_NAME: InvalidNameSchema,
  INVALID_OP: InvalidOpSchema,
  INVALID_PATCH: InvalidPatchSchema,
  INVALID_PATH: InvalidPathSchema,
  INVALID_TIME: InvalidTimeSchema,
  IO_ERROR: IoErrorSchema,
  JOBHOST_STATE: JobhostStateSchema,
  JOB_CANCELLED: JobCancelledSchema,
  JOB_ENDED: JobEndedSchema,
  JOB_FAILED: JobFailedSchema,
  JOB_INPUT_INVALID: JobInputInvalidSchema,
  JOB_INTERRUPTED: JobInterruptedSchema,
  JOB_KIND_UNKNOWN: JobKindUnknownSchema,
  JOB_NOT_FOUND: JobNotFoundSchema,
  JOB_PARAMS_INVALID: JobParamsInvalidSchema,
  JOB_QUEUE_FULL: JobQueueFullSchema,
  JOB_STALLED: JobStalledSchema,
  JOB_TIMEOUT: JobTimeoutSchema,
  JOURNAL_TIMEOUT: JournalTimeoutSchema,
  JOURNAL_UNAVAILABLE: JournalUnavailableSchema,
  KEYFRAME_EXISTS: KeyframeExistsSchema,
  KEY_FILE_INVALID: KeyFileInvalidSchema,
  LAYER_UNAVAILABLE: LayerUnavailableSchema,
  LEASE_LOST: LeaseLostSchema,
  LEASE_TAKEOVER_REFUSED: LeaseTakeoverRefusedSchema,
  LEVEL_RAISED: LevelRaisedSchema,
  LIBRARY_BATCH_INVALID: LibraryBatchInvalidSchema,
  LIBRARY_BATCH_REFUSED: LibraryBatchRefusedSchema,
  LIBRARY_ID_TAKEN: LibraryIdTakenSchema,
  LIBRARY_METADATA_ONLY: LibraryMetadataOnlySchema,
  LIBRARY_NAME_TAKEN: LibraryNameTakenSchema,
  LIBRARY_NOT_FOUND: LibraryNotFoundSchema,
  LIBRARY_OFFLINE: LibraryOfflineSchema,
  LIBRARY_OVERLAP: LibraryOverlapSchema,
  LIBRARY_PAUSED: LibraryPausedSchema,
  LIBRARY_ROOT_INVALID: LibraryRootInvalidSchema,
  LIBRARY_ROOT_SUSPECT: LibraryRootSuspectSchema,
  LIBRARY_ROOT_UNREADABLE: LibraryRootUnreadableSchema,
  LINK_LEGS_OVERLAP: LinkLegsOverlapSchema,
  LISTEN_NEEDS_TLS: ListenNeedsTlsSchema,
  LOCAL_ENDPOINT_UNENCRYPTED: LocalEndpointUnencryptedSchema,
  LOGIN_PATH_UNREAD: LoginPathUnreadSchema,
  LOUDNESS_TARGET_UNREACHABLE: LoudnessTargetUnreachableSchema,
  LUT_INVALID: LutInvalidSchema,
  MANIFEST_TOO_LARGE: ManifestTooLargeSchema,
  MASK_CYCLE: MaskCycleSchema,
  MASK_SOURCE_IN_USE: MaskSourceInUseSchema,
  MATTE_MISSING: MatteMissingSchema,
  MATTE_PRODUCER_UNAVAILABLE: MatteProducerUnavailableSchema,
  MEDIA_BUSY: MediaBusySchema,
  MEDIA_CORRUPT: MediaCorruptSchema,
  MEDIA_FETCH_FAILED: MediaFetchFailedSchema,
  MEDIA_LIMIT: MediaLimitSchema,
  MODELS_FETCHING: ModelsFetchingSchema,
  MODEL_CONTEXT_EXCEEDED: ModelContextExceededSchema,
  MODEL_DOWNLOAD_FAILED: ModelDownloadFailedSchema,
  MODEL_HASH_MISMATCH: ModelHashMismatchSchema,
  MODEL_IN_USE: ModelInUseSchema,
  MODEL_LICENCE_REFUSED: ModelLicenceRefusedSchema,
  MODEL_MISSING: ModelMissingSchema,
  MODEL_UNKNOWN: ModelUnknownSchema,
  MODE_FORBIDS: ModeForbidsSchema,
  MODE_INVALID: ModeInvalidSchema,
  MOUNT_CACHE_UNSAFE: MountCacheUnsafeSchema,
  MOVE_INTO_ITSELF: MoveIntoItselfSchema,
  NAME_COLLISION: NameCollisionSchema,
  NAME_TAKEN: NameTakenSchema,
  NAME_UNQUALIFIED: NameUnqualifiedSchema,
  NESTED_CYCLE: NestedCycleSchema,
  NESTED_TOO_LARGE: NestedTooLargeSchema,
  NEWER_FORMAT: NewerFormatSchema,
  NOTHING_TO_REDO: NothingToRedoSchema,
  NOTHING_TO_UNDO: NothingToUndoSchema,
  NOT_ADJACENT: NotAdjacentSchema,
  NOT_A_PROJECT_DB: NotAProjectDbSchema,
  NOT_FOUND: NotFoundDetailsSchema,
  ORIGINALS_MISSING: OriginalsMissingSchema,
  OVERWRITE_SPLITS_ITEM: OverwriteSplitsItemSchema,
  PACKAGE_TOO_LARGE: PackageTooLargeSchema,
  PACKAGE_UNSAFE: PackageUnsafeSchema,
  PAIRING_RATE_LIMITED: PairingRateLimitedSchema,
  PARAM_ANIMATED: ParamAnimatedSchema,
  PARAM_NOT_ANIMATABLE: ParamNotAnimatableSchema,
  PARAM_TYPE: ParamWrongTypeSchema,
  PARAM_UNKNOWN: ParamUnknownSchema,
  PATH_AMBIGUOUS: PathAmbiguousSchema,
  PATH_NOT_ALLOWED: PathNotAllowedSchema,
  PENDING_DROPPED: PendingDroppedSchema,
  PENDING_FULL: PendingFullSchema,
  PIPE_SQUATTED: PipeSquattedSchema,
  PIPE_UNSUPPORTED: PipeUnsupportedSchema,
  PLAN_EXPIRED: PlanExpiredSchema,
  PLAN_MISMATCH: PlanMismatchSchema,
  PLUGINS_UNCONFINED: PluginsUnconfinedSchema,
  PLUGIN_ALREADY_INSTALLED: PluginAlreadyInstalledSchema,
  PLUGIN_AUTHORITY_RETIRED: PluginAuthorityRetiredSchema,
  PLUGIN_BUNDLED: PluginBundledSchema,
  PLUGIN_BUNDLED_MISMATCH: PluginBundledMismatchSchema,
  PLUGIN_COMMAND_RENAMED: PluginCommandRenamedSchema,
  PLUGIN_COMMAND_REPOINTED: PluginCommandRepointedSchema,
  PLUGIN_CONTRIBUTION_UNSUPPORTED: PluginContributionUnsupportedSchema,
  PLUGIN_CRASHED: PluginCrashedSchema,
  PLUGIN_CRASH_LOOP: PluginCrashLoopSchema,
  PLUGIN_DISABLED: PluginDisabledSchema,
  PLUGIN_DOWNGRADE_REFUSED: PluginDowngradeRefusedSchema,
  PLUGIN_HOST_API: PluginHostApiSchema,
  PLUGIN_HOST_TOO_OLD: PluginHostTooOldSchema,
  PLUGIN_MANIFEST_INVALID: PluginManifestInvalidSchema,
  PLUGIN_NODE_VERSION: PluginNodeVersionSchema,
  PLUGIN_NOT_ENABLED_FOR_PROJECT: PluginNotEnabledForProjectSchema,
  PLUGIN_NOT_FOUND: PluginNotFoundSchema,
  PLUGIN_NOT_INSTALLED: PluginNotInstalledSchema,
  PLUGIN_PLATFORM: PluginPlatformSchema,
  PLUGIN_REVOKED: PluginRevokedSchema,
  PLUGIN_RUNTIME_UNAVAILABLE: PluginRuntimeUnavailableSchema,
  PLUGIN_TIMEOUT: PluginTimeoutSchema,
  PLUGIN_TX_INVALID: PluginTxInvalidSchema,
  POISON_ITEM: PoisonItemSchema,
  POLICY_BUSY: PolicyBusySchema,
  PREVIEW_STALLED: PreviewStalledSchema,
  PREVIEW_UNSUPPORTED: PreviewUnsupportedSchema,
  PRICING_UNKNOWN: PricingUnknownSchema,
  PRIVATE_FILE_UNSAFE: PrivateFileUnsafeSchema,
  PROFILE_CHANGED: ProfileChangedSchema,
  PROFILE_UNKNOWN: ProfileUnknownSchema,
  PROJECT_COPY: ProjectCopySchema,
  PROJECT_DB_MISMATCH: ProjectDbMismatchSchema,
  PROJECT_DB_MISSING: ProjectDbMissingSchema,
  PROJECT_DIR_UNWRITABLE: ProjectDirUnwritableSchema,
  PROJECT_EXISTS: ProjectExistsSchema,
  PROJECT_HOOKS_UNTRUSTED: ProjectHooksUntrustedSchema,
  PROJECT_INVALID: ProjectInvalidSchema,
  PROJECT_NOT_FOUND: ProjectNotFoundSchema,
  PROJECT_ORIGINAL_UNREACHABLE: ProjectOriginalUnreachableSchema,
  PROJECT_READ_ONLY: ProjectReadOnlySchema,
  PROTOCOL_ERROR: ProtocolErrorSchema,
  PROTOCOL_MISMATCH: ProtocolMismatchSchema,
  PROVIDER_ACCOUNT_CHANGED: ProviderAccountChangedSchema,
  PROVIDER_AMBIGUOUS: ProviderAmbiguousSchema,
  PROVIDER_AUTH: ProviderAuthSchema,
  PROVIDER_EXITED: ProviderExitedSchema,
  PROVIDER_OVERLOADED: ProviderOverloadedSchema,
  PROVIDER_PROTOCOL: ProviderProtocolSchema,
  PROVIDER_RATE_LIMITED: ProviderRateLimitedSchema,
  PROVIDER_UNAVAILABLE: ProviderUnavailableSchema,
  PROVIDER_VERSION: ProviderVersionSchema,
  PROXY_UNAVAILABLE: ProxyUnavailableSchema,
  REBUILD_DEFERRED: RebuildDeferredSchema,
  REBUILD_WOULD_LOSE: RebuildWouldLoseSchema,
  RECORD_TOO_LARGE: RecordTooLargeSchema,
  REGISTRY_AMBIGUOUS: RegistryAmbiguousSchema,
  REGISTRY_EXISTS: RegistryExistsSchema,
  REGISTRY_INVALID: RegistryInvalidSchema,
  REGISTRY_NOT_FOUND: RegistryNotFoundSchema,
  REGISTRY_STALE: RegistryStaleSchema,
  REGISTRY_UNREACHABLE: RegistryUnreachableSchema,
  REGISTRY_UNTRUSTED: RegistryUntrustedSchema,
  REPLAY_FAILED: ReplayFailedSchema,
  RESOURCE_STUCK: ResourceStuckSchema,
  RESULT_TOO_LARGE: ResultTooLargeSchema,
  REVIEW_CLOSED: ReviewClosedSchema,
  REVIEW_HAS_CONFLICTS: ReviewHasConflictsSchema,
  REVIEW_LIMIT: ReviewLimitSchema,
  REVIEW_NOT_FOUND: ReviewNotFoundSchema,
  REVIEW_STALE: ReviewStaleSchema,
  REVIEW_UNDECIDED: ReviewUndecidedSchema,
  REV_GAP: RevGapSchema,
  REV_UNAVAILABLE: RevUnavailableSchema,
  ROLE_INVALID: RoleInvalidSchema,
  ROLE_UNKNOWN: RoleUnknownSchema,
  ROLLBACK_INCOMPLETE: RollbackIncompleteSchema,
  ROOT_DROP_SUSPECT: RootDropSuspectSchema,
  ROOT_UNMOUNTED: RootUnmountedSchema,
  ROOT_VOLUME_CHANGED: RootVolumeChangedSchema,
  RULE_DENIED: RuleDeniedSchema,
  SANDBOX_DISABLED: SandboxDisabledSchema,
  SANDBOX_ENV: SandboxEnvSchema,
  SANDBOX_NETWORK_UNFILTERED: SandboxNetworkUnfilteredSchema,
  SANDBOX_UNAVAILABLE: SandboxUnavailableSchema,
  SAVED_PROMPT_UNKNOWN: SavedPromptUnknownSchema,
  SCHEMA_VERSION: SchemaVersionSchema,
  SCOPE_DENIED: ScopeDeniedSchema,
  SEARCH_QUERY_INVALID: SearchQueryInvalidSchema,
  SECRETS_FILE_STORE: SecretsFileStoreSchema,
  SECRETS_KEYCHAIN_UNAVAILABLE: SecretsKeychainUnavailableSchema,
  SECRETS_KEY_INVALID: SecretsKeyInvalidSchema,
  SECRET_CORRUPT: SecretCorruptSchema,
  SECRET_INVALID: SecretInvalidSchema,
  SECRET_NOT_FOUND: SecretNotFoundSchema,
  SECRET_STORE_UNAVAILABLE: SecretStoreUnavailableSchema,
  SECRET_STORE_UNSAFE: SecretStoreUnsafeSchema,
  SEED_DIFFERS: SeedDiffersSchema,
  SEED_PARTIAL: SeedPartialSchema,
  SEED_UNCOMPARED: SeedUncomparedSchema,
  SEGMENT_COLLISION: SegmentCollisionSchema,
  SERVER_DATA_NOT_LOCAL: ServerDataNotLocalSchema,
  SERVER_DATA_UNSAFE: ServerDataUnsafeSchema,
  SERVER_ID_SHARED: ServerIdSharedSchema,
  SERVER_RUNNING: ServerRunningSchema,
  SERVER_START_FAILED: ServerStartFailedSchema,
  SERVER_TIMEOUT: ServerTimeoutSchema,
  SERVER_TOO_OLD: ServerTooOldSchema,
  SERVER_UNAVAILABLE: ServerUnavailableSchema,
  SERVER_UNTRUSTED: ServerUntrustedSchema,
  SESSION_BUSY: SessionBusySchema,
  SESSION_ENDED: SessionEndedSchema,
  SESSION_INTERRUPTED: SessionInterruptedSchema,
  SESSION_NOT_FOUND: SessionNotFoundSchema,
  SETTINGS_INVALID: SettingsInvalidSchema,
  SETTINGS_WRITE_FAILED: SettingsWriteFailedSchema,
  SHM_REFUSED: ShmRefusedSchema,
  SLIDE_BLOCKED: SlideBlockedSchema,
  SLOT_UNKNOWN: SlotUnknownSchema,
  SOCKET_PATH_TOO_LONG: SocketPathTooLongSchema,
  SOURCE_OUT_OF_RANGE: SourceOutOfRangeSchema,
  SRT_EMPTY_CUE: SrtEmptyCueSchema,
  SRT_INVALID: SrtInvalidSchema,
  SRT_OVERLAP_TRIMMED: SrtOverlapTrimmedSchema,
  SRT_SHORT_CUE: SrtShortCueSchema,
  STAGE_HELD: StageHeldSchema,
  STYLE_IN_USE: StyleInUseSchema,
  SVG_INVALID: SvgInvalidSchema,
  SVG_UNCHECKED: SvgUncheckedSchema,
  SVG_UNSAFE: SvgUnsafeSchema,
  TEMPLATE_INVALID: TemplateInvalidSchema,
  TEMPLATE_UNCHECKED: TemplateUncheckedSchema,
  THIRD_PARTY_CODE_NOT_ACCEPTED: ThirdPartyCodeNotAcceptedSchema,
  TICKET_LIMIT: TicketLimitSchema,
  TIMELINE_NESTED: TimelineNestedSchema,
  TIMELINE_NOT_EMPTY: TimelineNotEmptySchema,
  TIME_OVERFLOW: TimeOverflowSchema,
  TLS_FILES_INVALID: TlsFilesInvalidSchema,
  TOKEN_RATE_LIMITED: TokenRateLimitedSchema,
  TOOL_NAME_COLLISION: ToolNameCollisionSchema,
  TOOL_TIMEOUT: ToolTimeoutSchema,
  TOO_MANY_PLANS: TooManyPlansSchema,
  TOO_MANY_SUGGESTIONS: TooManySuggestionsSchema,
  TOO_MANY_WATCHES: TooManyWatchesSchema,
  TRACK_KIND_MISMATCH: TrackKindMismatchSchema,
  TRACK_LOCKED: TrackLockedSchema,
  TRACK_NOT_EMPTY: TrackNotEmptySchema,
  TRANSIENT_TOO_LARGE: TransientTooLargeSchema,
  TRANSITION_EXISTS: TransitionExistsSchema,
  TRANSITION_INVALID: TransitionInvalidSchema,
  TRANSITION_NO_HANDLES: TransitionNoHandlesSchema,
  TUF_DELEGATION: TufDelegationSchema,
  TUF_EXPIRED: TufExpiredSchema,
  TUF_ROLLBACK: TufRollbackSchema,
  TUF_SIGNATURE: TufSignatureSchema,
  TUF_TARGET_MISMATCH: TufTargetMismatchSchema,
  TUF_THRESHOLD: TufThresholdSchema,
  TX_SET_ASIDE: TxSetAsideSchema,
  TX_TOO_LARGE: TxTooLargeSchema,
  UI_ACTION_REF_INVALID: UiActionRefInvalidSchema,
  UI_AGENT_PARITY: UiAgentParitySchema,
  UI_CONFIRMATION_INVALID: UiConfirmationInvalidSchema,
  UI_CONFIRMATION_REQUIRED: UiConfirmationRequiredSchema,
  UI_INPUT_INVALID: UiInputInvalidSchema,
  UI_LABEL_MISSING: UiLabelMissingSchema,
  UI_RATE_LIMITED: UiRateLimitedSchema,
  UI_SPACE_UNKNOWN: UiSpaceUnknownSchema,
  UI_STATE_INVALID: UiStateInvalidSchema,
  UI_SURFACE_UNKNOWN: UiSurfaceUnknownSchema,
  UI_TOOL_GESTURE_UNSUPPORTED: UiToolGestureUnsupportedSchema,
  UNAUTHENTICATED: UnauthenticatedSchema,
  UNBOUND_PLACEHOLDER: UnboundPlaceholderSchema,
  UNKNOWN_MESSAGE: UnknownMessageSchema,
  UNSUPPORTED_CONTAINER: UnsupportedContainerSchema,
  UNSUPPORTED_PIXEL_FORMAT: UnsupportedPixelFormatSchema,
  UNSUPPORTED_TRANSFORM: UnsupportedTransformSchema,
  VERIFY_FAILED: VerifyFailedSchema,
  WAIT_TIMEOUT: WaitTimeoutSchema,
  WATCH_LAGGING: WatchLaggingSchema,
  WORD_RANGE_INVALID: WordRangeInvalidSchema,
  WORKER_CRASHED: WorkerCrashedSchema,
  WORKER_HUNG: WorkerHungSchema,
  WORKER_OOM: WorkerOomSchema,
  WORKER_PROTOCOL_MISMATCH: WorkerProtocolMismatchSchema,
  WORKER_UNAVAILABLE: WorkerUnavailableSchema,
  WORKFLOW_CHANGED: WorkflowChangedSchema,
  WORKFLOW_NOT_ENABLED: WorkflowNotEnabledSchema,
  WORKFLOW_STEP_FAILED: WorkflowStepFailedSchema,
  WORKFLOW_UNKNOWN: WorkflowUnknownSchema,
  WORKSPACE_FULL: WorkspaceFullSchema,
} as const;
