/* eslint-disable */
/**
 * Generated from fin-errors' rows (crates/fin-errors/src/codes/) by
 * packages/core-types/scripts/generate-errors.mjs. Do not edit by hand: change the rows and run
 * `pnpm --filter @finisher/core-types generate:errors`.
 */

import { Schema, SchemaTransformation } from "effect";

export { ERROR_CLASS, type ErrorClass, type ErrorCode } from "./error-class.ts";

/**
 * An entry of `CAPTIONS_UNMEASURED`'s `items`: a caption item's id (the preflight, a skip) or,
 * in a render frame's refusal, a refusing skip.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ExportCaptionItem".
 */
export type ExportCaptionItem = string | ExportSkipRow;
/**
 * One of `FONT_UNPINNED.items`: a caption id (the status warning) or a refusing skip (an
 * export's render failure).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontUnpinnedItem".
 */
export type FontUnpinnedItem = string | SkipOfFrame;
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
 * Why `SANDBOX_NETWORK_UNFILTERED` was raised.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NetworkUnfilteredReason".
 */
export type NetworkUnfilteredReason = "filterMissing" | "statusUnreadable";
/**
 * What [`PendingFull`] counts.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PendingFullWhat".
 */
export type PendingFullWhat = "transactions" | "bytes" | "records";

/**
 * Each code's details, by code (an untyped code's are any object).
 */
