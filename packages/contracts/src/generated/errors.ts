/* eslint-disable */
/**
 * Generated from fin-errors' rows (crates/fin-errors/src/codes/) by
 * packages/core-types/scripts/generate-errors.mjs. Do not edit by hand: change the rows and run
 * `pnpm --filter @finisher/core-types generate:errors`.
 */

import { Schema, SchemaTransformation } from "effect";

export { ERROR_CLASS, type ErrorClass, type ErrorCode } from "./error-class.ts";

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
  ALREADY_EXISTS: {
    [k: string]: unknown;
  };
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
  APPROVAL_REQUIRED: {
    [k: string]: unknown;
  };
  ARTIFACT_NOT_FOUND: ArtifactNotFound;
  ARTIFACT_STALE: ArtifactStale;
  ASSET_CHANGED: {
    [k: string]: unknown;
  };
  ASSET_HASH_MISSING: AssetHashMissing;
  ASSET_IN_USE: {
    [k: string]: unknown;
  };
  ASSET_NOT_FOUND: {
    [k: string]: unknown;
  };
  ASSET_ROOT_UNMAPPED: AssetRootUnmapped;
  ASSET_TOO_LARGE: {
    [k: string]: unknown;
  };
  ASSET_TYPE_UNSUPPORTED: {
    [k: string]: unknown;
  };
  ASSET_UNREADABLE: {
    [k: string]: unknown;
  };
  ASSET_UPDATE_INVALID: {
    [k: string]: unknown;
  };
  AUDIO_EFFECT_UNAVAILABLE: {
    [k: string]: unknown;
  };
  AUDIO_NON_FINITE: {
    [k: string]: unknown;
  };
  AUDIO_STRETCH_EXTREME: {
    [k: string]: unknown;
  };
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
  BRANCH_NOT_ALLOWED: {
    [k: string]: unknown;
  };
  BRANCH_NOT_FOUND: {
    [k: string]: unknown;
  };
  BRANCH_PROTECTED: {
    [k: string]: unknown;
  };
  BRANCH_RECORDS_IGNORED: {
    [k: string]: unknown;
  };
  BUDGET_EXCEEDED: {
    [k: string]: unknown;
  };
  CACHE_IO: {
    [k: string]: unknown;
  };
  CALL_LIMIT: {
    [k: string]: unknown;
  };
  CALL_TOO_LARGE: {
    [k: string]: unknown;
  };
  CANCELLED: {
    [k: string]: unknown;
  };
  CAPTIONS_UNMEASURED: {
    [k: string]: unknown;
  };
  CAPTION_OVERFLOW: {
    [k: string]: unknown;
  };
  CAPTION_TOO_LONG: {
    [k: string]: unknown;
  };
  CATALOGUE_INVALID: {
    [k: string]: unknown;
  };
  CATALOG_ARGS_INVALID: {
    [k: string]: unknown;
  };
  CATALOG_ARG_NOT_CLONEABLE: {
    [k: string]: unknown;
  };
  CATALOG_EXTENSION_UNKNOWN: {
    [k: string]: unknown;
  };
  CATALOG_NOT_OPEN: {
    [k: string]: unknown;
  };
  CATALOG_OP_FAILED: {
    [k: string]: unknown;
  };
  CATALOG_OP_UNKNOWN: {
    [k: string]: unknown;
  };
  CATALOG_RESULT_NOT_CLONEABLE: {
    [k: string]: unknown;
  };
  CATALOG_TEST_FAULT: {
    [k: string]: unknown;
  };
  CATALOG_THREAD_EXITED: {
    [k: string]: unknown;
  };
  CATALOG_THREAD_FAILED: {
    [k: string]: unknown;
  };
  CATALOG_TOO_NEW: {
    [k: string]: unknown;
  };
  CATALOG_UNAVAILABLE: {
    [k: string]: unknown;
  };
  CHECKPOINT_TOO_LARGE: {
    [k: string]: unknown;
  };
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
  CLOCK_SUSPECT: {
    [k: string]: unknown;
  };
  CODEC_UNAVAILABLE: {
    [k: string]: unknown;
  };
  COLOUR_PROFILE_UNSUPPORTED: {
    [k: string]: unknown;
  };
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
  CONSENT_UI_ONLY: {
    [k: string]: unknown;
  };
  CONSOLE_NEEDS_TTY: {
    [k: string]: unknown;
  };
  CONTROL_DB_BUSY: {
    [k: string]: unknown;
  };
  CONTROL_DB_TOO_NEW: {
    [k: string]: unknown;
  };
  COPYLEFT_NOT_ACCEPTED: CopyleftNotAccepted;
  CREDENTIAL_EXPIRED: {
    [k: string]: unknown;
  };
  CREDENTIAL_LIMIT: {
    [k: string]: unknown;
  };
  CREDENTIAL_REVOKED: {
    [k: string]: unknown;
  };
  CURSOR_EXPIRED: {
    [k: string]: unknown;
  };
  CURSOR_INVALID: {
    [k: string]: unknown;
  };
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
  DECODER_HUNG: {
    [k: string]: unknown;
  };
  DECODE_FAILED: {
    [k: string]: unknown;
  };
  DEFECT: {
    [k: string]: unknown;
  };
  DEPTH_EXCEEDED: {
    [k: string]: unknown;
  };
  DEVICE_LIMIT: {
    [k: string]: unknown;
  };
  DEVICE_REVOKED: {
    [k: string]: unknown;
  };
  DEVICE_TAG_COLLISION: {
    [k: string]: unknown;
  };
  DIR_EMPTY_SUSPECT: {
    [k: string]: unknown;
  };
  DPOP_INVALID: {
    [k: string]: unknown;
  };
  DPOP_NONCE: {
    [k: string]: unknown;
  };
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
  ENCODER_HUNG: {
    [k: string]: unknown;
  };
  ENCODE_FAILED: {
    [k: string]: unknown;
  };
  ENGINE_BUSY: {
    [k: string]: unknown;
  };
  ENGINE_CLOSED: {
    [k: string]: unknown;
  };
  ENUMERATION_FALLBACK: {
    [k: string]: unknown;
  };
  ENV_MOVED: {
    [k: string]: unknown;
  };
  ERROR_BROKEN_PIPE: {
    [k: string]: unknown;
  };
  EVENT_INVALID: {
    [k: string]: unknown;
  };
  EVENT_KIND_UNKNOWN: {
    [k: string]: unknown;
  };
  EVENT_TOO_LARGE: {
    [k: string]: unknown;
  };
  EXPORT_ASPECT_FIT: {
    [k: string]: unknown;
  };
  EXPORT_DESTINATION: {
    [k: string]: unknown;
  };
  EXPORT_QUALITY_LOW: {
    [k: string]: unknown;
  };
  EXPORT_TEMPLATE_UNSUPPORTED: {
    [k: string]: unknown;
  };
  FILE_CHANGED: {
    [k: string]: unknown;
  };
  FILE_CLOUD_ONLY: {
    [k: string]: unknown;
  };
  FILE_NOT_FOUND: {
    [k: string]: unknown;
  };
  FILE_NOT_LISTED: {
    [k: string]: unknown;
  };
  FILE_TOO_LARGE: {
    [k: string]: unknown;
  };
  FONTS_DAMAGED: {
    [k: string]: unknown;
  };
  FONT_CATALOG_INVALID: {
    [k: string]: unknown;
  };
  FONT_FETCH_FAILED: {
    [k: string]: unknown;
  };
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
  FONT_UNPINNED: {
    [k: string]: unknown;
  };
  FOREIGN_FILES: {
    [k: string]: unknown;
  };
  FORMAT_TEMPLATE_INVALID: {
    [k: string]: unknown;
  };
  FRAME_TOO_LARGE: {
    [k: string]: unknown;
  };
  GENESIS_MISMATCH: {
    [k: string]: unknown;
  };
  GPU_DEVICE_LOST: {
    [k: string]: unknown;
  };
  GPU_OUT_OF_MEMORY: {
    [k: string]: unknown;
  };
  GPU_UNAVAILABLE: {
    [k: string]: unknown;
  };
  GUIDE_TOPIC_UNKNOWN: {
    [k: string]: unknown;
  };
  HARNESS_UNKNOWN: {
    [k: string]: unknown;
  };
  HELPER_FAILED: {
    [k: string]: unknown;
  };
  HISTORY_REWOUND: {
    [k: string]: unknown;
  };
  HOOK_BLOCKED: {
    [k: string]: unknown;
  };
  HOOK_TIMEOUT: {
    [k: string]: unknown;
  };
  HOST_GONE: {
    [k: string]: unknown;
  };
  HOST_REFUSED: {
    [k: string]: unknown;
  };
  HUMAN_ONLY: {
    [k: string]: unknown;
  };
  IDEM_KEY_REUSED: {
    [k: string]: unknown;
  };
  IDENTITY_MISMATCH: {
    [k: string]: unknown;
  };
  INCOMPLETE_FILES: {
    [k: string]: unknown;
  };
  INSERT_INSIDE_CLIP: {
    [k: string]: unknown;
  };
  INTERNAL: {
    [k: string]: unknown;
  };
  INVALID_ARGS: {
    [k: string]: unknown;
  };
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
  JOBHOST_STATE: {
    [k: string]: unknown;
  };
  JOB_CANCELLED: {
    [k: string]: unknown;
  };
  JOB_ENDED: JobEnded;
  JOB_FAILED: {
    [k: string]: unknown;
  };
  JOB_FILE_MISSING: {
    [k: string]: unknown;
  };
  JOB_INPUT_INVALID: {
    [k: string]: unknown;
  };
  JOB_INTERRUPTED: {
    [k: string]: unknown;
  };
  JOB_ITEM_INVALID: {
    [k: string]: unknown;
  };
  JOB_KIND_UNKNOWN: {
    [k: string]: unknown;
  };
  JOB_NOT_FOUND: {
    [k: string]: unknown;
  };
  JOB_PARAMS_INVALID: {
    [k: string]: unknown;
  };
  JOB_QUEUE_FULL: {
    [k: string]: unknown;
  };
  JOB_STALLED: {
    [k: string]: unknown;
  };
  JOB_TIMEOUT: {
    [k: string]: unknown;
  };
  JOURNAL_BUSY: {
    [k: string]: unknown;
  };
  JOURNAL_TIMEOUT: {
    [k: string]: unknown;
  };
  JOURNAL_UNAVAILABLE: {
    [k: string]: unknown;
  };
  KEYFRAME_EXISTS: {
    [k: string]: unknown;
  };
  KEY_FILE_INVALID: {
    [k: string]: unknown;
  };
  LAYER_UNAVAILABLE: {
    [k: string]: unknown;
  };
  LEASE_CHECK: {
    [k: string]: unknown;
  };
  LEASE_LOST: {
    [k: string]: unknown;
  };
  LEASE_TAKEOVER_REFUSED: {
    [k: string]: unknown;
  };
  LIBRARY_BATCH_INVALID: {
    [k: string]: unknown;
  };
  LIBRARY_BATCH_REFUSED: {
    [k: string]: unknown;
  };
  LIBRARY_ID_TAKEN: LibraryIdTaken;
  LIBRARY_METADATA_ONLY: {
    [k: string]: unknown;
  };
  LIBRARY_NAME_TAKEN: {
    [k: string]: unknown;
  };
  LIBRARY_NOT_FOUND: {
    [k: string]: unknown;
  };
  LIBRARY_OFFLINE: {
    [k: string]: unknown;
  };
  LIBRARY_OVERLAP: {
    [k: string]: unknown;
  };
  LIBRARY_PAUSED: {
    [k: string]: unknown;
  };
  LIBRARY_ROOT_INVALID: {
    [k: string]: unknown;
  };
  LIBRARY_ROOT_SUSPECT: {
    [k: string]: unknown;
  };
  LIBRARY_ROOT_UNREADABLE: {
    [k: string]: unknown;
  };
  LINK_LEGS_OVERLAP: {
    [k: string]: unknown;
  };
  LISTEN_NEEDS_TLS: {
    [k: string]: unknown;
  };
  LOCAL_ENDPOINT_UNENCRYPTED: {
    [k: string]: unknown;
  };
  LOCKED_FILES: {
    [k: string]: unknown;
  };
  LOGIN_PATH_UNREAD: LoginPathUnread;
  LOUDNESS_TARGET_UNREACHABLE: {
    [k: string]: unknown;
  };
  LUT_INVALID: {
    [k: string]: unknown;
  };
  MANIFEST_TOO_LARGE: ManifestTooLarge;
  MASK_CYCLE: MaskCycle;
  MASK_SOURCE_IN_USE: MaskSourceInUse;
  MATTE_MISSING: {
    [k: string]: unknown;
  };
  MATTE_PRODUCER_UNAVAILABLE: {
    [k: string]: unknown;
  };
  MEDIA_BUSY: {
    [k: string]: unknown;
  };
  MEDIA_CORRUPT: {
    [k: string]: unknown;
  };
  MEDIA_FETCH_FAILED: {
    [k: string]: unknown;
  };
  MEDIA_LIMIT: {
    [k: string]: unknown;
  };
  MISSING_FROM_FOLDER: {
    [k: string]: unknown;
  };
  MODEL_CONTEXT_EXCEEDED: {
    [k: string]: unknown;
  };
  MODEL_DOWNLOAD_FAILED: {
    [k: string]: unknown;
  };
  MODEL_HASH_MISMATCH: {
    [k: string]: unknown;
  };
  MODEL_IN_USE: {
    [k: string]: unknown;
  };
  MODEL_LICENCE_REFUSED: ModelLicenceRefused;
  MODEL_MISSING: {
    [k: string]: unknown;
  };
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
  NAME_COLLISION: {
    [k: string]: unknown;
  };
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
  ORIGINALS_MISSING: {
    [k: string]: unknown;
  };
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
  PAIRING_RATE_LIMITED: {
    [k: string]: unknown;
  };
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
  PATH_AMBIGUOUS: {
    [k: string]: unknown;
  };
  PATH_NOT_ALLOWED: {
    [k: string]: unknown;
  };
  PENDING_FULL: PendingFull;
  PIPE_BUSY: {
    [k: string]: unknown;
  };
  PIPE_NOT_FOUND: {
    [k: string]: unknown;
  };
  PIPE_SQUATTED: {
    [k: string]: unknown;
  };
  PIPE_UNSUPPORTED: {
    [k: string]: unknown;
  };
  PLAN_EXPIRED: PlanExpired;
  PLAN_MISMATCH: {
    [k: string]: unknown;
  };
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
  PLUGIN_CRASHED: {
    [k: string]: unknown;
  };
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
  PLUGIN_TIMEOUT: {
    [k: string]: unknown;
  };
  PLUGIN_TX_INVALID: PluginTxInvalid;
  POISON_ITEM: {
    [k: string]: unknown;
  };
  POLICY_BUSY: {
    [k: string]: unknown;
  };
  PREVIEW_SESSION_CLOSED: {
    [k: string]: unknown;
  };
  PREVIEW_STALLED: PreviewStalled;
  PRICING_UNKNOWN: {
    [k: string]: unknown;
  };
  PRIVATE_FILE_UNSAFE: {
    [k: string]: unknown;
  };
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
  PROTOCOL_MISMATCH: {
    [k: string]: unknown;
  };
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
  PROXY_UNAVAILABLE: {
    [k: string]: unknown;
  };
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
  RESOURCE_STUCK: {
    [k: string]: unknown;
  };
  RESULT_TOO_LARGE: {
    [k: string]: unknown;
  };
  REVIEW_CLOSED: {
    [k: string]: unknown;
  };
  REVIEW_HAS_CONFLICTS: {
    [k: string]: unknown;
  };
  REVIEW_LIMIT: {
    [k: string]: unknown;
  };
  REVIEW_NOT_FOUND: {
    [k: string]: unknown;
  };
  REVIEW_STALE: {
    [k: string]: unknown;
  };
  REVIEW_UNDECIDED: {
    [k: string]: unknown;
  };
  REV_GAP: RevGap;
  REV_UNAVAILABLE: {
    [k: string]: unknown;
  };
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
  ROOT_DROP_SUSPECT: {
    [k: string]: unknown;
  };
  ROOT_EMPTY_SUSPECT: {
    [k: string]: unknown;
  };
  ROOT_TIMEOUT: {
    [k: string]: unknown;
  };
  ROOT_UNMOUNTED: {
    [k: string]: unknown;
  };
  ROOT_UNREACHABLE: {
    [k: string]: unknown;
  };
  ROOT_VOLUME_CHANGED: {
    [k: string]: unknown;
  };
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
  SCOPE_DENIED: {
    [k: string]: unknown;
  };
  SEARCH_QUERY_INVALID: {
    [k: string]: unknown;
  };
  SECRETS_FILE_STORE: {
    [k: string]: unknown;
  };
  SECRETS_KEYCHAIN_UNAVAILABLE: {
    [k: string]: unknown;
  };
  SECRETS_KEY_INVALID: {
    [k: string]: unknown;
  };
  SECRET_CORRUPT: {
    [k: string]: unknown;
  };
  SECRET_INVALID: {
    [k: string]: unknown;
  };
  SECRET_MISSING: {
    [k: string]: unknown;
  };
  SECRET_NOT_FOUND: {
    [k: string]: unknown;
  };
  SECRET_STORE_BUSY: {
    [k: string]: unknown;
  };
  SECRET_STORE_UNAVAILABLE: {
    [k: string]: unknown;
  };
  SECRET_STORE_UNSAFE: {
    [k: string]: unknown;
  };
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
  SERVER_DATA_NOT_LOCAL: {
    [k: string]: unknown;
  };
  SERVER_DATA_UNSAFE: {
    [k: string]: unknown;
  };
  SERVER_ID_RENEWED: {
    [k: string]: unknown;
  };
  SERVER_ID_SHARED: {
    [k: string]: unknown;
  };
  SERVER_RUNNING: {
    [k: string]: unknown;
  };
  SERVER_SHUTTING_DOWN: {
    [k: string]: unknown;
  };
  SERVER_START_FAILED: {
    [k: string]: unknown;
  };
  SERVER_TIMEOUT: {
    [k: string]: unknown;
  };
  SERVER_TOO_OLD: ServerTooOld;
  SERVER_UNAVAILABLE: {
    [k: string]: unknown;
  };
  SERVER_UNTRUSTED: {
    [k: string]: unknown;
  };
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
  SETTINGS_INVALID: {
    [k: string]: unknown;
  };
  SETTINGS_WRITE_FAILED: {
    [k: string]: unknown;
  };
  SHM_REFUSED: {
    [k: string]: unknown;
  };
  SLIDE_BLOCKED: {
    [k: string]: unknown;
  };
  SLOT_UNKNOWN: {
    [k: string]: unknown;
  };
  SOCKET_PATH_TOO_LONG: {
    [k: string]: unknown;
  };
  SOURCE_OUT_OF_RANGE: {
    [k: string]: unknown;
  };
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
  SVG_INVALID: {
    [k: string]: unknown;
  };
  SVG_UNCHECKED: {
    [k: string]: unknown;
  };
  SVG_UNSAFE: {
    [k: string]: unknown;
  };
  SYNC_ARRIVING: {
    [k: string]: unknown;
  };
  TEMPLATE_INVALID: {
    [k: string]: unknown;
  };
  TEMPLATE_UNCHECKED: {
    [k: string]: unknown;
  };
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
  TICKET_LIMIT: {
    [k: string]: unknown;
  };
  TIMELINE_NESTED: {
    [k: string]: unknown;
  };
  TIMELINE_NOT_EMPTY: {
    [k: string]: unknown;
  };
  TIME_OVERFLOW: {
    [k: string]: unknown;
  };
  TLS_FILES_INVALID: {
    [k: string]: unknown;
  };
  TLS_PIN_MISMATCH: {
    [k: string]: unknown;
  };
  TOKEN_EXPIRED: {
    [k: string]: unknown;
  };
  TOKEN_RATE_LIMITED: {
    [k: string]: unknown;
  };
  TOOL_NAME_COLLISION: {
    [k: string]: unknown;
  };
  TOOL_TIMEOUT: {
    [k: string]: unknown;
  };
  TOO_MANY_PLANS: TooManyPlans;
  TOO_MANY_SUGGESTIONS: TooManySuggestions;
  TOO_MANY_WATCHES: {
    [k: string]: unknown;
  };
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
  UNAUTHENTICATED: {
    [k: string]: unknown;
  };
  UNBOUND_PLACEHOLDER: {
    [k: string]: unknown;
  };
  UNKNOWN_MESSAGE: {
    [k: string]: unknown;
  };
  UNSUPPORTED_CONTAINER: {
    [k: string]: unknown;
  };
  UNSUPPORTED_HASH: {
    [k: string]: unknown;
  };
  UNSUPPORTED_PIXEL_FORMAT: {
    [k: string]: unknown;
  };
  UNSUPPORTED_TRANSFORM: {
    [k: string]: unknown;
  };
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
  WATCH_LAGGING: {
    [k: string]: unknown;
  };
  WATCH_LIMIT: {
    [k: string]: unknown;
  };
  WATCH_OVERFLOW: {
    [k: string]: unknown;
  };
  WORD_RANGE_INVALID: WordRangeInvalid;
  WORKER_CRASHED: {
    [k: string]: unknown;
  };
  WORKER_HUNG: {
    [k: string]: unknown;
  };
  WORKER_OOM: {
    [k: string]: unknown;
  };
  WORKER_PROTOCOL: {
    [k: string]: unknown;
  };
  WORKER_PROTOCOL_MISMATCH: {
    [k: string]: unknown;
  };
  WORKER_UNAVAILABLE: {
    [k: string]: unknown;
  };
  WORKSPACE_FULL: {
    [k: string]: unknown;
  };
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
 * named `analyzer` is not one; a kind reserved for a later batch (8D–8F) too.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AnalyzerNotFound".
 */
export interface AnalyzerNotFound {
  analyzer?: string | null;
  kind?: string | null;
  language?: string | null;
}
/**
 * `ARTIFACT_NOT_FOUND` (pl §13): no cached artifact answers, or none the caller reaches. By
 * ref, an artifact reaches a project once a commit or `serve` names it (`analysis.status`
 * marks those `served`); by an asset of the project, the newest artifact of the kind made
 * from its fingerprint does, and then serves it. One out of reach answers the same.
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
   * The kind asked for with an asset.
   */
  kind?: string | null;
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
  current?: string | null;
  expected?: string | null;
  item?: string | null;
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
 * `ASSET_HASH_MISSING` (arch D40): assets whose whole-file hash is not recorded yet.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "AssetHashMissing".
 */
export interface AssetHashMissing {
  /**
   * The assets without a hash.
   */
  assets: string[];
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
  /**
   * The location's root as the record holds it (`fin_core`'s `AssetRoot`).
   */
  root: unknown;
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
 * `EDIT_TOO_NEW` (#720, owner ruling option 1): one edit of a client one additive model step
 * ahead that the server's strict read cannot read (an op or key of the newer step). Per edit, not
 * final: the client stays writable, and its edits that use nothing new are committed at the
 * server's version. The fix is to update the server.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "EditTooNew".
 */
export interface EditTooNew {
  /**
   * The model schema the client wrote the edit at.
   */
  clientSchema: number;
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
 * `FONT_MISSING`: a pinned font file that is not on this server, so captions using it are
 * unmeasured (`fin-node` `fonts::status`'s warning, and the server's font URLs' error).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "FontMissing".
 */
export interface FontMissing {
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
 * `JOB_ENDED` (#571 item 23): a cancel came after the job's run ended; `state` is how it ended
 * (or `running` past its last cancellable phase, the hooks).
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "JobEnded".
 */
export interface JobEnded {
  job: string;
  state: string;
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
  /**
   * The item holding the mask.
   */
  item: string;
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
 * `MOUNT_CACHE_UNSAFE` (#43, #54), a status warning: the project folder's Linux mount lets its
 * client serve the lease files and listings from a cache longer than the lease's timing allows
 * (cifs `cache=loose|singleclient|ro`, `actimeo`/`acdirmax`/`acregmax`/`closetimeo` above 1 s,
 * `vers=1.0`; NFS `nocto`). The fix is a remount.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "MountCacheUnsafe".
 */
export interface MountCacheUnsafe {
  /**
   * The mount's file-system type (`cifs`, `smb3`, `nfs`, `nfs4`).
   */
  fsType: string;
  /**
   * The offending options, as the mount table spells them.
   */
  options: string[];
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
 * `PLUGIN_TX_INVALID` (sp8b Task 9): the transaction command `name` returned is refused, with
 * fin-core's refusals as `problems` (each an error: `{code, message, details}`); inside them,
 * fin-core's own `PLUGIN_TX_INVALID` names the `reason` (`absolutePath`, `readOnlyCommand`) and
 * the `op` index, never the path.
 *
 * This interface was referenced by `ErrorDetails`'s JSON-Schema
 * via the `definition` "PluginTxInvalid".
 */
export interface PluginTxInvalid {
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
  candidates?: string[] | null;
  clip?: string | null;
  count?: number | null;
  /**
   * The current transcript's ref.
   */
  current?: string | null;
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
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
  language: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const analyzerNotFoundMatches: Same<typeof AnalyzerNotFoundSchema.Type, AnalyzerNotFound> = true;
export const ArtifactNotFoundSchema = Schema.Struct({
  artifact: Schema.optionalKey(Schema.NullOr(Schema.String)),
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  kind: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const artifactNotFoundMatches: Same<typeof ArtifactNotFoundSchema.Type, ArtifactNotFound> = true;
export const ArtifactStaleSchema = Schema.Struct({
  actual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  artifact: Schema.String,
  current: Schema.optionalKey(Schema.NullOr(Schema.String)),
  expected: Schema.optionalKey(Schema.NullOr(Schema.String)),
  item: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  wordRange: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  words: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
});
export const artifactStaleMatches: Same<typeof ArtifactStaleSchema.Type, ArtifactStale> = true;
export const AssetHashMissingSchema = Schema.Struct({
  assets: Schema.mutable(Schema.Array(Schema.String)),
});
export const assetHashMissingMatches: Same<typeof AssetHashMissingSchema.Type, AssetHashMissing> = true;
export const AssetRootUnmappedSchema = Schema.Struct({
  asset: Schema.optionalKey(Schema.NullOr(Schema.String)),
  root: Schema.Unknown,
});
export const assetRootUnmappedMatches: Same<typeof AssetRootUnmappedSchema.Type, AssetRootUnmapped> = true;
export const CommandRetiredSchema = Schema.Struct({
  command: Schema.String,
  line: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  use: Schema.String,
});
export const commandRetiredMatches: Same<typeof CommandRetiredSchema.Type, CommandRetired> = true;
export const CopyleftNotAcceptedSchema = Schema.Struct({
  spdx: Schema.String,
});
export const copyleftNotAcceptedMatches: Same<typeof CopyleftNotAcceptedSchema.Type, CopyleftNotAccepted> = true;
export const EditTooNewSchema = Schema.Struct({
  clientSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  key: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.String)),
  serverSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const editTooNewMatches: Same<typeof EditTooNewSchema.Type, EditTooNew> = true;
export const FontMissingSchema = Schema.Struct({
  key: Schema.String,
  reason: Schema.String,
  sha256: Schema.String,
});
export const fontMissingMatches: Same<typeof FontMissingSchema.Type, FontMissing> = true;
export const JobEndedSchema = Schema.Struct({
  job: Schema.String,
  state: Schema.String,
});
export const jobEndedMatches: Same<typeof JobEndedSchema.Type, JobEnded> = true;
export const LibraryIdTakenSchema = Schema.Struct({
  id: Schema.String,
});
export const libraryIdTakenMatches: Same<typeof LibraryIdTakenSchema.Type, LibraryIdTaken> = true;
export const LoginPathUnreadSchema = Schema.Struct({
  attempts: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  retryInMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  shell: Schema.String,
});
export const loginPathUnreadMatches: Same<typeof LoginPathUnreadSchema.Type, LoginPathUnread> = true;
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
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  timeline: Schema.String,
  tracks: Schema.mutable(Schema.Array(Schema.String)),
});
export const maskCycleMatches: Same<typeof MaskCycleSchema.Type, MaskCycle> = true;
export const MaskSourceInUseSchema = Schema.Struct({
  item: Schema.String,
  mask: Schema.String,
  opIndex: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  track: Schema.String,
});
export const maskSourceInUseMatches: Same<typeof MaskSourceInUseSchema.Type, MaskSourceInUse> = true;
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
export const MountCacheUnsafeSchema = Schema.Struct({
  fsType: Schema.String,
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
export const NetworkUnfilteredReasonSchema = Schema.Literals(["filterMissing", "statusUnreadable"]);
export const networkUnfilteredReasonMatches: Same<typeof NetworkUnfilteredReasonSchema.Type, NetworkUnfilteredReason> = true;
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
export const PendingFullWhatSchema = Schema.Literals(["transactions", "bytes", "records"]);
export const pendingFullWhatMatches: Same<typeof PendingFullWhatSchema.Type, PendingFullWhat> = true;
export const PendingFullSchema = Schema.Struct({
  have: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  what: PendingFullWhatSchema,
});
export const pendingFullMatches: Same<typeof PendingFullSchema.Type, PendingFull> = true;
export const PlanExpiredSchema = Schema.Struct({
  expiresAt: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  reason: Schema.String,
});
export const planExpiredMatches: Same<typeof PlanExpiredSchema.Type, PlanExpired> = true;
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
export const TxProblemSchema = Schema.Struct({
  class: Schema.optionalKey(Schema.NullOr(Schema.String)),
  code: Schema.String,
  details: Schema.optionalKey(Schema.Unknown),
  fix: Schema.optionalKey(Schema.NullOr(Schema.String)),
  message: Schema.String,
});
export const txProblemMatches: Same<typeof TxProblemSchema.Type, TxProblem> = true;
export const PluginTxInvalidSchema = Schema.Struct({
  name: Schema.optionalKey(Schema.NullOr(Schema.String)),
  op: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  problems: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(TxProblemSchema)))),
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pluginTxInvalidMatches: Same<typeof PluginTxInvalidSchema.Type, PluginTxInvalid> = true;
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
export const RevGapSchema = Schema.Struct({
  got: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  have: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const revGapMatches: Same<typeof RevGapSchema.Type, RevGap> = true;
export const RollbackIncompleteSchema = Schema.Struct({
  failed: Schema.mutable(Schema.Array(Schema.String)),
  session: Schema.String,
});
export const rollbackIncompleteMatches: Same<typeof RollbackIncompleteSchema.Type, RollbackIncomplete> = true;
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
export const ServerTooOldSchema = Schema.Struct({
  clientSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  serverSchema: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const serverTooOldMatches: Same<typeof ServerTooOldSchema.Type, ServerTooOld> = true;
export const ThirdPartyCodeNotAcceptedSchema = Schema.Struct({
  confined: Schema.Boolean,
});
export const thirdPartyCodeNotAcceptedMatches: Same<typeof ThirdPartyCodeNotAcceptedSchema.Type, ThirdPartyCodeNotAccepted> = true;
export const TooManyPlansSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tooManyPlansMatches: Same<typeof TooManyPlansSchema.Type, TooManyPlans> = true;
export const TooManySuggestionsSchema = Schema.Struct({
  limit: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const tooManySuggestionsMatches: Same<typeof TooManySuggestionsSchema.Type, TooManySuggestions> = true;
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
export const WordRangeInvalidSchema = Schema.Struct({
  candidates: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Array(Schema.String)))),
  clip: Schema.optionalKey(Schema.NullOr(Schema.String)),
  count: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  current: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  remapped: Schema.optionalKey(Schema.NullOr(Schema.Boolean)),
  sourceMs: Schema.optionalKey(Schema.NullOr(Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))])))),
  transcriptWords: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  words: Schema.String,
});
export const wordRangeInvalidMatches: Same<typeof WordRangeInvalidSchema.Type, WordRangeInvalid> = true;

/** The Effect schema of each typed code's details, by code; an untyped code has none. */
export const ERROR_DETAILS_SCHEMA = {
  ANALYSIS_FAILED: AnalysisFailedSchema,
  ANALYSIS_LANGUAGE_UNSUPPORTED: AnalysisLanguageUnsupportedSchema,
  ANALYZER_NOT_FOUND: AnalyzerNotFoundSchema,
  ARTIFACT_NOT_FOUND: ArtifactNotFoundSchema,
  ARTIFACT_STALE: ArtifactStaleSchema,
  ASSET_HASH_MISSING: AssetHashMissingSchema,
  ASSET_ROOT_UNMAPPED: AssetRootUnmappedSchema,
  COMMAND_RETIRED: CommandRetiredSchema,
  COPYLEFT_NOT_ACCEPTED: CopyleftNotAcceptedSchema,
  EDIT_TOO_NEW: EditTooNewSchema,
  FONT_MISSING: FontMissingSchema,
  JOB_ENDED: JobEndedSchema,
  LIBRARY_ID_TAKEN: LibraryIdTakenSchema,
  LOGIN_PATH_UNREAD: LoginPathUnreadSchema,
  MANIFEST_TOO_LARGE: ManifestTooLargeSchema,
  MASK_CYCLE: MaskCycleSchema,
  MASK_SOURCE_IN_USE: MaskSourceInUseSchema,
  MODEL_LICENCE_REFUSED: ModelLicenceRefusedSchema,
  MOUNT_CACHE_UNSAFE: MountCacheUnsafeSchema,
  PACKAGE_TOO_LARGE: PackageTooLargeSchema,
  PACKAGE_UNSAFE: PackageUnsafeSchema,
  PENDING_FULL: PendingFullSchema,
  PLAN_EXPIRED: PlanExpiredSchema,
  PLUGIN_ALREADY_INSTALLED: PluginAlreadyInstalledSchema,
  PLUGIN_AUTHORITY_RETIRED: PluginAuthorityRetiredSchema,
  PLUGIN_BUNDLED: PluginBundledSchema,
  PLUGIN_BUNDLED_MISMATCH: PluginBundledMismatchSchema,
  PLUGIN_COMMAND_RENAMED: PluginCommandRenamedSchema,
  PLUGIN_COMMAND_REPOINTED: PluginCommandRepointedSchema,
  PLUGIN_CONTRIBUTION_UNSUPPORTED: PluginContributionUnsupportedSchema,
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
  PLUGIN_TX_INVALID: PluginTxInvalidSchema,
  PREVIEW_STALLED: PreviewStalledSchema,
  REGISTRY_AMBIGUOUS: RegistryAmbiguousSchema,
  REGISTRY_EXISTS: RegistryExistsSchema,
  REGISTRY_INVALID: RegistryInvalidSchema,
  REGISTRY_NOT_FOUND: RegistryNotFoundSchema,
  REGISTRY_STALE: RegistryStaleSchema,
  REGISTRY_UNREACHABLE: RegistryUnreachableSchema,
  REGISTRY_UNTRUSTED: RegistryUntrustedSchema,
  REV_GAP: RevGapSchema,
  ROLLBACK_INCOMPLETE: RollbackIncompleteSchema,
  SANDBOX_ENV: SandboxEnvSchema,
  SANDBOX_NETWORK_UNFILTERED: SandboxNetworkUnfilteredSchema,
  SERVER_TOO_OLD: ServerTooOldSchema,
  THIRD_PARTY_CODE_NOT_ACCEPTED: ThirdPartyCodeNotAcceptedSchema,
  TOO_MANY_PLANS: TooManyPlansSchema,
  TOO_MANY_SUGGESTIONS: TooManySuggestionsSchema,
  TUF_DELEGATION: TufDelegationSchema,
  TUF_EXPIRED: TufExpiredSchema,
  TUF_ROLLBACK: TufRollbackSchema,
  TUF_SIGNATURE: TufSignatureSchema,
  TUF_TARGET_MISMATCH: TufTargetMismatchSchema,
  TUF_THRESHOLD: TufThresholdSchema,
  WORD_RANGE_INVALID: WordRangeInvalidSchema,
} as const;