export interface ErrorDetails {
  ACCOUNT_CONFIRM_STALE: {
    [k: string]: unknown;
  };
  AGENT_ARGS: {
    [k: string]: unknown;
  };
  ALREADY_EXISTS: AlreadyExists;
  ALREADY_LINKED: {
    [k: string]: unknown;
  };
  ANALYSIS_FAILED: AnalysisFailed;
  ANALYSIS_LANGUAGE_UNSUPPORTED: AnalysisLanguageUnsupported;
  ANALYZER_NOT_FOUND: AnalyzerNotFound;
  APPLY_INVALID: {
    [k: string]: unknown;
  };
  APPROVAL_DENIED: {
    [k: string]: unknown;
  };
  APPROVAL_EXPIRED: {
    [k: string]: unknown;
  };
  APPROVAL_LIMIT: {
    [k: string]: unknown;
  };
  APPROVAL_NOT_FOUND: {
    [k: string]: unknown;
  };
  APPROVAL_PENDING: {
    [k: string]: unknown;
  };
  APPROVAL_REQUIRED: ApprovalRequired;
  ARTIFACT_NOT_FOUND: ArtifactNotFound;
  ARTIFACT_STALE: ArtifactStale;
  ASSET_CHANGED: AssetChanged;
  ASSET_HASH_MISSING: AssetHashMissing;
  ASSET_IN_USE: AssetInUse;
  ASSET_NOT_FOUND: AssetNotFound;
  ASSET_ROOT_UNMAPPED: AssetRootUnmapped;
  ASSET_TOO_LARGE: {
    [k: string]: unknown;
  };
  ASSET_TYPE_UNSUPPORTED: {
    [k: string]: unknown;
  };
  ASSET_UNREADABLE: AssetUnreadable;
  ASSET_UPDATE_INVALID: AssetUpdateInvalid;
  AUDIO_EFFECT_UNAVAILABLE: AudioEffectUnavailable;
  AUDIO_NON_FINITE: AudioNonFinite;
  AUDIO_STRETCH_EXTREME: AudioStretchExtreme;
  AUTO_MERGE_UNAVAILABLE: {
    [k: string]: unknown;
  };
  BASE_REV_AHEAD: {
    [k: string]: unknown;
  };
  BINDINGS_MISMATCH: {
    [k: string]: unknown;
  };
  BIN_CYCLE: {
    [k: string]: unknown;
  };
  BIN_NOT_EMPTY: {
    [k: string]: unknown;
  };
  BRANCH_AMBIGUOUS: {
    [k: string]: unknown;
  };
  BRANCH_ARCHIVED: {
    [k: string]: unknown;
  };
  BRANCH_IN_USE: {
    [k: string]: unknown;
  };
  BRANCH_NOT_ALLOWED: BranchNotAllowed;
  BRANCH_NOT_FOUND: {
    [k: string]: unknown;
  };
  BRANCH_PROTECTED: BranchProtected;
  BRANCH_RECORDS_IGNORED: {
    [k: string]: unknown;
  };
  BUDGET_EXCEEDED: {
    [k: string]: unknown;
  };
  CACHE_IO: CacheIo;
  CALL_LIMIT: CallLimit;
  CALL_TOO_LARGE: CallTooLarge;
  CANCELLED: Cancelled;
  CAPTIONS_UNMEASURED: CaptionsUnmeasured;
  CAPTION_OVERFLOW: {
    [k: string]: unknown;
  };
  CAPTION_TOO_LONG: {
    [k: string]: unknown;
  };
  CATALOGUE_INVALID: {
    [k: string]: unknown;
  };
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
  CLIP_EMPTY: {
    [k: string]: unknown;
  };
  CLIP_NEGATIVE: {
    [k: string]: unknown;
  };
  CLIP_OVERLAP: {
    [k: string]: unknown;
  };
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
  CONFIRMATION_REQUIRED: {
    [k: string]: unknown;
  };
  CONFLICT: {
    [k: string]: unknown;
  };
  CONSENT_UI_ONLY: ConsentUiOnly;
  CONSOLE_NEEDS_TTY: {
    [k: string]: unknown;
  };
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
  DB_CORRUPT: {
    [k: string]: unknown;
  };
  DB_ERROR: {
    [k: string]: unknown;
  };
  DB_IN_USE: {
    [k: string]: unknown;
  };
  DB_REBUILT: {
    [k: string]: unknown;
  };
  DB_TOO_NEW: {
    [k: string]: unknown;
  };
  DECODER_HUNG: DecoderHung;
  DECODE_FAILED: DecodeFailed;
  DEFECT: {
    [k: string]: unknown;
  };
  DEPTH_EXCEEDED: {
    [k: string]: unknown;
  };
  DEVICE_LIMIT: DeviceLimit;
  DEVICE_REVOKED: {
    [k: string]: unknown;
  };
  DEVICE_TAG_COLLISION: DeviceTagCollision;
  DIR_EMPTY_SUSPECT: DirEmptySuspect;
  DPOP_INVALID: DpopInvalid;
  DPOP_NONCE: DpopNonce;
  DUPLICATE_ID: {
    [k: string]: unknown;
  };
  DUPLICATE_PLACEHOLDER: {
    [k: string]: unknown;
  };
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
  FILE_CLOUD_ONLY: {
    [k: string]: unknown;
  };
  FILE_NOT_FOUND: FileNotFound;
  FILE_NOT_LISTED: {
    [k: string]: unknown;
  };
  FILE_TOO_LARGE: {
    [k: string]: unknown;
  };
  FONTS_DAMAGED: FontsDamaged;
  FONT_CATALOG_INVALID: {
    [k: string]: unknown;
  };
  FONT_FETCH_FAILED: FontFetchFailed;
  FONT_INVALID: {
    [k: string]: unknown;
  };
  FONT_IN_USE: {
    [k: string]: unknown;
  };
  FONT_MISSING: FontMissing;
  FONT_NOT_IN_CATALOG: {
    [k: string]: unknown;
  };
  FONT_PINNED: {
    [k: string]: unknown;
  };
  FONT_UNPINNED: FontUnpinned;
  FOREIGN_FILES: {
    [k: string]: unknown;
  };
  FORMAT_TEMPLATE_INVALID: FormatTemplateInvalid;
  FRAME_TOO_LARGE: FrameTooLarge;
  GENESIS_MISMATCH: {
    [k: string]: unknown;
  };
  GPU_DEVICE_LOST: GpuDeviceLost;
  GPU_OUT_OF_MEMORY: GpuOutOfMemory;
  GPU_UNAVAILABLE: GpuUnavailable;
  GUIDE_TOPIC_UNKNOWN: {
    [k: string]: unknown;
  };
  HARNESS_UNKNOWN: {
    [k: string]: unknown;
  };
  HELPER_FAILED: HelperFailed;
  HISTORY_REWOUND: {
    [k: string]: unknown;
  };
  HOOK_BLOCKED: {
    [k: string]: unknown;
  };
  HOOK_TIMEOUT: {
    [k: string]: unknown;
  };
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
  INSERT_INSIDE_CLIP: {
    [k: string]: unknown;
  };
  INTERNAL: {
    [k: string]: unknown;
  };
  INVALID_ARGS: InvalidArgs;
  INVALID_ARGUMENT: {
    [k: string]: unknown;
  };
  INVALID_FORMAT: {
    [k: string]: unknown;
  };
  INVALID_ID: {
    [k: string]: unknown;
  };
  INVALID_NAME: {
    [k: string]: unknown;
  };
  INVALID_OP: {
    [k: string]: unknown;
  };
  INVALID_PATCH: {
    [k: string]: unknown;
  };
  INVALID_PATH: {
    [k: string]: unknown;
  };
  INVALID_RANGE: {
    [k: string]: unknown;
  };
  INVALID_REQUEST: {
    [k: string]: unknown;
  };
  INVALID_SID: {
    [k: string]: unknown;
  };
  INVALID_TIME: {
    [k: string]: unknown;
  };
  INVALID_TX: {
    [k: string]: unknown;
  };
  IO_ERROR: {
    [k: string]: unknown;
  };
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
  KEYFRAME_EXISTS: {
    [k: string]: unknown;
  };
  KEY_FILE_INVALID: KeyFileInvalid;
  LAYER_UNAVAILABLE: LayerUnavailable;
  LEASE_CHECK: {
    [k: string]: unknown;
  };
  LEASE_LOST: {
    [k: string]: unknown;
  };
  LEASE_TAKEOVER_REFUSED: {
    [k: string]: unknown;
  };
  LIBRARY_BATCH_INVALID: LibraryBatchInvalid;
  LIBRARY_BATCH_REFUSED: {
    [k: string]: unknown;
  };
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
  LINK_LEGS_OVERLAP: {
    [k: string]: unknown;
  };
  LISTEN_NEEDS_TLS: ListenNeedsTls;
  LOCAL_ENDPOINT_UNENCRYPTED: {
    [k: string]: unknown;
  };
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
  MODEL_CONTEXT_EXCEEDED: {
    [k: string]: unknown;
  };
  MODEL_DOWNLOAD_FAILED: ModelDownloadFailed;
  MODEL_HASH_MISMATCH: ModelHashMismatch;
  MODEL_IN_USE: ModelInUse;
  MODEL_LICENCE_REFUSED: ModelLicenceRefused;
  MODEL_MISSING: ModelMissing;
  MODEL_UNKNOWN: {
    [k: string]: unknown;
  };
  MODE_FORBIDS: {
    [k: string]: unknown;
  };
  MODE_INVALID: {
    [k: string]: unknown;
  };
  MOUNT_CACHE_UNSAFE: MountCacheUnsafe;
  MOVE_INTO_ITSELF: {
    [k: string]: unknown;
  };
  NAMESPACE_UNCLAIMED: {
    [k: string]: unknown;
  };
  NAME_COLLISION: NameCollision;
  NAME_TAKEN: {
    [k: string]: unknown;
  };
  NEIGHBOURS_GONE: {
    [k: string]: unknown;
  };
  NESTED_CYCLE: {
    [k: string]: unknown;
  };
  NESTED_TOO_LARGE: {
    [k: string]: unknown;
  };
  NEWER_FORMAT: {
    [k: string]: unknown;
  };
  NOTHING_TO_REDO: {
    [k: string]: unknown;
  };
  NOTHING_TO_UNDO: {
    [k: string]: unknown;
  };
  NOT_ADJACENT: {
    [k: string]: unknown;
  };
  NOT_A_PROJECT_DB: {
    [k: string]: unknown;
  };
  NOT_FOUND: {
    [k: string]: unknown;
  };
  ORIGINALS_MISSING: OriginalsMissing;
  ORIGIN_REFUSED: {
    [k: string]: unknown;
  };
  OVERWRITE_SPLITS_ITEM: {
    [k: string]: unknown;
  };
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
  PARAM_ANIMATED: {
    [k: string]: unknown;
  };
  PARAM_NOT_ANIMATABLE: {
    [k: string]: unknown;
  };
  PARAM_TYPE: {
    [k: string]: unknown;
  };
  PARAM_UNKNOWN: {
    [k: string]: unknown;
  };
  PATH_AMBIGUOUS: PathAmbiguous;
  PATH_NOT_ALLOWED: PathNotAllowed;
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
  PLUGINS_UNCONFINED: {
    [k: string]: unknown;
  };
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
  PRICING_UNKNOWN: {
    [k: string]: unknown;
  };
  PRIVATE_FILE_UNSAFE: PrivateFileUnsafe;
  PROJECT_COPY: {
    [k: string]: unknown;
  };
  PROJECT_DB_MISMATCH: {
    [k: string]: unknown;
  };
  PROJECT_DB_MISSING: {
    [k: string]: unknown;
  };
  PROJECT_DIR_UNWRITABLE: {
    [k: string]: unknown;
  };
  PROJECT_EXISTS: {
    [k: string]: unknown;
  };
  PROJECT_FILE_CONFLICT: {
    [k: string]: unknown;
  };
  PROJECT_HOOKS_UNTRUSTED: {
    [k: string]: unknown;
  };
  PROJECT_INVALID: {
    [k: string]: unknown;
  };
  PROJECT_NOT_FOUND: {
    [k: string]: unknown;
  };
  PROJECT_ORIGINAL_UNREACHABLE: {
    [k: string]: unknown;
  };
  PROJECT_READ_ONLY: {
    [k: string]: unknown;
  };
  PROTOCOL_ERROR: {
    [k: string]: unknown;
  };
  PROTOCOL_MISMATCH: ProtocolMismatch;
  PROVIDER_ACCOUNT_CHANGED: {
    [k: string]: unknown;
  };
  PROVIDER_AUTH: {
    [k: string]: unknown;
  };
  PROVIDER_EXITED: {
    [k: string]: unknown;
  };
  PROVIDER_OVERLOADED: {
    [k: string]: unknown;
  };
  PROVIDER_PROTOCOL: {
    [k: string]: unknown;
  };
  PROVIDER_RATE_LIMITED: {
    [k: string]: unknown;
  };
  PROVIDER_UNAVAILABLE: {
    [k: string]: unknown;
  };
  PROVIDER_VERSION: {
    [k: string]: unknown;
  };
  PROXY_UNAVAILABLE: ProxyUnavailable;
  QUARANTINE: {
    [k: string]: unknown;
  };
  REBUILD_CANCELLED: {
    [k: string]: unknown;
  };
  REBUILD_DEFERRED: {
    [k: string]: unknown;
  };
  REBUILD_WOULD_LOSE: {
    [k: string]: unknown;
  };
  RECORD_TOO_LARGE: {
    [k: string]: unknown;
  };
  REGISTRY_AMBIGUOUS: RegistryAmbiguous;
  REGISTRY_EXISTS: RegistryExists;
  REGISTRY_INVALID: RegistryInvalid;
  REGISTRY_NOT_FOUND: RegistryNotFound;
  REGISTRY_STALE: RegistryStale;
  REGISTRY_UNREACHABLE: RegistryUnreachable;
  REGISTRY_UNTRUSTED: RegistryUntrusted;
  REPLAY_FAILED: {
    [k: string]: unknown;
  };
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
  ROLE_INVALID: {
    [k: string]: unknown;
  };
  ROLE_UNKNOWN: {
    [k: string]: unknown;
  };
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
  RULE_DENIED: {
    [k: string]: unknown;
  };
  SALVAGE_INCOMPLETE: {
    [k: string]: unknown;
  };
  SANDBOX_DISABLED: {
    [k: string]: unknown;
  };
  SANDBOX_ENV: SandboxEnv;
  SANDBOX_NETWORK_UNFILTERED: SandboxNetworkUnfiltered;
  SANDBOX_SOCKETS_EXPOSED: {
    [k: string]: unknown;
  };
  SANDBOX_UNAVAILABLE: {
    [k: string]: unknown;
  };
  SAVED_PROMPT_UNKNOWN: {
    [k: string]: unknown;
  };
  SCHEMA_VERSION: {
    [k: string]: unknown;
  };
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
  SECRET_STORE_UNAVAILABLE: {
    [k: string]: unknown;
  };
  SECRET_STORE_UNSAFE: SecretStoreUnsafe;
  SEED_DIFFERS: {
    [k: string]: unknown;
  };
  SEED_PARTIAL: {
    [k: string]: unknown;
  };
  SEED_UNCOMPARED: {
    [k: string]: unknown;
  };
  SEGMENTS_MISSING: {
    [k: string]: unknown;
  };
  SEGMENT_COLLISION: {
    [k: string]: unknown;
  };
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
  SESSION_BUSY: {
    [k: string]: unknown;
  };
  SESSION_ENDED: {
    [k: string]: unknown;
  };
  SESSION_INTERRUPTED: {
    [k: string]: unknown;
  };
  SESSION_NOT_FOUND: {
    [k: string]: unknown;
  };
  SETTINGS_INVALID: SettingsInvalid;
  SETTINGS_WRITE_FAILED: SettingsWriteFailed;
  SHM_REFUSED: ShmRefused;
  SLIDE_BLOCKED: {
    [k: string]: unknown;
  };
  SLOT_UNKNOWN: {
    [k: string]: unknown;
  };
  SOCKET_PATH_TOO_LONG: SocketPathTooLong;
  SOURCE_OUT_OF_RANGE: SourceOutOfRange;
  SPLIT_BRAIN_SUSPECTED: {
    [k: string]: unknown;
  };
  SRT_EMPTY_CUE: {
    [k: string]: unknown;
  };
  SRT_INVALID: {
    [k: string]: unknown;
  };
  SRT_OVERLAP_TRIMMED: {
    [k: string]: unknown;
  };
  SRT_SHORT_CUE: {
    [k: string]: unknown;
  };
  STORAGE_OVERRIDE: {
    [k: string]: unknown;
  };
  STYLE_IN_USE: {
    [k: string]: unknown;
  };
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
  TIMELINE_NESTED: {
    [k: string]: unknown;
  };
  TIMELINE_NOT_EMPTY: {
    [k: string]: unknown;
  };
  TIME_OVERFLOW: {
    [k: string]: unknown;
  };
  TLS_FILES_INVALID: TlsFilesInvalid;
  TLS_PIN_MISMATCH: {
    [k: string]: unknown;
  };
  TOKEN_EXPIRED: {
    [k: string]: unknown;
  };
  TOKEN_RATE_LIMITED: TokenRateLimited;
  TOOL_NAME_COLLISION: {
    [k: string]: unknown;
  };
  TOOL_TIMEOUT: {
    [k: string]: unknown;
  };
  TOO_MANY_PLANS: TooManyPlans;
  TOO_MANY_SUGGESTIONS: TooManySuggestions;
  TOO_MANY_WATCHES: TooManyWatches;
  TRACK_KIND_MISMATCH: {
    [k: string]: unknown;
  };
  TRACK_LOCKED: {
    [k: string]: unknown;
  };
  TRACK_NOT_EMPTY: {
    [k: string]: unknown;
  };
  TRANSITION_EXISTS: {
    [k: string]: unknown;
  };
  TRANSITION_INVALID: {
    [k: string]: unknown;
  };
  TRANSITION_NO_HANDLES: {
    [k: string]: unknown;
  };
  TUF_DELEGATION: TufDelegation;
  TUF_EXPIRED: TufExpired;
  TUF_ROLLBACK: TufRollback;
  TUF_SIGNATURE: TufSignature;
  TUF_TARGET_MISMATCH: TufTargetMismatch;
  TUF_THRESHOLD: TufThreshold;
  TX_SET_ASIDE: {
    [k: string]: unknown;
  };
  TX_TOO_LARGE: {
    [k: string]: unknown;
  };
  UNAUTHENTICATED: Unauthenticated;
  UNBOUND_PLACEHOLDER: {
    [k: string]: unknown;
  };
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
  VERIFY_FAILED: {
    [k: string]: unknown;
  };
  WAIT_TIMEOUT: {
    [k: string]: unknown;
  };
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
  WORKSPACE_FULL: {
    [k: string]: unknown;
  };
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
 * `ANALYSIS_FAILED` (pl §13): an analysis `stage` failed (`vad`, `asr`, `align`, `boundary`,
 * `assemble`), with the broken `rule` and its JSON pointer `at`, or a boundary `model` and its
 * `reason`. `stage: read`: a cached `artifact` the host will not serve: it fails the
 * transcript's validation (`rule`, `at`; adopted artifacts are not validated at open), or its
 * bytes are not its recorded hash (`rule: contentBlake3`). Analyze again.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalysisFailed".
 */
export interface AnalysisFailed {
  artifact?: string | null;
  at?: string | null;
  model?: string | null;
  reason?: string | null;
  rule?: string | null;
  stage: string;
}
/**
 * `ANALYSIS_LANGUAGE_UNSUPPORTED` (pl §13): the analysis takes no `language`; `supported`
 * lists the tags it takes.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalysisLanguageUnsupported".
 */
export interface AnalysisLanguageUnsupported {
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
 * analysis kind's next attempt may find it).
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
   * `feedMissing`: the input is in reach but its PCM feed is not cached.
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
 * One changed asset of an export's preflight (`ASSET_CHANGED.assets`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ChangedAsset".
 */
export interface ChangedAsset {
  asset: string;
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
 * licence (`spdx`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "CopyleftNotAccepted".
 */
export interface CopyleftNotAccepted {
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
 * `direction`, `during`, `channels` and `rate`. Some sites send no details. An export's
 * refusal, and an export's audio mix (`asset`), add the module's frame keys.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "DecodeFailed".
 */
export interface DecodeFailed {
  asked?: number | null;
  asset?: string | null;
  at?: string | null;
  backend?: string | null;
  buffer?: string | null;
  bufferBytes?: number | null;
  bytes?: number | null;
  call?: string | null;
  channels?: number | null;
  codec?: string | null;
  count?: number | null;
  detail?: string | null;
  direction?: string | null;
  during?: string | null;
  error?: number | null;
  fix?: string | null;
  /**
   * A fourcc.
   */
  format?: string | null;
  frame?: number | null;
  got?: number | null;
  height?: number | null;
  hr?: string | null;
  hresult?: number | null;
  items?: SkipOfFrame[] | null;
  job?: string | null;
  maxPixels?: number | null;
  message?: string | null;
  name?: string | null;
  packet?: number | null;
  pitch?: number | null;
  pixels?: number | null;
  rate?: number | null;
  reason?: string | null;
  rows?: number | null;
  size?: number | null;
  slot?: number | null;
  status?: number | null;
  surface?: number | null;
  width?: number | null;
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
 * or `reason: framesWithheld` with the agent's `session` or the unverified peer's `cause`.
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
 * `FILE_CHANGED`: the file is not the content asked for: the fingerprint `expected` and the `actual` one (the probe worker's `path`), or a binding's `reason: changed`; none from the opener.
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
  path?: string | null;
  reason?: string | null;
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
 * `FONTS_DAMAGED`: the error that made the cache or catalog unusable, whole.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontsDamaged".
 */
export interface FontsDamaged {
  error: unknown;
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
 * `noAdapter` / `noSoftwareAdapter` (with the `FIN_GPU` `choice`), `unknownChoice`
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
 * `LIBRARY_OFFLINE`: the library (`id`, or a file's `library`) and its offline `reason` (`null` when it has none).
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
 * `LISTEN_NEEDS_TLS`: the listener asked for (`nonLoopback`).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ListenNeedsTls".
 */
export interface ListenNeedsTls {
  listen: string;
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
 * `captionRaster`, `surfaces`, `gpuMemory`, `gpuTexture` (with `max`), `groupMemory`, `matteBytes`, `maxSeconds`, `rate`,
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
 * `MODEL_DOWNLOAD_FAILED` (8C Decision 10): `model`'s download failed; `reason` is
 * `fin-fetch`'s (`http404`, `network`, `privateAddress`, `origin`, `redirect`, `badRange`,
 * `tooLarge`, `proxy`, `proxyAuth`, `proxyConfig`, …) or `io` (the model's directory).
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
 * while `analysis.models.autoFetch` is off, or a placed model whose directory is gone.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ModelMissing".
 */
export interface ModelMissing {
  models: string[];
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
 * `NAME_COLLISION`: (a `library.status` warning) how many names fold into another's key.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "NameCollision".
 */
export interface NameCollision {
  count: number;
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
 * `workspaceLink`, `noFreeName` with the names `tried`, `stream`, `trailingDot` …; the ACL
 * broker's `aclProtected` with `why`).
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
 * `PENDING_FULL` (arch D50, #321): the client's core refused a proposal because its queue of
 * pending transactions would pass a bound (`fin-wasm` `core::pending`: 64 transactions, 1 MiB
 * of op JSON). It drains as the server answers: propose again then. Also why a queued tx is
 * dropped behind a sent one held past 4,096 records (#586).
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
   * since the frame of a held queue.
   */
  what: "transactions" | "bytes" | "records";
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
 * `PLUGIN_CRASH_LOOP` (sp8b Tasks 4, 5): `plugin` crashed three times in ten minutes and is
 * stopped until its owner enables it.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginCrashLoop".
 */
export interface PluginCrashLoop {
  plugin: string;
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
 * pointer `path` for `reason`; the rest name what the rule is about. Every key is optional: the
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
  license?: string | null;
  max?: number | null;
  model?: string | null;
  /**
   * A template, alias or command name.
   */
  name?: string | null;
  /**
   * `hostApiTooLow`: the host API the features need and the lowest one the range admits.
   */
  needs?: string | null;
  /**
   * The pointer of the name an alias collides with.
   */
  owner?: string | null;
  /**
   * A JSON pointer into the manifest (`""`: the manifest itself).
   */
  path?: string | null;
  plugin?: string | null;
  problem?: string | null;
  problems?: ManifestProblem[] | null;
  reason?: string | null;
  /**
   * A font catalog that does not merge: the catalog's rule and the entry it is about.
   */
  rule?: string | null;
  sha256?: string | null;
  /**
   * `versionMismatch`: the version asked for; the host's refusal: the plugin's version.
   */
  version?: string | null;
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
  available?: string[] | null;
  id?: string | null;
  installed?: string | null;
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
  exec?: string | null;
  id?: string | null;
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
 * `job`.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "ShmRefused".
 */
export interface ShmRefused {
  asset?: string | null;
  cap?: number | null;
  cause?: string | null;
  file: string;
  fix?: string | null;
  job?: string | null;
  producer?: string | null;
  reason: string;
  size?: number | null;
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

export const AlreadyExistsSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.String,
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
});
export const alreadyExistsMatches: Same<typeof AlreadyExistsSchema.Type, AlreadyExists> = true;
export const AnalysisFailedSchema = Schema.Struct({
  artifact: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  model: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stage: Schema.String,
});
export const analysisFailedMatches: Same<typeof AnalysisFailedSchema.Type, AnalysisFailed> = true;
export const AnalysisLanguageUnsupportedSchema = Schema.Struct({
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
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  wordRange: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  words: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const artifactStaleMatches: Same<typeof ArtifactStaleSchema.Type, ArtifactStale> = true;
export const ChangedAssetSchema = Schema.Struct({
  asset: Schema.String,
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
  clips: Schema.mutable(Schema.Array(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.String,
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  items: Schema.mutable(Schema.Array(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pins: Schema.mutable(Schema.Array(Schema.String)),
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
export const AssetUnreadableSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  cause: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  index: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const assetUnreadableMatches: Same<typeof AssetUnreadableSchema.Type, AssetUnreadable> = true;
export const AssetUpdateInvalidSchema = Schema.Struct({
  asset: Schema.String,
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
export const BranchNotAllowedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const branchNotAllowedMatches: Same<typeof BranchNotAllowedSchema.Type, BranchNotAllowed> = true;
export const BranchProtectedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  branch: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tag: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const branchProtectedMatches: Same<typeof BranchProtectedSchema.Type, BranchProtected> = true;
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
export const CheckpointTooLargeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const checkpointTooLargeMatches: Same<typeof CheckpointTooLargeSchema.Type, CheckpointTooLarge> = true;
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
export const ConsentUiOnlySchema = Schema.Struct({
  principal: Schema.String,
  purpose: Schema.String,
  tag: Schema.String,
  value: Schema.String,
  where: Schema.String,
});
export const consentUiOnlyMatches: Same<typeof ConsentUiOnlySchema.Type, ConsentUiOnly> = true;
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
export const DecodeFailedSchema = Schema.Struct({
  asked: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  backend: Schema.optionalKey(Schema.NullOr(Schema.String)),
  buffer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bufferBytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  call: Schema.optionalKey(Schema.NullOr(Schema.String)),
  channels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  codec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  detail: Schema.optionalKey(Schema.NullOr(Schema.String)),
  direction: Schema.optionalKey(Schema.NullOr(Schema.String)),
  during: Schema.optionalKey(Schema.NullOr(Schema.String)),
  error: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  format: Schema.optionalKey(Schema.NullOr(Schema.String)),
  frame: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  got: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  height: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  hr: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hresult: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  items: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(SkipOfFrameSchema)))),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  maxPixels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  message: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  packet: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pitch: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  pixels: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  rate: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rows: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  slot: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  status: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  surface: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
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
export const FileChangedSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const fileChangedMatches: Same<typeof FileChangedSchema.Type, FileChanged> = true;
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
export const FontMissingSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.String,
  reason: Schema.String,
  sha256: Schema.String,
});
export const fontMissingMatches: Same<typeof FontMissingSchema.Type, FontMissing> = true;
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
export const HelperFailedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  helper: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const helperFailedMatches: Same<typeof HelperFailedSchema.Type, HelperFailed> = true;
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
export const InvalidArgsSchema = Schema.Struct({
  collect: Schema.optionalKey(Schema.NullOr(Schema.String)),
  failed: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  stores: Schema.optionalKey(Schema.Unknown),
});
export const invalidArgsMatches: Same<typeof InvalidArgsSchema.Type, InvalidArgs> = true;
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
export const LibraryBatchInvalidSchema = Schema.Struct({
  at: Schema.optionalKey(Schema.NullOr(Schema.String)),
  bytes: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  reason: Schema.String,
  row: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const libraryBatchInvalidMatches: Same<typeof LibraryBatchInvalidSchema.Type, LibraryBatchInvalid> = true;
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
export const ListenNeedsTlsSchema = Schema.Struct({
  listen: Schema.String,
});
export const listenNeedsTlsMatches: Same<typeof ListenNeedsTlsSchema.Type, ListenNeedsTls> = true;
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
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.String,
  tracks: Schema.mutable(Schema.Array(Schema.String)),
});
export const maskCycleMatches: Same<typeof MaskCycleSchema.Type, MaskCycle> = true;
export const MaskSourceInUseSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mask: Schema.String,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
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
  models: Schema.mutable(Schema.Array(Schema.String)),
});
export const modelMissingMatches: Same<typeof ModelMissingSchema.Type, ModelMissing> = true;
export const MountCacheUnsafeSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  fsType: Schema.String,
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  options: Schema.mutable(Schema.Array(Schema.String)),
});
export const mountCacheUnsafeMatches: Same<typeof MountCacheUnsafeSchema.Type, MountCacheUnsafe> = true;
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
export const NetworkUnfilteredReasonSchema = Schema.Literals(["filterMissing", "statusUnreadable"]);
export const networkUnfilteredReasonMatches: Same<typeof NetworkUnfilteredReasonSchema.Type, NetworkUnfilteredReason> = true;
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
export const PendingFullWhatSchema = Schema.Literals(["transactions", "bytes", "records"]);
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
  plugin: Schema.String,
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
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  dir: Schema.optionalKey(Schema.NullOr(Schema.String)),
  entry: Schema.optionalKey(Schema.NullOr(Schema.String)),
  errors: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  event: Schema.optionalKey(Schema.NullOr(Schema.String)),
  feature: Schema.optionalKey(Schema.NullOr(Schema.String)),
  features: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  field: Schema.optionalKey(Schema.NullOr(Schema.String)),
  file: Schema.optionalKey(Schema.NullOr(Schema.String)),
  hook: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  license: Schema.optionalKey(Schema.NullOr(Schema.String)),
  max: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  model: Schema.optionalKey(Schema.NullOr(Schema.String)),
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  needs: Schema.optionalKey(Schema.NullOr(Schema.String)),
  owner: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  plugin: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(ManifestProblemSchema)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  rule: Schema.optionalKey(Schema.NullOr(Schema.String)),
  sha256: Schema.optionalKey(Schema.NullOr(Schema.String)),
  version: Schema.optionalKey(Schema.NullOr(Schema.String)),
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
export const PluginNotFoundSchema = Schema.Struct({
  available: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
  installed: Schema.optionalKey(Schema.NullOr(Schema.String)),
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
  exec: Schema.optionalKey(Schema.NullOr(Schema.String)),
  id: Schema.optionalKey(Schema.NullOr(Schema.String)),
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
export const PrivateFileUnsafeSchema = Schema.Struct({
  path: Schema.String,
  problems: Schema.mutable(Schema.Array(Schema.String)),
});
export const privateFileUnsafeMatches: Same<typeof PrivateFileUnsafeSchema.Type, PrivateFileUnsafe> = true;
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
export const ProxyUnavailableSchema = Schema.Struct({
  asset: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  tier: Schema.String,
});
export const proxyUnavailableMatches: Same<typeof ProxyUnavailableSchema.Type, ProxyUnavailable> = true;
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
  file: Schema.String,
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  job: Schema.optionalKey(Schema.NullOr(Schema.String)),
  producer: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  size: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const shmRefusedMatches: Same<typeof ShmRefusedSchema.Type, ShmRefused> = true;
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
export const UnauthenticatedSchema = Schema.Struct({
  acl: Schema.optionalKey(Schema.Unknown),
  endpoint: Schema.optionalKey(Schema.NullOr(Schema.String)),
  mode: Schema.optionalKey(Schema.NullOr(Schema.String)),
  path: Schema.optionalKey(Schema.NullOr(Schema.String)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const unauthenticatedMatches: Same<typeof UnauthenticatedSchema.Type, Unauthenticated> = true;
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

/** The Effect schema of each typed code's details, by code; an untyped code has none. */
export const ERROR_DETAILS_SCHEMA = {
  ALREADY_EXISTS: AlreadyExistsSchema,
  ANALYSIS_FAILED: AnalysisFailedSchema,
  ANALYSIS_LANGUAGE_UNSUPPORTED: AnalysisLanguageUnsupportedSchema,
  ANALYZER_NOT_FOUND: AnalyzerNotFoundSchema,
  APPROVAL_REQUIRED: ApprovalRequiredSchema,
  ARTIFACT_NOT_FOUND: ArtifactNotFoundSchema,
  ARTIFACT_STALE: ArtifactStaleSchema,
  ASSET_CHANGED: AssetChangedSchema,
  ASSET_HASH_MISSING: AssetHashMissingSchema,
  ASSET_IN_USE: AssetInUseSchema,
  ASSET_NOT_FOUND: AssetNotFoundSchema,
  ASSET_ROOT_UNMAPPED: AssetRootUnmappedSchema,
  ASSET_UNREADABLE: AssetUnreadableSchema,
  ASSET_UPDATE_INVALID: AssetUpdateInvalidSchema,
  AUDIO_EFFECT_UNAVAILABLE: AudioEffectUnavailableSchema,
  AUDIO_NON_FINITE: AudioNonFiniteSchema,
  AUDIO_STRETCH_EXTREME: AudioStretchExtremeSchema,
  BRANCH_NOT_ALLOWED: BranchNotAllowedSchema,
  BRANCH_PROTECTED: BranchProtectedSchema,
  CACHE_IO: CacheIoSchema,
  CALL_LIMIT: CallLimitSchema,
  CALL_TOO_LARGE: CallTooLargeSchema,
  CANCELLED: CancelledSchema,
  CAPTIONS_UNMEASURED: CaptionsUnmeasuredSchema,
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
  CLOCK_SUSPECT: ClockSuspectSchema,
  CODEC_UNAVAILABLE: CodecUnavailableSchema,
  COLOUR_PROFILE_UNSUPPORTED: ColourProfileUnsupportedSchema,
  COMMAND_RETIRED: CommandRetiredSchema,
  CONSENT_UI_ONLY: ConsentUiOnlySchema,
  CONTROL_DB_BUSY: ControlDbBusySchema,
  CONTROL_DB_TOO_NEW: ControlDbTooNewSchema,
  COPYLEFT_NOT_ACCEPTED: CopyleftNotAcceptedSchema,
  CREDENTIAL_EXPIRED: CredentialExpiredSchema,
  CREDENTIAL_LIMIT: CredentialLimitSchema,
  CREDENTIAL_REVOKED: CredentialRevokedSchema,
  CURSOR_INVALID: CursorInvalidSchema,
  DECODER_HUNG: DecoderHungSchema,
  DECODE_FAILED: DecodeFailedSchema,
  DEVICE_LIMIT: DeviceLimitSchema,
  DEVICE_TAG_COLLISION: DeviceTagCollisionSchema,
  DIR_EMPTY_SUSPECT: DirEmptySuspectSchema,
  DPOP_INVALID: DpopInvalidSchema,
  DPOP_NONCE: DpopNonceSchema,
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
  FILE_NOT_FOUND: FileNotFoundSchema,
  FONTS_DAMAGED: FontsDamagedSchema,
  FONT_FETCH_FAILED: FontFetchFailedSchema,
  FONT_MISSING: FontMissingSchema,
  FONT_UNPINNED: FontUnpinnedSchema,
  FORMAT_TEMPLATE_INVALID: FormatTemplateInvalidSchema,
  FRAME_TOO_LARGE: FrameTooLargeSchema,
  GPU_DEVICE_LOST: GpuDeviceLostSchema,
  GPU_OUT_OF_MEMORY: GpuOutOfMemorySchema,
  GPU_UNAVAILABLE: GpuUnavailableSchema,
  HELPER_FAILED: HelperFailedSchema,
  HOST_GONE: HostGoneSchema,
  HUMAN_ONLY: HumanOnlySchema,
  IDEM_KEY_REUSED: IdemKeyReusedSchema,
  IDENTITY_MISMATCH: IdentityMismatchSchema,
  INVALID_ARGS: InvalidArgsSchema,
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
  KEY_FILE_INVALID: KeyFileInvalidSchema,
  LAYER_UNAVAILABLE: LayerUnavailableSchema,
  LIBRARY_BATCH_INVALID: LibraryBatchInvalidSchema,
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
  LISTEN_NEEDS_TLS: ListenNeedsTlsSchema,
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
  MODEL_DOWNLOAD_FAILED: ModelDownloadFailedSchema,
  MODEL_HASH_MISMATCH: ModelHashMismatchSchema,
  MODEL_IN_USE: ModelInUseSchema,
  MODEL_LICENCE_REFUSED: ModelLicenceRefusedSchema,
  MODEL_MISSING: ModelMissingSchema,
  MOUNT_CACHE_UNSAFE: MountCacheUnsafeSchema,
  NAME_COLLISION: NameCollisionSchema,
  ORIGINALS_MISSING: OriginalsMissingSchema,
  PACKAGE_TOO_LARGE: PackageTooLargeSchema,
  PACKAGE_UNSAFE: PackageUnsafeSchema,
  PAIRING_RATE_LIMITED: PairingRateLimitedSchema,
  PATH_AMBIGUOUS: PathAmbiguousSchema,
  PATH_NOT_ALLOWED: PathNotAllowedSchema,
  PENDING_FULL: PendingFullSchema,
  PIPE_SQUATTED: PipeSquattedSchema,
  PIPE_UNSUPPORTED: PipeUnsupportedSchema,
  PLAN_EXPIRED: PlanExpiredSchema,
  PLAN_MISMATCH: PlanMismatchSchema,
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
  PRIVATE_FILE_UNSAFE: PrivateFileUnsafeSchema,
  PROTOCOL_MISMATCH: ProtocolMismatchSchema,
  PROXY_UNAVAILABLE: ProxyUnavailableSchema,
  REGISTRY_AMBIGUOUS: RegistryAmbiguousSchema,
  REGISTRY_EXISTS: RegistryExistsSchema,
  REGISTRY_INVALID: RegistryInvalidSchema,
  REGISTRY_NOT_FOUND: RegistryNotFoundSchema,
  REGISTRY_STALE: RegistryStaleSchema,
  REGISTRY_UNREACHABLE: RegistryUnreachableSchema,
  REGISTRY_UNTRUSTED: RegistryUntrustedSchema,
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
  ROLLBACK_INCOMPLETE: RollbackIncompleteSchema,
  ROOT_DROP_SUSPECT: RootDropSuspectSchema,
  ROOT_UNMOUNTED: RootUnmountedSchema,
  ROOT_VOLUME_CHANGED: RootVolumeChangedSchema,
  SANDBOX_ENV: SandboxEnvSchema,
  SANDBOX_NETWORK_UNFILTERED: SandboxNetworkUnfilteredSchema,
  SCOPE_DENIED: ScopeDeniedSchema,
  SEARCH_QUERY_INVALID: SearchQueryInvalidSchema,
  SECRETS_FILE_STORE: SecretsFileStoreSchema,
  SECRETS_KEYCHAIN_UNAVAILABLE: SecretsKeychainUnavailableSchema,
  SECRETS_KEY_INVALID: SecretsKeyInvalidSchema,
  SECRET_CORRUPT: SecretCorruptSchema,
  SECRET_INVALID: SecretInvalidSchema,
  SECRET_NOT_FOUND: SecretNotFoundSchema,
  SECRET_STORE_UNSAFE: SecretStoreUnsafeSchema,
  SERVER_DATA_NOT_LOCAL: ServerDataNotLocalSchema,
  SERVER_DATA_UNSAFE: ServerDataUnsafeSchema,
  SERVER_ID_SHARED: ServerIdSharedSchema,
  SERVER_RUNNING: ServerRunningSchema,
  SERVER_START_FAILED: ServerStartFailedSchema,
  SERVER_TIMEOUT: ServerTimeoutSchema,
  SERVER_TOO_OLD: ServerTooOldSchema,
  SERVER_UNAVAILABLE: ServerUnavailableSchema,
  SERVER_UNTRUSTED: ServerUntrustedSchema,
  SETTINGS_INVALID: SettingsInvalidSchema,
  SETTINGS_WRITE_FAILED: SettingsWriteFailedSchema,
  SHM_REFUSED: ShmRefusedSchema,
  SOCKET_PATH_TOO_LONG: SocketPathTooLongSchema,
  SOURCE_OUT_OF_RANGE: SourceOutOfRangeSchema,
  SVG_INVALID: SvgInvalidSchema,
  SVG_UNCHECKED: SvgUncheckedSchema,
  SVG_UNSAFE: SvgUnsafeSchema,
  TEMPLATE_INVALID: TemplateInvalidSchema,
  TEMPLATE_UNCHECKED: TemplateUncheckedSchema,
  THIRD_PARTY_CODE_NOT_ACCEPTED: ThirdPartyCodeNotAcceptedSchema,
  TICKET_LIMIT: TicketLimitSchema,
  TLS_FILES_INVALID: TlsFilesInvalidSchema,
  TOKEN_RATE_LIMITED: TokenRateLimitedSchema,
  TOO_MANY_PLANS: TooManyPlansSchema,
  TOO_MANY_SUGGESTIONS: TooManySuggestionsSchema,
  TOO_MANY_WATCHES: TooManyWatchesSchema,
  TUF_DELEGATION: TufDelegationSchema,
  TUF_EXPIRED: TufExpiredSchema,
  TUF_ROLLBACK: TufRollbackSchema,
  TUF_SIGNATURE: TufSignatureSchema,
  TUF_TARGET_MISMATCH: TufTargetMismatchSchema,
  TUF_THRESHOLD: TufThresholdSchema,
  UNAUTHENTICATED: UnauthenticatedSchema,
  UNKNOWN_MESSAGE: UnknownMessageSchema,
  UNSUPPORTED_CONTAINER: UnsupportedContainerSchema,
  UNSUPPORTED_PIXEL_FORMAT: UnsupportedPixelFormatSchema,
  UNSUPPORTED_TRANSFORM: UnsupportedTransformSchema,
  WATCH_LAGGING: WatchLaggingSchema,
  WORD_RANGE_INVALID: WordRangeInvalidSchema,
  WORKER_CRASHED: WorkerCrashedSchema,
  WORKER_HUNG: WorkerHungSchema,
  WORKER_OOM: WorkerOomSchema,
  WORKER_PROTOCOL_MISMATCH: WorkerProtocolMismatchSchema,
  WORKER_UNAVAILABLE: WorkerUnavailableSchema,
} as const;
