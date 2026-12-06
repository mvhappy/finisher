// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run `pnpm regen`.

/**
 * An error as the wire carries it (src/errors.ts). `code` is open: a newer server or a plugin
 * may send one this build does not know. `details` are `ErrorDetails[code]` for a code it does.
 * `fix` and `class` are absent, or `null` when the server set them to `undefined`.
 */
export type WireError = {
  readonly _tag: "FinError";
  readonly code: string;
  readonly message: string;
  readonly details: unknown;
  readonly fix?: string | null;
  readonly class?: string | null;
};

/** Each code's details, by code, as the wire carries them (an untyped code's are any object). */
export interface ErrorDetails {
  ACCOUNT_CONFIRM_STALE: {
    readonly accountHash?: string | null;
    readonly harness: string;
    readonly shown: string;
  };
  AGENT_ARGS: {
    readonly field: string;
    readonly max?: number | null;
    readonly min?: number | null;
    readonly params?: ReadonlyArray<string> | null;
    readonly prompt: string;
    readonly reason: string;
    readonly values?: ReadonlyArray<string> | null;
  };
  ALREADY_EXISTS: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly problems?: ReadonlyArray<string> | null;
  };
  ALREADY_LINKED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly link: string;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  ANALYSIS_FAILED: {
    readonly artifact?: string | null;
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly model?: string | null;
    readonly reason?: string | null;
    readonly rule?: string | null;
    readonly stage: string;
  };
  ANALYSIS_LANGUAGE_NOT_CHOSEN: {
    readonly asset?: string | null;
    readonly available: ReadonlyArray<string>;
    readonly detected: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly model: string;
  };
  ANALYSIS_LANGUAGE_UNSUPPORTED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly language: string;
    readonly supported: ReadonlyArray<string>;
  };
  ANALYZER_NOT_FOUND: {
    readonly analyzer?: string | null;
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly language?: string | null;
  };
  APPLY_INVALID: {
    readonly error: unknown;
    readonly index: number;
  };
  APPROVAL_DENIED: {
    readonly approval: string;
    readonly by?: string | null;
    readonly decision: string;
  };
  APPROVAL_EXPIRED: {
    readonly id: string;
  };
  APPROVAL_LIMIT: {
    readonly limit: number;
    readonly open?: number | null;
    readonly scope: string;
    readonly waits?: number | null;
  };
  APPROVAL_NOT_FOUND: {
    readonly id: string;
  };
  APPROVAL_PENDING: {
    readonly approval: string;
    readonly command: string;
    readonly expiresAt: number;
    readonly reused: boolean;
    readonly tag: string;
  };
  APPROVAL_REQUIRED: {
    readonly approvalId: string;
    readonly reason: string;
    readonly tag: string;
  };
  ARTIFACT_NOT_FOUND: {
    readonly artifact?: string | null;
    readonly asset?: string | null;
    readonly fingerprint?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly reason?: string | null;
    readonly retryable?: boolean | null;
  };
  ARTIFACT_STALE: {
    readonly actual?: string | null;
    readonly artifact: string;
    readonly asset?: string | null;
    readonly current?: string | null;
    readonly expected?: string | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly reason?: string | null;
    readonly wordRange?: readonly [number, number] | null;
    readonly words?: number | null;
  };
  ASSET_CHANGED: {
    readonly actual?: string | null;
    readonly asset?: string | null;
    readonly assets?: | ReadonlyArray<{
        readonly asset: string;
        readonly refreshable?: ("auto" | "confirm" | "no") | null;
      }>
    | null;
    readonly expected?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly path?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  ASSET_HASH_MISSING: {
    readonly asset?: string | null;
    readonly assets: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  ASSET_IN_USE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly clips: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly id: string;
    readonly index?: number | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly pins: ReadonlyArray<string>;
    readonly txId?: string | null;
  };
  ASSET_NOT_FOUND: {
    readonly asset?: string | null;
    readonly branch?: string | null;
    readonly fix?: string | null;
    readonly index?: number | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  ASSET_ROOT_UNMAPPED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly root: unknown;
  };
  ASSET_TOO_LARGE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly max: number;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly size?: number | null;
  };
  ASSET_TYPE_UNSUPPORTED: {
    readonly asset?: string | null;
    readonly detected?: string | null;
    readonly firstPts?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  ASSET_UNREADABLE: {
    readonly asset?: string | null;
    readonly at?: number | null;
    readonly cause?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly index?: number | null;
    readonly job?: string | null;
    readonly library?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  ASSET_UPDATE_INVALID: {
    readonly asset: string;
    readonly baseRev?: number | null;
    readonly bySlot?: unknown;
    readonly fields?: ReadonlyArray<string> | null;
    readonly fingerprint?: string | null;
    readonly fix?: string | null;
    readonly from?: unknown;
    readonly got?: unknown;
    readonly index?: number | null;
    readonly items?: unknown;
    readonly job?: string | null;
    readonly keys?: ReadonlyArray<string> | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly missing?: unknown;
    readonly needed?: unknown;
    readonly opIndex?: number | null;
    readonly reason: string;
    readonly slots?: unknown;
    readonly streams?: ReadonlyArray<string> | null;
    readonly to?: unknown;
    readonly transitions?: unknown;
    readonly txId?: string | null;
    readonly what?: string | null;
  };
  AUDIO_EFFECT_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<{
      readonly effect: string;
      readonly item: string;
      readonly kind: string;
    }>;
    readonly job?: string | null;
  };
  AUDIO_NON_FINITE: {
    readonly asset: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly samples: number;
  };
  AUDIO_STRETCH_EXTREME: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly speed: string;
  };
  AUTO_MERGE_UNAVAILABLE: {
    readonly [key: string]: unknown;
  };
  BASE_REV_AHEAD: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly branch: string;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly fromRev?: number | null;
    readonly head: number;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly seenRev?: number | null;
    readonly txId?: string | null;
  };
  BINDINGS_MISMATCH: {
    readonly allocated: unknown;
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly recorded: unknown;
    readonly segment?: string | null;
    readonly seq?: number | null;
  };
  BIN_CYCLE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly bin: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly parent: string;
    readonly path: ReadonlyArray<string>;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  BIN_NOT_EMPTY: {
    readonly asset?: string | null;
    readonly assets: ReadonlyArray<string>;
    readonly baseRev?: number | null;
    readonly bin: string;
    readonly bins: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  BRANCH_AMBIGUOUS: {
    readonly asset?: string | null;
    readonly candidates: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly name: string;
  };
  BRANCH_ARCHIVED: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly name: string;
  };
  BRANCH_IN_USE: {
    readonly branch: string;
    readonly sessionId: string;
  };
  BRANCH_NOT_ALLOWED: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly tag?: string | null;
  };
  BRANCH_NOT_FOUND: {
    readonly alternatives?: ReadonlyArray<string> | null;
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly reason?: string | null;
    readonly source?: string | null;
  };
  BRANCH_PROTECTED: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly tag?: string | null;
  };
  BRANCH_RECORDS_IGNORED: {
    readonly [key: string]: unknown;
  };
  BUDGET_EXCEEDED: {
    readonly approval?: string | null;
    readonly asked?: number | null;
    readonly clearsAt?: string | null;
    readonly codexErrorInfo?: string | null;
    readonly harness?: string | null;
    readonly kind: string;
    readonly limit?: number | null;
    readonly needed?: | {
        readonly moneyMicros?: number | null;
        readonly tokens?: number | null;
        readonly wallMs?: number | null;
      }
    | null;
    readonly remaining?: number | null;
    readonly scope?: string | null;
    readonly session?: string | null;
    readonly sessionId?: string | null;
    readonly status?: number | null;
    readonly subtype?: string | null;
    readonly terminalReason?: string | null;
    readonly used?: number | null;
  };
  CACHE_IO: {
    readonly asset?: string | null;
    readonly cache?: string | null;
    readonly fix?: string | null;
    readonly freeBytes?: number | null;
    readonly job?: string | null;
    readonly neededBytes?: number | null;
    readonly reason: string;
  };
  CALL_LIMIT: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: number;
  };
  CALL_TOO_LARGE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly method: string;
  };
  CANCELLED: {
    readonly asset?: string | null;
    readonly detail?: unknown;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly txId?: string | null;
  };
  CAPTIONS_UNMEASURED: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly captions?: | ReadonlyArray<{
        readonly item: string;
        readonly keys: ReadonlyArray<string>;
        readonly reason: string;
      }>
    | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<| string
      | {
          readonly asset?: string | null;
          readonly code: string;
          readonly details?: unknown;
          readonly item?: string | null;
          readonly kind?: string | null;
          readonly mask?: string | null;
          readonly reason?: string | null;
          readonly source?: string | null;
          readonly track?: string | null;
          readonly transition?: string | null;
          readonly transitionKind?: string | null;
          readonly via?: | ReadonlyArray<{
              readonly mask?: string | null;
              readonly source: string;
              readonly track: string;
            }>
          | null;
        }>
    | null;
    readonly job?: string | null;
    readonly keys?: ReadonlyArray<string> | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  CAPTION_OVERFLOW: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly lines: number;
    readonly maxLines: number;
    readonly maxWidth?: number | null;
    readonly missing: ReadonlyArray<number>;
    readonly opIndex: number;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
    readonly width: number;
  };
  CAPTION_TOO_LONG: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly max: number;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
    readonly words: number;
  };
  CATALOGUE_INVALID: {
    readonly id?: string | null;
  };
  CATALOG_ARGS_INVALID: {
    readonly at: string;
  };
  CATALOG_ARG_NOT_CLONEABLE: {
    readonly at: string;
    readonly type: string;
  };
  CATALOG_EXTENSION_UNKNOWN: {
    readonly ext: string;
  };
  CATALOG_NOT_OPEN: {
    readonly library?: string | null;
  };
  CATALOG_OP_FAILED: {
    readonly cause?: string | null;
    readonly sqlite?: number | null;
  };
  CATALOG_OP_UNKNOWN: {
    readonly ext?: string | null;
    readonly method?: string | null;
    readonly op?: string | null;
    readonly query?: string | null;
  };
  CATALOG_RESULT_NOT_CLONEABLE: {
    readonly cause: string;
  };
  CATALOG_TEST_FAULT: {
    readonly transaction: number;
  };
  CATALOG_THREAD_EXITED: {
    readonly exitCode: number;
  };
  CATALOG_THREAD_FAILED: {
    readonly cause: string;
  };
  CATALOG_TOO_NEW: {
    readonly extensions?: unknown;
  };
  CATALOG_UNAVAILABLE: {
    readonly [key: string]: unknown;
  };
  CHECKPOINT_TOO_LARGE: {
    readonly asset?: string | null;
    readonly bytes?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  CLIP_EMPTY: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly clip: string;
    readonly duration: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  CLIP_NEGATIVE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly clip: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sourceIn: string;
    readonly start: string;
    readonly track: string;
    readonly txId?: string | null;
  };
  CLIP_OVERLAP: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly clips: ReadonlyArray<string>;
    readonly end: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly start: string;
    readonly track: string;
    readonly txId?: string | null;
  };
  CLOCK_IGNORES_SLEEP: {
    readonly [key: string]: unknown;
  };
  CLOCK_SUSPECT: {
    readonly lastRefreshAt: number;
    readonly now: number;
  };
  CODEC_UNAVAILABLE: {
    readonly applied?: number | null;
    readonly asset?: string | null;
    readonly assets?: | ReadonlyArray<{
        readonly asset: string;
        readonly codec?: string | null;
        readonly direction?: string | null;
        readonly probeError?: string | null;
        readonly reason?: string | null;
        readonly track?: string | null;
      }>
    | null;
    readonly at?: string | null;
    readonly backend?: string | null;
    readonly bitDepth?: number | null;
    readonly bitrate?: number | null;
    readonly channelConfiguration?: number | null;
    readonly channels?: number | null;
    readonly class?: string | null;
    readonly codec?: string | null;
    readonly config?: string | null;
    readonly direction?: string | null;
    readonly during?: string | null;
    readonly failure?: unknown;
    readonly family?: number | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly fourcc?: string | null;
    readonly frame?: number | null;
    readonly guidance?: unknown;
    readonly height?: number | null;
    readonly hresult?: number | null;
    readonly index?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly message?: string | null;
    readonly monochrome?: boolean | null;
    readonly objectType?: number | null;
    readonly os?: string | null;
    readonly outputLayout?: number | null;
    readonly path?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly profile?: unknown;
    readonly purpose?: string | null;
    readonly rate?: number | null;
    readonly reason?: string | null;
    readonly refHeight?: number | null;
    readonly refWidth?: number | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly shift?: ReadonlyArray<number> | null;
    readonly status?: number | null;
    readonly tier?: string | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly where?: string | null;
    readonly width?: number | null;
  };
  COLOUR_PROFILE_UNSUPPORTED: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly chunk?: string | null;
    readonly fix?: string | null;
    readonly format: string;
    readonly item?: string | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly message?: string | null;
    readonly reason: string;
  };
  COMMAND_RETIRED: {
    readonly command: string;
    readonly line?: number | null;
    readonly use: string;
  };
  COMPACTION_ABANDONED: {
    readonly [key: string]: unknown;
  };
  CONFIRMATION_REQUIRED: {
    readonly reason: string;
    readonly tag?: string | null;
    readonly where?: string | null;
  };
  CONFLICT: {
    readonly afterSeq?: number | null;
    readonly againstTx?: string | null;
    readonly asset?: string | null;
    readonly author?: string | null;
    readonly baseRev?: number | null;
    readonly branch?: string | null;
    readonly conflicts?: unknown;
    readonly conflictsFrom?: number | null;
    readonly conflictsNext?: string | null;
    readonly conflictsTotal?: number | null;
    readonly dropTx?: string | null;
    readonly droppedBy?: string | null;
    readonly expectHead?: number | null;
    readonly expected?: number | null;
    readonly fix?: string | null;
    readonly got?: ReadonlyArray<string> | null;
    readonly head?: number | null;
    readonly itemId?: string | null;
    readonly job?: string | null;
    readonly late?: string | null;
    readonly line?: number | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly name?: string | null;
    readonly opIndex?: number | null;
    readonly ops?: unknown;
    readonly partial?: boolean | null;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly redoFailed?: | ReadonlyArray<{
        readonly branch: string;
        readonly code: string;
      }>
    | null;
    readonly redone?: ReadonlyArray<string> | null;
    readonly rev?: number | null;
    readonly rule?: string | null;
    readonly seen?: unknown;
    readonly sessionId?: string | null;
    readonly timeline?: string | null;
    readonly toRun?: number | null;
    readonly tx?: string | null;
    readonly txId?: string | null;
    readonly undone?: ReadonlyArray<string> | null;
    readonly why?: string | null;
  };
  CONSENT_UI_ONLY: {
    readonly principal: string;
    readonly purpose: string;
    readonly tag: string;
    readonly value: string;
    readonly where: string;
  };
  CONSOLE_NEEDS_TTY: {
    readonly command?: string | null;
    readonly reason?: string | null;
  };
  CONTROL_DB_BUSY: {
    readonly cause?: string | null;
    readonly sessionId?: string | null;
  };
  CONTROL_DB_TOO_NEW: {
    readonly cause?: string | null;
    readonly chains?: unknown;
  };
  COPYLEFT_NOT_ACCEPTED: {
    readonly backend?: string | null;
    readonly spdx: string;
  };
  CREDENTIAL_EXPIRED: {
    readonly id?: string | null;
  };
  CREDENTIAL_LIMIT: {
    readonly max: number;
  };
  CREDENTIAL_REVOKED: {
    readonly asset?: string | null;
    readonly credential?: string | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly principal?: string | null;
  };
  CURSOR_EXPIRED: {
    readonly [key: string]: unknown;
  };
  CURSOR_INVALID: {
    readonly at?: string | null;
  };
  CUSTOMISE_EDITED: {
    readonly keys: ReadonlyArray<string>;
    readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
  };
  CUSTOMISE_KEY_UNKNOWN: {
    readonly key: string;
  };
  CUSTOMISE_LOCKED: {
    readonly by: "managed";
    readonly key: string;
  };
  CUSTOMISE_NOT_PROJECT_SETTABLE: {
    readonly key: string;
  };
  CUSTOMISE_VALUE_TOO_LARGE: {
    readonly key: string;
    readonly max: number;
    readonly size: number;
  };
  DB_CORRUPT: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly problem: string;
  };
  DB_ERROR: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly branch?: string | null;
    readonly fix?: string | null;
    readonly folder?: string | null;
    readonly found?: number | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly loop?: string | null;
    readonly max?: number | null;
    readonly reason?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  DB_IN_USE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly lock: string;
  };
  DB_REBUILT: {
    readonly [key: string]: unknown;
  };
  DB_TOO_NEW: {
    readonly asset?: string | null;
    readonly dbVersion: number;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly minReaderVersion: number;
    readonly path: string;
    readonly supported: number;
  };
  DECODER_HUNG: {
    readonly adapter?: | {
        readonly deviceId: number;
        readonly driverMajor?: number | null;
        readonly vendorId: number;
      }
    | null;
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly backend: string;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly message?: string | null;
  };
  DECODE_FAILED: {
    readonly arrayHeight?: number | null;
    readonly arrayWidth?: number | null;
    readonly asked?: number | null;
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly backend?: string | null;
    readonly buffer?: string | null;
    readonly bufferBytes?: number | null;
    readonly bytes?: number | null;
    readonly call?: string | null;
    readonly channels?: number | null;
    readonly chromaRows?: number | null;
    readonly codec?: string | null;
    readonly config?: number | null;
    readonly configs?: number | null;
    readonly count?: number | null;
    readonly detail?: string | null;
    readonly direction?: string | null;
    readonly during?: string | null;
    readonly error?: number | null;
    readonly extent?: number | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly frame?: number | null;
    readonly got?: number | null;
    readonly headers?: number | null;
    readonly height?: number | null;
    readonly hr?: string | null;
    readonly hresult?: number | null;
    readonly index?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly lumaRows?: number | null;
    readonly max?: number | null;
    readonly maxPixels?: number | null;
    readonly message?: string | null;
    readonly name?: string | null;
    readonly packet?: number | null;
    readonly pitch?: number | null;
    readonly pixels?: number | null;
    readonly rate?: number | null;
    readonly reason?: string | null;
    readonly row?: number | null;
    readonly rows?: number | null;
    readonly size?: number | null;
    readonly slot?: number | null;
    readonly staging?: string | null;
    readonly status?: number | null;
    readonly surface?: number | null;
    readonly tier?: string | null;
    readonly where?: string | null;
    readonly width?: number | null;
  };
  DEFECT: {
    readonly [key: string]: unknown;
  };
  DEPTH_EXCEEDED: {
    readonly children?: number | null;
    readonly depth?: number | null;
    readonly kind: string;
    readonly live?: number | null;
    readonly max: number;
    readonly role?: string | null;
    readonly rootSession?: string | null;
  };
  DEVICE_LIMIT: {
    readonly limit: number;
  };
  DEVICE_REVOKED: {
    readonly [key: string]: unknown;
  };
  DEVICE_TAG_COLLISION: {
    readonly asset?: string | null;
    readonly devices: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly tag: string;
  };
  DIR_EMPTY_SUSPECT: {
    readonly asset?: string | null;
    readonly dir?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  DPOP_INVALID: {
    readonly reason: string;
  };
  DPOP_NONCE: {
    readonly reason: string;
  };
  DUPLICATE_ID: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly id: string;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  DUPLICATE_PLACEHOLDER: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly placeholder: string;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  EDIT_TOO_NEW: {
    readonly asset?: string | null;
    readonly clientSchema: number;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly op?: string | null;
    readonly serverSchema: number;
  };
  EGRESS_DENIED: {
    readonly [key: string]: unknown;
  };
  EGRESS_NOT_HTTPS: {
    readonly [key: string]: unknown;
  };
  EGRESS_PRIVATE_ADDRESS: {
    readonly [key: string]: unknown;
  };
  EGRESS_RATE_LIMITED: {
    readonly [key: string]: unknown;
  };
  EGRESS_TIMEOUT: {
    readonly [key: string]: unknown;
  };
  EGRESS_TOO_LARGE: {
    readonly [key: string]: unknown;
  };
  EGRESS_UNREACHABLE: {
    readonly [key: string]: unknown;
  };
  ENCODER_HUNG: {
    readonly adapter?: | {
        readonly deviceId: number;
        readonly driverMajor?: number | null;
        readonly vendorId: number;
      }
    | null;
    readonly asset?: string | null;
    readonly backend: string;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  ENCODE_FAILED: {
    readonly [key: string]: unknown;
  };
  ENGINE_BUSY: {
    readonly operation: string;
    readonly sinceMs: number;
  };
  ENGINE_CLOSED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly projectId?: string | null;
    readonly reason: string;
  };
  ENUMERATION_FALLBACK: {
    readonly [key: string]: unknown;
  };
  ENV_MOVED: {
    readonly [key: string]: unknown;
  };
  ERROR_BROKEN_PIPE: {
    readonly [key: string]: unknown;
  };
  EVENT_INVALID: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly kv?: number | null;
    readonly source?: string | null;
  };
  EVENT_KIND_UNKNOWN: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly kv?: number | null;
  };
  EVENT_TOO_LARGE: {
    readonly bytes?: number | null;
    readonly kind: string;
  };
  EXPORT_ASPECT_FIT: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly frame: readonly [number, number];
    readonly job?: string | null;
    readonly template: string;
    readonly timeline: readonly [number, number];
    readonly viewport: {
      readonly height: number;
      readonly width: number;
      readonly x: number;
      readonly y: number;
    };
  };
  EXPORT_DESTINATION: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly dir?: string | null;
    readonly file?: | {
        readonly external: boolean;
        readonly name?: string | null;
        readonly path?: string | null;
      }
    | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly reasons?: ReadonlyArray<string> | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly session?: string | null;
    readonly space?: | ReadonlyArray<{
        readonly free: number;
        readonly needed: number;
        readonly volume: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  EXPORT_QUALITY_LOW: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly job?: string | null;
    readonly lu?: number | null;
    readonly psnr?: number | null;
    readonly ssim?: number | null;
    readonly what: string;
  };
  EXPORT_TEMPLATE_UNSUPPORTED: {
    readonly asset?: string | null;
    readonly backends?: ReadonlyArray<string> | null;
    readonly bps?: number | null;
    readonly checking?: boolean | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly missing?: | ReadonlyArray<{
        readonly batch?: string | null;
        readonly bitrate?: number | null;
        readonly codec: string;
        readonly direction: string;
        readonly guidance?: ReadonlyArray<string> | null;
        readonly level?: number | null;
        readonly profile?: string | null;
        readonly reason: string;
      }>
    | null;
    readonly needs?: number | null;
    readonly offer?: string | null;
    readonly path?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly size?: readonly [number, number] | null;
    readonly template?: string | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  FILE_CHANGED: {
    readonly actual?: string | null;
    readonly asset?: string | null;
    readonly expected?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly library?: string | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  FILE_CLOUD_ONLY: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly library?: string | null;
  };
  FILE_INPUT_TOO_LARGE: {
    readonly max: number;
  };
  FILE_NOT_FOUND: {
    readonly asset?: string | null;
    readonly dir?: string | null;
    readonly fix?: string | null;
    readonly fp?: string | null;
    readonly job?: string | null;
    readonly library?: string | null;
    readonly reason?: string | null;
  };
  FILE_NOT_LISTED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  FILE_OUTPUT_INVALID: {
    readonly asset?: string | null;
    readonly file: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly reason: string;
  };
  FILE_TOO_LARGE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: number;
    readonly path: string;
    readonly size?: number | null;
  };
  FILE_TYPE_REFUSED: {
    readonly accepts: ReadonlyArray<string>;
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  FONTS_DAMAGED: {
    readonly error: unknown;
  };
  FONT_CATALOG_INVALID: {
    readonly asset?: string | null;
    readonly family?: string | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly rule: string;
  };
  FONT_FETCH_FAILED: {
    readonly asset?: string | null;
    readonly entry?: string | null;
    readonly fix?: string | null;
    readonly got?: string | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly reason: string;
    readonly retryAt?: number | null;
    readonly sha256?: string | null;
    readonly style?: string | null;
  };
  FONT_INVALID: {
    readonly [key: string]: unknown;
  };
  FONT_IN_USE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly key: string;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly styles: ReadonlyArray<string>;
    readonly txId?: string | null;
  };
  FONT_MISSING: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly key: string;
    readonly reason: string;
    readonly sha256: string;
  };
  FONT_NOT_IN_CATALOG: {
    readonly asset?: string | null;
    readonly catalogVersion?: string | null;
    readonly entry?: string | null;
    readonly families?: ReadonlyArray<string> | null;
    readonly family?: string | null;
    readonly fix?: string | null;
    readonly italic?: boolean | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly line?: number | null;
    readonly requested?: string | null;
    readonly script?: string | null;
    readonly sha256?: string | null;
    readonly style?: string | null;
    readonly weight?: number | null;
    readonly weights?: ReadonlyArray<number> | null;
  };
  FONT_PINNED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly key: string;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sha256: string;
    readonly txId?: string | null;
    readonly wanted: string;
  };
  FONT_UNPINNED: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly families?: ReadonlyArray<string> | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<| string
      | {
          readonly code: string;
          readonly details: unknown;
          readonly item: string;
          readonly kind: string;
        }>
    | null;
    readonly job?: string | null;
    readonly key?: string | null;
  };
  FOREIGN_FILES: {
    readonly [key: string]: unknown;
  };
  FORMAT_TEMPLATE_INVALID: {
    readonly asset?: string | null;
    readonly column?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly path: string;
    readonly reason: string;
    readonly template?: string | null;
  };
  FRAME_TOO_LARGE: {
    readonly max: number;
    readonly size?: number | null;
  };
  GENESIS_MISMATCH: {
    readonly asset?: string | null;
    readonly expected: string;
    readonly files?: ReadonlyArray<string> | null;
    readonly fix?: string | null;
    readonly found?: ReadonlyArray<string> | null;
    readonly from?: string | null;
    readonly genesis?: | {
        readonly name: string;
        readonly rate: string;
      }
    | null;
    readonly job?: string | null;
  };
  GPU_DEVICE_LOST: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly reason?: string | null;
  };
  GPU_OUT_OF_MEMORY: {
    readonly asset?: string | null;
    readonly error: string;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  GPU_UNAVAILABLE: {
    readonly actual?: | {
        readonly backend: string;
        readonly device: number;
        readonly driverId: string;
        readonly name: string;
        readonly software: boolean;
        readonly vendor: number;
      }
    | null;
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly attempts?: number | null;
    readonly backend?: string | null;
    readonly call?: string | null;
    readonly choice?: string | null;
    readonly env?: string | null;
    readonly expected?: | {
        readonly backend: string;
        readonly device: number;
        readonly driverId: string;
        readonly name: string;
        readonly software: boolean;
        readonly vendor: number;
      }
    | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly hr?: string | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly message?: string | null;
    readonly pinned?: boolean | null;
    readonly reason: string;
    readonly seen?: ReadonlyArray<string> | null;
    readonly stalledMs?: number | null;
    readonly value?: string | null;
    readonly wanted?: string | null;
  };
  GUIDE_TOPIC_UNKNOWN: {
    readonly topic: string;
    readonly topics: ReadonlyArray<string>;
  };
  HARNESS_UNKNOWN: {
    readonly harness: string;
  };
  HELPER_FAILED: {
    readonly asset?: string | null;
    readonly code: string;
    readonly fix?: string | null;
    readonly helper: string;
    readonly job?: string | null;
  };
  HISTORY_REWOUND: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly branch?: string | null;
    readonly cause?: string | null;
    readonly expected?: number | null;
    readonly expectedIncarnation?: string | null;
    readonly fix?: string | null;
    readonly generation?: number | null;
    readonly incarnation?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly projectId?: string | null;
    readonly reason?: string | null;
    readonly rev?: number | null;
    readonly seenRev?: number | null;
    readonly setAside?: | {
        readonly origin: string;
        readonly reason: string;
      }
    | null;
    readonly status?: string | null;
  };
  HOOK_BLOCKED: {
    readonly disabledBy?: string | null;
    readonly event: string;
    readonly failure?: string | null;
    readonly handler?: string | null;
    readonly hook: string;
    readonly layer: string;
    readonly plugin?: string | null;
    readonly pluginState?: string | null;
    readonly projectId?: string | null;
    readonly reason: string;
    readonly timeoutS?: number | null;
  };
  HOOK_TIMEOUT: {
    readonly event: string;
    readonly hook: string;
    readonly layer: string;
    readonly timeoutS: number;
  };
  HOST_GONE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  HOST_REFUSED: {
    readonly [key: string]: unknown;
  };
  HUMAN_ONLY: {
    readonly cause?: string | null;
    readonly principal: string;
    readonly reason?: string | null;
    readonly scope?: string | null;
    readonly session?: string | null;
    readonly tag: string;
    readonly where: string;
  };
  IDEM_KEY_REUSED: {
    readonly asset?: string | null;
    readonly author?: string | null;
    readonly branch?: string | null;
    readonly committedOps?: unknown;
    readonly committedOpsTotal?: number | null;
    readonly expected?: number | null;
    readonly fix?: string | null;
    readonly genesis?: unknown;
    readonly groupId?: string | null;
    readonly idemKey?: string | null;
    readonly job?: string | null;
    readonly jobId?: string | null;
    readonly kind?: string | null;
    readonly mergeId?: string | null;
    readonly projectId?: string | null;
    readonly reason?: string | null;
    readonly records?: number | null;
    readonly requested?: string | null;
    readonly requestedAuthor?: string | null;
    readonly requestedBranch?: string | null;
    readonly requestedStack?: string | null;
    readonly rev?: number | null;
    readonly stack?: string | null;
    readonly txId?: string | null;
  };
  IDENTITY_MISMATCH: {
    readonly reason: string;
  };
  INCOMPLETE_FILES: {
    readonly [key: string]: unknown;
  };
  INGEST_BUSY: {
    readonly session: string;
  };
  INGEST_CHUNK_HASH: {
    readonly offset: number;
  };
  INGEST_EXPIRED: {
    readonly session: string;
  };
  INGEST_HASH_MISMATCH: {
    readonly actual: string;
    readonly asset?: string | null;
    readonly expected: string;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  INGEST_NOT_FOUND: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly session: string;
  };
  INGEST_OFFSET: {
    readonly expected: number;
  };
  INGEST_PAUSED: {
    readonly projectId: string;
  };
  INGEST_PLACE_REFUSED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly reason: "symlink" | "notAFolder" | "outsideRoot" | "rootMoved" | "name";
  };
  INGEST_QUOTA: {
    readonly limit: number;
    readonly needed: number;
    readonly reason: "file" | "device" | "server" | "disk";
  };
  INGEST_TOO_MANY: {
    readonly limit: number;
  };
  INSERT_INSIDE_CLIP: {
    readonly asset?: string | null;
    readonly at: string;
    readonly baseRev?: number | null;
    readonly clip: string;
    readonly end: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly nearest: string;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly start: string;
    readonly track?: string | null;
    readonly txId?: string | null;
  };
  INTERNAL: {
    readonly [key: string]: unknown;
  };
  INVALID_ARGS: {
    readonly collect?: string | null;
    readonly failed?: ReadonlyArray<string> | null;
    readonly problem?: string | null;
    readonly reason?: string | null;
    readonly stores?: unknown;
  };
  INVALID_ARGUMENT: {
    readonly actual?: number | null;
    readonly asset?: string | null;
    readonly call?: string | null;
    readonly expected?: number | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly from?: number | null;
    readonly job?: string | null;
    readonly sample?: number | null;
    readonly status?: number | null;
    readonly to?: number | null;
    readonly value?: string | null;
  };
  INVALID_FORMAT: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly reason?: string | null;
    readonly rev?: number | null;
    readonly schemaVersion?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: unknown;
    readonly what?: string | null;
  };
  INVALID_ID: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly prefix?: string | null;
    readonly ref?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sessionId?: string | null;
    readonly txId?: string | null;
  };
  INVALID_NAME: {
    readonly asset?: string | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly input?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly name?: string | null;
    readonly reason?: string | null;
  };
  INVALID_OP: {
    readonly actual?: number | null;
    readonly afterSeq?: number | null;
    readonly archived?: boolean | null;
    readonly artifact?: string | null;
    readonly asset?: string | null;
    readonly assetKind?: string | null;
    readonly at?: number | null;
    readonly baseRev?: number | null;
    readonly between?: ReadonlyArray<string> | null;
    readonly branch?: string | null;
    readonly canonical?: string | null;
    readonly codePoint?: number | null;
    readonly count?: number | null;
    readonly effect?: string | null;
    readonly end?: string | null;
    readonly face?: string | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly from?: string | null;
    readonly generator?: string | null;
    readonly group?: string | null;
    readonly head?: number | null;
    readonly height?: number | null;
    readonly id?: string | null;
    readonly into?: string | null;
    readonly item?: string | null;
    readonly itemKind?: string | null;
    readonly items?: ReadonlyArray<string> | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly max?: number | null;
    readonly maxNameBytes?: number | null;
    readonly mirrorOf?: number | null;
    readonly name?: string | null;
    readonly op?: string | null;
    readonly opIndex?: number | null;
    readonly owner?: string | null;
    readonly parent?: string | null;
    readonly path?: string | null;
    readonly problem?: string | null;
    readonly problems?: unknown;
    readonly reason?: string | null;
    readonly ref?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sha256?: string | null;
    readonly size?: number | null;
    readonly source?: unknown;
    readonly stack?: string | null;
    readonly start?: string | null;
    readonly step?: number | null;
    readonly style?: string | null;
    readonly timeline?: string | null;
    readonly to?: string | null;
    readonly track?: string | null;
    readonly transition?: string | null;
    readonly txId?: string | null;
    readonly why?: string | null;
    readonly width?: number | null;
    readonly with?: string | null;
    readonly word?: number | null;
    readonly wordRange?: ReadonlyArray<number> | null;
  };
  INVALID_PATCH: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly id: string;
    readonly job?: string | null;
    readonly kind: "asset" | "bin" | "style" | "timeline" | "track" | "item";
    readonly reason: string;
  };
  INVALID_PATH: {
    readonly asset?: string | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly library?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  INVALID_RANGE: {
    readonly [key: string]: unknown;
  };
  INVALID_REQUEST: {
    readonly [key: string]: unknown;
  };
  INVALID_SID: {
    readonly [key: string]: unknown;
  };
  INVALID_TIME: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly canonical?: string | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly input?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
    readonly value?: unknown;
  };
  INVALID_TX: {
    readonly [key: string]: unknown;
  };
  IO_ERROR: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly credentialId?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly line?: number | null;
    readonly op?: string | null;
    readonly path?: string | null;
    readonly problem?: string | null;
    readonly problems?: ReadonlyArray<string> | null;
    readonly reason?: string | null;
    readonly revoked?: boolean | null;
    readonly step?: string | null;
  };
  JOBHOST_STATE: {
    readonly asset?: string | null;
    readonly error: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly reason: string;
  };
  JOB_CANCELLED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly hook?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly reason?: string | null;
    readonly state?: string | null;
  };
  JOB_ENDED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job: string;
    readonly state: string;
  };
  JOB_FAILED: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly failed?: | ReadonlyArray<{
        readonly code?: string | null;
        readonly id: string;
        readonly state: string;
      }>
    | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly height?: number | null;
    readonly helper?: string | null;
    readonly input?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly jobs?: unknown;
    readonly key?: string | null;
    readonly keys?: number | null;
    readonly path?: string | null;
    readonly plan?: string | null;
    readonly problem?: string | null;
    readonly reason?: string | null;
    readonly state?: string | null;
    readonly width?: number | null;
  };
  JOB_FILE_MISSING: {
    readonly [key: string]: unknown;
  };
  JOB_INPUT_INVALID: {
    readonly asset?: string | null;
    readonly count?: number | null;
    readonly expected?: string | null;
    readonly faces?: | ReadonlyArray<{
        readonly face: number;
        readonly sha256: string;
      }>
    | null;
    readonly file?: string | null;
    readonly first?: number | null;
    readonly fix?: string | null;
    readonly found?: string | null;
    readonly frames?: number | null;
    readonly input?: string | null;
    readonly job?: string | null;
    readonly loaded?: ReadonlyArray<readonly [string, number]> | null;
    readonly producer?: string | null;
    readonly reason?: string | null;
    readonly size?: number | null;
    readonly sourceFrames?: number | null;
    readonly version?: number | null;
  };
  JOB_INTERRUPTED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  JOB_ITEM_INVALID: {
    readonly [key: string]: unknown;
  };
  JOB_KIND_UNKNOWN: {
    readonly asset?: string | null;
    readonly family?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
  };
  JOB_NOT_FOUND: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job: string;
  };
  JOB_PARAMS_INVALID: {
    readonly asset?: string | null;
    readonly errors?: ReadonlyArray<string> | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly max?: number | null;
    readonly reason?: string | null;
    readonly side?: number | null;
    readonly videoEnd?: string | null;
  };
  JOB_QUEUE_FULL: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: number;
    readonly reason?: string | null;
  };
  JOB_STALLED: {
    readonly asset?: string | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly signal?: string | null;
  };
  JOB_TIMEOUT: {
    readonly asset?: string | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly hook?: string | null;
    readonly job?: string | null;
    readonly signal?: string | null;
    readonly timeoutS?: number | null;
  };
  JOURNAL_BUSY: {
    readonly [key: string]: unknown;
  };
  JOURNAL_TIMEOUT: {
    readonly failed?: ReadonlyArray<string> | null;
    readonly stores?: unknown;
  };
  JOURNAL_UNAVAILABLE: {
    readonly failed?: ReadonlyArray<string> | null;
    readonly reason?: string | null;
    readonly report?: unknown;
    readonly stores?: unknown;
  };
  KEYFRAME_EXISTS: {
    readonly asset?: string | null;
    readonly at: string;
    readonly baseRev?: number | null;
    readonly existing: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly key: string;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path: string;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  KEY_FILE_INVALID: {
    readonly path: string;
  };
  LAYER_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly causeReason?: string | null;
    readonly detail?: string | null;
    readonly families?: ReadonlyArray<string> | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly layer?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly mask?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly retryable?: boolean | null;
    readonly source?: string | null;
    readonly sourceDrawn?: boolean | null;
    readonly sourceMask?: string | null;
    readonly track?: string | null;
    readonly transition?: string | null;
    readonly transitionKind?: string | null;
    readonly via?: | ReadonlyArray<{
        readonly mask?: string | null;
        readonly source: string;
        readonly track: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly why?: string | null;
  };
  LEASE_CHECK: {
    readonly [key: string]: unknown;
  };
  LEASE_LOST: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  LEASE_TAKEOVER_REFUSED: {
    readonly ageServerMs?: number | null;
    readonly asset?: string | null;
    readonly epoch?: number | null;
    readonly fix?: string | null;
    readonly holder?: string | null;
    readonly job?: string | null;
    readonly projectId?: string | null;
    readonly reason: string;
  };
  LEVEL_RAISED: {
    readonly asset?: string | null;
    readonly derived: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: string;
    readonly written: string;
  };
  LIBRARY_BATCH_INVALID: {
    readonly at?: string | null;
    readonly bytes?: number | null;
    readonly line?: number | null;
    readonly reason: string;
    readonly row?: number | null;
  };
  LIBRARY_BATCH_REFUSED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  LIBRARY_ID_TAKEN: {
    readonly id: string;
  };
  LIBRARY_METADATA_ONLY: {
    readonly id: string;
  };
  LIBRARY_NAME_TAKEN: {
    readonly name: string;
  };
  LIBRARY_NOT_FOUND: {
    readonly id: string;
  };
  LIBRARY_OFFLINE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly library?: string | null;
    readonly reason?: string | null;
    readonly state?: unknown;
  };
  LIBRARY_OVERLAP: {
    readonly libraryId: string;
  };
  LIBRARY_PAUSED: {
    readonly id: string;
  };
  LIBRARY_ROOT_INVALID: {
    readonly id?: string | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  LIBRARY_ROOT_SUSPECT: {
    readonly id: string;
    readonly state: string;
  };
  LIBRARY_ROOT_UNREADABLE: {
    readonly code: string;
    readonly path: string;
  };
  LINK_LEGS_OVERLAP: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  LISTEN_NEEDS_TLS: {
    readonly listen: string;
  };
  LOCAL_ENDPOINT_UNENCRYPTED: {
    readonly preset: string;
  };
  LOCKED_FILES: {
    readonly [key: string]: unknown;
  };
  LOGIN_PATH_UNREAD: {
    readonly attempts: number;
    readonly retryInMs: number;
    readonly shell: string;
  };
  LOUDNESS_TARGET_UNREACHABLE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly measured?: number | null;
    readonly target: number;
  };
  LUT_INVALID: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly keyword?: string | null;
    readonly line?: number | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly maxBytes?: number | null;
    readonly message?: string | null;
    readonly open?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason: string;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  MANIFEST_TOO_LARGE: {
    readonly bytes: number;
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly max: number;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
  };
  MASK_CYCLE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly opIndex?: number | null;
    readonly timeline: string;
    readonly tracks: ReadonlyArray<string>;
    readonly txId?: string | null;
  };
  MASK_SOURCE_IN_USE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly mask: string;
    readonly opIndex?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  MATTE_MISSING: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly decode?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly frame?: number | null;
    readonly item: string;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly mask?: string | null;
    readonly matte: string;
    readonly message?: string | null;
    readonly open?: string | null;
    readonly openDetails?: unknown;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason: string;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly source?: string | null;
    readonly sourceDrawn?: boolean | null;
    readonly sourceMask?: string | null;
    readonly track?: string | null;
    readonly via?: | ReadonlyArray<{
        readonly mask?: string | null;
        readonly source: string;
        readonly track: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  MATTE_PRODUCER_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly source: string;
  };
  MEDIA_BUSY: {
    readonly asset?: string | null;
    readonly budget?: number | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly mount?: string | null;
    readonly path?: string | null;
    readonly permits?: number | null;
    readonly reason?: string | null;
    readonly stalled?: number | null;
    readonly waitedMs: number;
  };
  MEDIA_CORRUPT: {
    readonly asset?: string | null;
    readonly at?: unknown;
    readonly backend?: string | null;
    readonly box?: string | null;
    readonly bytes?: number | null;
    readonly check?: string | null;
    readonly chunk?: string | null;
    readonly codec?: string | null;
    readonly declared?: number | null;
    readonly during?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly frame?: number | null;
    readonly frames?: number | null;
    readonly granule?: number | null;
    readonly height?: number | null;
    readonly hresult?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly max?: number | null;
    readonly maxChunks?: number | null;
    readonly maxHeight?: number | null;
    readonly maxWidth?: number | null;
    readonly message?: string | null;
    readonly offset?: number | null;
    readonly padding?: number | null;
    readonly parser?: string | null;
    readonly path?: string | null;
    readonly previous?: number | null;
    readonly priming?: number | null;
    readonly pts?: number | null;
    readonly reason?: string | null;
    readonly refHeight?: number | null;
    readonly refWidth?: number | null;
    readonly sample?: number | null;
    readonly samples?: number | null;
    readonly sequence?: number | null;
    readonly size?: number | null;
    readonly slot?: number | null;
    readonly status?: number | null;
    readonly tiles?: | {
        readonly end: number;
        readonly expected: number;
        readonly start: number;
        readonly total: number;
      }
    | null;
    readonly timescale?: number | null;
    readonly value?: number | null;
    readonly width?: number | null;
  };
  MEDIA_FETCH_FAILED: {
    readonly status: number;
    readonly target: {
      readonly asset?: string | null;
      readonly branch?: string | null;
      readonly file?: string | null;
      readonly key?: string | null;
      readonly projectId?: string | null;
    };
  };
  MEDIA_LIMIT: {
    readonly allowed?: number | null;
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly backend?: string | null;
    readonly budget?: number | null;
    readonly bytes?: number | null;
    readonly cause?: string | null;
    readonly count?: number | null;
    readonly file?: string | null;
    readonly fingerprint?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly height?: number | null;
    readonly inProcessLimit?: boolean | null;
    readonly item?: string | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly limit: string;
    readonly lines?: ReadonlyArray<string> | null;
    readonly mask?: string | null;
    readonly max?: number | null;
    readonly maxBytes?: number | null;
    readonly maxPixels?: number | null;
    readonly maxSide?: number | null;
    readonly message?: string | null;
    readonly needed?: number | null;
    readonly path?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly quad?: number | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly size?: number | null;
    readonly source?: string | null;
    readonly sourceDrawn?: boolean | null;
    readonly sourceMask?: string | null;
    readonly timeline?: string | null;
    readonly track?: string | null;
    readonly value?: number | null;
    readonly via?: | ReadonlyArray<{
        readonly mask?: string | null;
        readonly source: string;
        readonly track: string;
      }>
    | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly what?: string | null;
    readonly width?: number | null;
  };
  MISSING_FROM_FOLDER: {
    readonly [key: string]: unknown;
  };
  MODELS_FETCHING: {
    readonly analyzer: string;
    readonly artifact: string;
    readonly asset: string;
    readonly models: ReadonlyArray<{
      readonly attribution?: string | null;
      readonly bytes: number;
      readonly id: string;
      readonly licence: string;
    }>;
  };
  MODEL_CONTEXT_EXCEEDED: {
    readonly compaction?: string | null;
    readonly providerCode?: unknown;
    readonly status?: number | null;
    readonly tokens?: number | null;
    readonly window?: number | null;
  };
  MODEL_DOWNLOAD_FAILED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly model: string;
    readonly reason: string;
  };
  MODEL_HASH_MISMATCH: {
    readonly asset?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly model: string;
    readonly reason?: string | null;
  };
  MODEL_IN_USE: {
    readonly model: string;
    readonly reason?: string | null;
    readonly stage?: string | null;
  };
  MODEL_LICENCE_REFUSED: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly license: string;
    readonly model: string;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
  };
  MODEL_MISSING: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly models: ReadonlyArray<string>;
  };
  MODEL_UNKNOWN: {
    readonly codexErrorInfo?: string | null;
    readonly harness?: string | null;
    readonly model?: string | null;
    readonly providerCode?: unknown;
    readonly reason?: string | null;
    readonly status?: number | null;
  };
  MODE_FORBIDS: {
    readonly command?: string | null;
    readonly kind?: string | null;
    readonly mode: string;
  };
  MODE_INVALID: {
    readonly ceiling?: string | null;
    readonly mode: string;
    readonly parentMode?: string | null;
    readonly role: string;
  };
  MOUNT_CACHE_UNSAFE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly fsType: string;
    readonly job?: string | null;
    readonly options: ReadonlyArray<string>;
  };
  MOVE_INTO_ITSELF: {
    readonly asset?: string | null;
    readonly at: string;
    readonly baseRev?: number | null;
    readonly end: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly start: string;
    readonly txId?: string | null;
  };
  NAMESPACE_UNCLAIMED: {
    readonly [key: string]: unknown;
  };
  NAME_COLLISION: {
    readonly count: number;
  };
  NAME_TAKEN: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly name: string;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  NAME_UNQUALIFIED: {
    readonly candidates?: ReadonlyArray<string> | null;
    readonly kind: string;
    readonly name?: string | null;
    readonly reason?: "noDefault" | null;
  };
  NEIGHBOURS_GONE: {
    readonly [key: string]: unknown;
  };
  NESTED_CYCLE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly depth?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly maxDepth: number;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly timeline?: string | null;
    readonly timelines?: ReadonlyArray<string> | null;
    readonly txId?: string | null;
  };
  NESTED_TOO_LARGE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly max: number;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly timelines: ReadonlyArray<string>;
    readonly txId?: string | null;
  };
  NEWER_FORMAT: {
    readonly asset?: string | null;
    readonly branch?: string | null;
    readonly class?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind: string;
    readonly line?: number | null;
    readonly minSchemaVersion?: number | null;
    readonly recordKind?: string | null;
    readonly schemaVersion?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sinceRev?: number | null;
    readonly sinceSeq?: number | null;
    readonly supported: number;
    readonly txId?: string | null;
  };
  NOTHING_TO_REDO: {
    readonly asset?: string | null;
    readonly author: string;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly partial?: boolean | null;
    readonly reason?: string | null;
    readonly redoFailed?: | ReadonlyArray<{
        readonly branch: string;
        readonly code: string;
      }>
    | null;
    readonly redone?: ReadonlyArray<string> | null;
    readonly sessionId?: string | null;
    readonly stack?: string | null;
    readonly toRun?: number | null;
    readonly undo?: string | null;
    readonly undoAuthor?: string | null;
    readonly undone?: ReadonlyArray<string> | null;
  };
  NOTHING_TO_UNDO: {
    readonly asset?: string | null;
    readonly author: string;
    readonly branch: string;
    readonly checkpointSeq?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly partial?: boolean | null;
    readonly redoFailed?: | ReadonlyArray<{
        readonly branch: string;
        readonly code: string;
      }>
    | null;
    readonly redone?: ReadonlyArray<string> | null;
    readonly sessionId?: string | null;
    readonly stack?: string | null;
    readonly toRun?: number | null;
    readonly undone?: ReadonlyArray<string> | null;
  };
  NOT_ADJACENT: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly between?: ReadonlyArray<string> | null;
    readonly edge?: string | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly neighbour?: string | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track?: string | null;
    readonly txId?: string | null;
    readonly with?: string | null;
  };
  NOT_A_PROJECT_DB: {
    readonly applicationId?: number | null;
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly minReaderVersion?: string | null;
    readonly path: string;
    readonly reason?: string | null;
    readonly userVersion?: number | null;
  };
  NOT_FOUND: {
    readonly alternatives?: ReadonlyArray<string> | null;
    readonly alternativesTotal?: number | null;
    readonly asset?: string | null;
    readonly available?: ReadonlyArray<string> | null;
    readonly baseRev?: number | null;
    readonly branch?: string | null;
    readonly didYouMean?: ReadonlyArray<string> | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly fromNode?: string | null;
    readonly group?: string | null;
    readonly id?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly known?: ReadonlyArray<string> | null;
    readonly line?: number | null;
    readonly name?: string | null;
    readonly opIndex?: number | null;
    readonly path?: string | null;
    readonly placeholder?: string | null;
    readonly ref?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly sessionId?: string | null;
    readonly source?: string | null;
    readonly target?: | {
        readonly asset?: string | null;
        readonly branch?: string | null;
        readonly file?: string | null;
        readonly key?: string | null;
        readonly projectId?: string | null;
      }
    | null;
    readonly template?: string | null;
    readonly txId?: string | null;
  };
  ORIGINALS_MISSING: {
    readonly asset?: string | null;
    readonly assets?: | ReadonlyArray<{
        readonly asset: string;
        readonly proxy?: boolean | null;
        readonly reason: string;
      }>
    | null;
    readonly at?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly message?: string | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason?: string | null;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly root?: unknown;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
  };
  ORIGIN_REFUSED: {
    readonly [key: string]: unknown;
  };
  OVERWRITE_SPLITS_ITEM: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly end: string;
    readonly fix?: string | null;
    readonly from: string;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly start: string;
    readonly to: string;
    readonly txId?: string | null;
  };
  PACKAGE_TOO_LARGE: {
    readonly got: number;
    readonly limit: number;
    readonly reason: string;
  };
  PACKAGE_UNSAFE: {
    readonly entry?: string | null;
    readonly reason: string;
  };
  PAIRING_EXPIRED: {
    readonly [key: string]: unknown;
  };
  PAIRING_RATE_LIMITED: {
    readonly reason?: string | null;
    readonly retryAfterS?: number | null;
  };
  PAIRING_REJECTED: {
    readonly [key: string]: unknown;
  };
  PAIRING_USED: {
    readonly [key: string]: unknown;
  };
  PARAM_ANIMATED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly keyframes: number;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path: string;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  PARAM_NOT_ANIMATABLE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path: string;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  PARAM_TYPE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly expected: string;
    readonly fix?: string | null;
    readonly got?: string | null;
    readonly input?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly kinds?: ReadonlyArray<string> | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path: string;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly specOnly?: boolean | null;
    readonly txId?: string | null;
  };
  PARAM_UNKNOWN: {
    readonly alternatives?: ReadonlyArray<string> | null;
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly effects?: ReadonlyArray<string> | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly path: string;
    readonly reason?: string | null;
    readonly scope?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly specOnly?: boolean | null;
    readonly txId?: string | null;
  };
  PATH_AMBIGUOUS: {
    readonly dirIds?: ReadonlyArray<number> | null;
    readonly fileIds?: ReadonlyArray<number> | null;
    readonly library?: string | null;
  };
  PATH_NOT_ALLOWED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly index?: number | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly root?: string | null;
    readonly tag?: string | null;
    readonly tried?: number | null;
    readonly why?: string | null;
  };
  PENDING_DROPPED: {
    readonly cause?: string | null;
    readonly reason: string;
  };
  PENDING_FULL: {
    readonly have: number;
    readonly limit: number;
    readonly what: "transactions" | "bytes" | "records" | "overlays";
  };
  PIPE_BUSY: {
    readonly [key: string]: unknown;
  };
  PIPE_NOT_FOUND: {
    readonly [key: string]: unknown;
  };
  PIPE_SQUATTED: {
    readonly cause?: string | null;
    readonly pipe: string;
  };
  PIPE_UNSUPPORTED: {
    readonly pipe: string;
  };
  PLAN_EXPIRED: {
    readonly expiresAt?: number | null;
    readonly reason: string;
  };
  PLAN_MISMATCH: {
    readonly actual?: unknown;
    readonly asset?: string | null;
    readonly assets?: ReadonlyArray<string> | null;
    readonly at?: string | null;
    readonly audio?: unknown;
    readonly audioClass?: string | null;
    readonly audioDecoder?: string | null;
    readonly backend?: string | null;
    readonly checkVersion?: number | null;
    readonly decoderClass?: string | null;
    readonly entry?: string | null;
    readonly expected?: unknown;
    readonly face?: number | null;
    readonly field?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly font?: string | null;
    readonly found?: unknown;
    readonly frame?: number | null;
    readonly got?: string | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly layout?: string | null;
    readonly limit?: string | null;
    readonly max?: number | null;
    readonly plan?: unknown;
    readonly planned?: number | null;
    readonly pool?: string | null;
    readonly reason: string;
    readonly retryable?: boolean | null;
    readonly rule?: string | null;
    readonly shaped?: unknown;
    readonly stale?: string | null;
    readonly table?: number | null;
    readonly value?: number | null;
    readonly want?: string | null;
    readonly what?: string | null;
    readonly word?: number | null;
    readonly words?: unknown;
    readonly workerCheckVersion?: number | null;
  };
  PLUGINS_UNCONFINED: {
    readonly enabled?: number | null;
    readonly os: string;
    readonly profile: string;
    readonly reason: string;
  };
  PLUGIN_ALREADY_INSTALLED: {
    readonly id?: string | null;
    readonly installed?: string | null;
    readonly reason?: string | null;
    readonly version?: string | null;
  };
  PLUGIN_AUTHORITY_RETIRED: {
    readonly retryable: boolean;
  };
  PLUGIN_BUNDLED: {
    readonly id: string;
  };
  PLUGIN_BUNDLED_MISMATCH: {
    readonly id?: string | null;
    readonly reason?: string | null;
    readonly version?: string | null;
  };
  PLUGIN_COMMAND_ARGS: {
    readonly [key: string]: unknown;
  };
  PLUGIN_COMMAND_FAILED: {
    readonly [key: string]: unknown;
  };
  PLUGIN_COMMAND_RENAMED: {
    readonly changes: ReadonlyArray<{
      readonly command: string;
      readonly name: string;
      readonly reason: "dropped" | "retiredEarly" | "revived" | "noAlias" | "removedEarly" | "notRemoved";
    }>;
    readonly from: string;
    readonly id: string;
    readonly version: string;
  };
  PLUGIN_COMMAND_REPOINTED: {
    readonly id: string;
    readonly names: ReadonlyArray<{
      readonly command: string;
      readonly name: string;
      readonly was: string;
    }>;
    readonly version?: string | null;
  };
  PLUGIN_CONTRIBUTION_UNSUPPORTED: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly feature?: string | null;
    readonly hostApi?: string | null;
    readonly kind: string;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
  };
  PLUGIN_CRASHED: {
    readonly abandoned?: boolean | null;
    readonly asset?: string | null;
    readonly cause: string;
    readonly checkFailed?: string | null;
    readonly crashRuns?: number | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly foreign?: number | null;
    readonly heldFiles?: ReadonlyArray<string> | null;
    readonly isolation?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly killed?: string | null;
    readonly poisoned?: number | null;
    readonly resourceFault?: boolean | null;
    readonly resourceHealthy?: boolean | null;
    readonly sampled?: boolean | null;
    readonly signal?: string | null;
    readonly stderrTail?: string | null;
    readonly used?: number | null;
  };
  PLUGIN_CRASH_LOOP: {
    readonly libraryId?: string | null;
    readonly plugin: string;
    readonly projectId?: string | null;
  };
  PLUGIN_DISABLED: {
    readonly id?: string | null;
    readonly plugin?: string | null;
  };
  PLUGIN_DOWNGRADE_REFUSED: {
    readonly id?: string | null;
    readonly installed?: string | null;
    readonly reason?: string | null;
    readonly version?: string | null;
  };
  PLUGIN_HOST_API: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly host: string;
    readonly missing?: ReadonlyArray<string> | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly wanted: string;
  };
  PLUGIN_HOST_TOO_OLD: {
    readonly id: string;
    readonly keys: ReadonlyArray<string>;
    readonly version: string;
  };
  PLUGIN_MANIFEST_INVALID: {
    readonly admits?: string | null;
    readonly at?: string | null;
    readonly bytes?: number | null;
    readonly class?: string | null;
    readonly column?: number | null;
    readonly command?: string | null;
    readonly count?: number | null;
    readonly dir?: string | null;
    readonly entry?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly event?: string | null;
    readonly feature?: string | null;
    readonly features?: ReadonlyArray<string> | null;
    readonly field?: string | null;
    readonly file?: string | null;
    readonly geometry?: string | null;
    readonly hook?: string | null;
    readonly id?: string | null;
    readonly key?: string | null;
    readonly kind?: string | null;
    readonly kinds?: ReadonlyArray<string> | null;
    readonly license?: string | null;
    readonly line?: number | null;
    readonly max?: number | null;
    readonly mediaType?: string | null;
    readonly method?: string | null;
    readonly model?: string | null;
    readonly name?: string | null;
    readonly needs?: string | null;
    readonly origins?: ReadonlyArray<string> | null;
    readonly owner?: string | null;
    readonly param?: string | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly pointer?: string | null;
    readonly problem?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly reason?: string | null;
    readonly rule?: string | null;
    readonly sha256?: string | null;
    readonly shape?: string | null;
    readonly slot?: string | null;
    readonly source?: unknown;
    readonly surface?: string | null;
    readonly target?: string | null;
    readonly value?: string | null;
    readonly version?: string | null;
    readonly zone?: string | null;
  };
  PLUGIN_NODE_VERSION: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly node: string;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly wanted: string;
  };
  PLUGIN_NOT_ENABLED_FOR_PROJECT: {
    readonly by: "server" | "managed" | "profile" | "projectFile" | "person";
    readonly kind?: string | null;
    readonly plugin: string;
    readonly projectId?: string | null;
  };
  PLUGIN_NOT_FOUND: {
    readonly asset?: string | null;
    readonly available?: ReadonlyArray<string> | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly installed?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly reason?: string | null;
    readonly registryId?: string | null;
    readonly target?: string | null;
    readonly version?: string | null;
  };
  PLUGIN_NOT_INSTALLED: {
    readonly id?: string | null;
    readonly reason?: string | null;
  };
  PLUGIN_OUTPUT_INVALID: {
    readonly [key: string]: unknown;
  };
  PLUGIN_PERMISSION_DENIED: {
    readonly [key: string]: unknown;
  };
  PLUGIN_PLATFORM: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly platform: string;
    readonly platforms?: ReadonlyArray<string> | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
  };
  PLUGIN_PROTOCOL: {
    readonly [key: string]: unknown;
  };
  PLUGIN_REVOKED: {
    readonly id?: string | null;
    readonly plugin?: string | null;
    readonly version?: string | null;
  };
  PLUGIN_RUNTIME_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly exec?: string | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly method?: string | null;
    readonly need?: string | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly reason?: string | null;
    readonly runtime?: string | null;
  };
  PLUGIN_TIMEOUT: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly exitCode?: number | null;
    readonly hook?: string | null;
    readonly job?: string | null;
    readonly limitMs?: number | null;
    readonly name?: string | null;
    readonly reason?: string | null;
    readonly signal?: string | null;
    readonly surface?: string | null;
    readonly timeoutS?: number | null;
  };
  PLUGIN_TX_INVALID: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly op?: number | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly reason?: string | null;
  };
  POISON_ITEM: {
    readonly asset?: string | null;
    readonly cause: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
  };
  POLICY_BUSY: {
    readonly projectId: string;
    readonly waitedMs: number;
  };
  PREVIEW_SESSION_CLOSED: {
    readonly [key: string]: unknown;
  };
  PREVIEW_STALLED: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly millis: number;
    readonly reason?: string | null;
    readonly what: string;
  };
  PREVIEW_UNSUPPORTED: {
    readonly missing: ReadonlyArray<string>;
  };
  PRICING_UNKNOWN: {
    readonly harness?: string | null;
    readonly model: string;
    readonly provider: string;
    readonly reason?: string | null;
    readonly tier?: string | null;
  };
  PRIVATE_FILE_UNSAFE: {
    readonly path: string;
    readonly problems: ReadonlyArray<string>;
  };
  PROFILE_CHANGED: {
    readonly id: string;
    readonly layer: "kernel" | "bundled" | "plugin" | "server" | "user" | "folder" | "project" | "local" | "managed";
  };
  PROFILE_UNKNOWN: {
    readonly id: string;
  };
  PROJECT_COPY: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly original: string;
    readonly path: string;
    readonly projectId: string;
  };
  PROJECT_DB_MISMATCH: {
    readonly asset?: string | null;
    readonly dbProjectId: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly projectId: string;
  };
  PROJECT_DB_MISSING: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly projectId: string;
  };
  PROJECT_DIR_UNWRITABLE: {
    readonly asset?: string | null;
    readonly branch?: string | null;
    readonly error?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly root?: string | null;
  };
  PROJECT_EXISTS: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly name?: string | null;
    readonly path?: string | null;
    readonly root?: string | null;
  };
  PROJECT_FILE_CONFLICT: {
    readonly [key: string]: unknown;
  };
  PROJECT_HOOKS_UNTRUSTED: {
    readonly projectId: string;
    readonly reason?: string | null;
    readonly status: string;
  };
  PROJECT_INVALID: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
  };
  PROJECT_NOT_FOUND: {
    readonly asset?: string | null;
    readonly cwd?: string | null;
    readonly dir?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
    readonly projectId?: string | null;
    readonly reason?: string | null;
  };
  PROJECT_ORIGINAL_UNREACHABLE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly original: string;
    readonly originalMount?: string | null;
    readonly originalMountNetwork?: boolean | null;
    readonly originalParentReachable: boolean;
    readonly path: string;
    readonly projectId: string;
  };
  PROJECT_READ_ONLY: {
    readonly asset?: string | null;
    readonly branch?: string | null;
    readonly branches?: ReadonlyArray<string> | null;
    readonly cause?: string | null;
    readonly fix?: string | null;
    readonly holder?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly projectId?: string | null;
    readonly reason?: string | null;
    readonly retryAfterMs?: number | null;
    readonly scope?: string | null;
    readonly seedBranch?: string | null;
    readonly seedRebuildFailed?: string | null;
  };
  PROTOCOL_ERROR: {
    readonly endpoint?: string | null;
    readonly frame?: unknown;
    readonly max?: number | null;
    readonly txId?: string | null;
  };
  PROTOCOL_MISMATCH: {
    readonly client?: number | null;
    readonly clientRange?: | {
        readonly max: number;
        readonly min: number;
      }
    | null;
    readonly endpoint?: string | null;
    readonly infoFile?: string | null;
    readonly server?: number | null;
    readonly serverRange?: | {
        readonly max: number;
        readonly min: number;
      }
    | null;
  };
  PROVIDER_ACCOUNT_CHANGED: {
    readonly accountHash?: string | null;
    readonly cause?: string | null;
    readonly harness?: string | null;
    readonly reason?: string | null;
  };
  PROVIDER_AMBIGUOUS: {
    readonly candidates: ReadonlyArray<string>;
    readonly capability: string;
  };
  PROVIDER_AUTH: {
    readonly authMethod?: string | null;
    readonly codexErrorInfo?: string | null;
    readonly harness?: string | null;
    readonly provider?: string | null;
    readonly providerCode?: unknown;
    readonly reason?: string | null;
    readonly sessionId?: string | null;
    readonly status?: number | null;
    readonly subtype?: string | null;
    readonly terminalReason?: string | null;
  };
  PROVIDER_EXITED: {
    readonly code?: number | null;
    readonly detail?: string | null;
    readonly harness?: string | null;
    readonly instance?: string | null;
    readonly method?: string | null;
    readonly reason?: string | null;
    readonly signal?: string | null;
    readonly threadId?: string | null;
  };
  PROVIDER_OVERLOADED: {
    readonly cause?: string | null;
    readonly codexErrorInfo?: string | null;
    readonly harness?: string | null;
    readonly idleMs?: number | null;
    readonly providerCode?: unknown;
    readonly status?: number | null;
    readonly subtype?: string | null;
    readonly terminalReason?: string | null;
  };
  PROVIDER_PROTOCOL: {
    readonly error?: string | null;
    readonly exitCode?: number | null;
    readonly got?: string | null;
    readonly harness?: string | null;
    readonly id?: unknown;
    readonly issue?: string | null;
    readonly keys?: ReadonlyArray<string> | null;
    readonly kind?: string | null;
    readonly length?: number | null;
    readonly max?: number | null;
    readonly maxBytes?: number | null;
    readonly method?: string | null;
    readonly providerCode?: unknown;
    readonly reason?: string | null;
    readonly requestId?: unknown;
    readonly rpcError?: unknown;
    readonly sessionId?: string | null;
    readonly status?: number | null;
    readonly step?: string | null;
    readonly timeoutMs?: number | null;
    readonly tool?: string | null;
    readonly turnStatus?: string | null;
    readonly type?: string | null;
    readonly what?: string | null;
    readonly why?: string | null;
  };
  PROVIDER_RATE_LIMITED: {
    readonly codexErrorInfo?: string | null;
    readonly harness?: string | null;
    readonly providerCode?: unknown;
    readonly retryAfterMs?: number | null;
    readonly status?: number | null;
    readonly subtype?: string | null;
    readonly terminalReason?: string | null;
  };
  PROVIDER_UNAVAILABLE: {
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly codexErrorInfo?: string | null;
    readonly count?: number | null;
    readonly exitCode?: number | null;
    readonly files?: | ReadonlyArray<{
        readonly count: number;
        readonly failed?: string | null;
        readonly in: string;
        readonly path: string;
      }>
    | null;
    readonly folder?: string | null;
    readonly gitBash?: string | null;
    readonly harness?: string | null;
    readonly instance?: string | null;
    readonly name?: string | null;
    readonly preset?: string | null;
    readonly protocol?: string | null;
    readonly provider?: string | null;
    readonly reason?: string | null;
    readonly reported?: string | null;
    readonly status?: number | null;
    readonly subtype?: string | null;
    readonly syscall?: string | null;
    readonly terminalReason?: string | null;
    readonly version?: string | null;
  };
  PROVIDER_VERSION: {
    readonly approvalPolicy?: string | null;
    readonly approvalsReviewer?: string | null;
    readonly changed?: ReadonlyArray<string> | null;
    readonly code?: number | null;
    readonly cost?: number | null;
    readonly floor?: string | null;
    readonly got?: string | null;
    readonly harness?: string | null;
    readonly item?: string | null;
    readonly kind?: string | null;
    readonly missing?: string | null;
    readonly mode?: string | null;
    readonly name?: string | null;
    readonly path?: string | null;
    readonly pinned?: string | null;
    readonly reason?: string | null;
    readonly rpcError?: string | null;
    readonly sandbox?: string | null;
    readonly signal?: string | null;
    readonly status?: string | null;
    readonly timeoutMs?: number | null;
    readonly userAgent?: string | null;
    readonly version?: string | null;
  };
  PROXY_UNAVAILABLE: {
    readonly asset: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly tier: string;
  };
  QUARANTINE: {
    readonly [key: string]: unknown;
  };
  REBUILD_CANCELLED: {
    readonly [key: string]: unknown;
  };
  REBUILD_DEFERRED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly importError: unknown;
    readonly job?: string | null;
    readonly path?: string | null;
    readonly problem?: string | null;
    readonly projectId?: string | null;
  };
  REBUILD_WOULD_LOSE: {
    readonly asset?: string | null;
    readonly exportedThrough: number;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly missing: number;
    readonly rebuiltThrough: number;
  };
  RECORD_TOO_LARGE: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly bytes: number;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: number;
    readonly seq: number;
    readonly txId: string;
  };
  REGISTRY_AMBIGUOUS: {
    readonly id: string;
    readonly reason?: string | null;
    readonly registries?: ReadonlyArray<string> | null;
    readonly registry?: string | null;
  };
  REGISTRY_EXISTS: {
    readonly id?: string | null;
  };
  REGISTRY_INVALID: {
    readonly field?: string | null;
    readonly id?: string | null;
    readonly max?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly role?: string | null;
    readonly target?: string | null;
  };
  REGISTRY_NOT_FOUND: {
    readonly id: string;
  };
  REGISTRY_STALE: {
    readonly days: number;
    readonly maxStaleDays?: number | null;
    readonly plugin?: string | null;
    readonly registry?: string | null;
    readonly role?: string | null;
  };
  REGISTRY_UNREACHABLE: {
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly role?: string | null;
  };
  REGISTRY_UNTRUSTED: {
    readonly expected: string;
    readonly got: string;
  };
  REPLAY_FAILED: {
    readonly asset?: string | null;
    readonly branch?: string | null;
    readonly cause?: unknown;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly recordBranch?: string | null;
    readonly recordSeq?: number | null;
    readonly recordTxId?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId: string;
  };
  RESOURCE_STUCK: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly pool?: string | null;
    readonly reason?: string | null;
    readonly waitedMs?: number | null;
  };
  RESULT_TOO_LARGE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  REVIEW_CLOSED: {
    readonly itemId: string;
    readonly state: string;
  };
  REVIEW_HAS_CONFLICTS: {
    readonly conflicts: unknown;
    readonly itemId: string;
  };
  REVIEW_LIMIT: {
    readonly itemId?: string | null;
    readonly max: number;
    readonly projectId?: string | null;
    readonly reason?: string | null;
  };
  REVIEW_NOT_FOUND: {
    readonly itemId?: string | null;
  };
  REVIEW_STALE: {
    readonly itemId?: string | null;
    readonly plan?: unknown;
    readonly reason?: string | null;
    readonly snapshot?: unknown;
    readonly source?: string | null;
    readonly stale?: boolean | null;
    readonly target?: string | null;
    readonly txId?: string | null;
    readonly txIds?: ReadonlyArray<string> | null;
  };
  REVIEW_UNDECIDED: {
    readonly itemId: string;
    readonly pending: number;
    readonly reason?: string | null;
  };
  REV_GAP: {
    readonly got: number;
    readonly have: number;
  };
  REV_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly head: number;
    readonly job?: string | null;
    readonly reason: string;
    readonly rev: number;
  };
  REWOUND: {
    readonly [key: string]: unknown;
  };
  ROLE_INVALID: {
    readonly field: string;
    readonly file: string;
    readonly reason: string;
  };
  ROLE_UNKNOWN: {
    readonly parentRole?: string | null;
    readonly role: string;
    readonly roles: ReadonlyArray<string>;
  };
  ROLLBACK_INCOMPLETE: {
    readonly failed: ReadonlyArray<string>;
    readonly session: string;
  };
  ROOT_DROP_SUSPECT: {
    readonly gone?: number | null;
    readonly live?: number | null;
  };
  ROOT_EMPTY_SUSPECT: {
    readonly [key: string]: unknown;
  };
  ROOT_TIMEOUT: {
    readonly [key: string]: unknown;
  };
  ROOT_UNMOUNTED: {
    readonly asset?: string | null;
    readonly dir?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  ROOT_UNREACHABLE: {
    readonly [key: string]: unknown;
  };
  ROOT_VOLUME_CHANGED: {
    readonly asset?: string | null;
    readonly dir?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  RULE_DENIED: {
    readonly command?: string | null;
    readonly layer?: string | null;
    readonly matchedAs?: string | null;
    readonly reason?: string | null;
    readonly rule?: string | null;
    readonly source?: string | null;
  };
  SALVAGE_INCOMPLETE: {
    readonly [key: string]: unknown;
  };
  SANDBOX_DISABLED: {
    readonly cliHome?: string | null;
    readonly os: string;
    readonly profile: string;
    readonly question?: string | null;
    readonly reason: string;
    readonly sandbox?: string | null;
  };
  SANDBOX_ENV: {
    readonly name: string;
    readonly reason?: string | null;
    readonly sessionId?: string | null;
  };
  SANDBOX_NETWORK_UNFILTERED: {
    readonly error?: string | null;
    readonly os: string;
    readonly reason: "filterMissing" | "statusUnreadable";
  };
  SANDBOX_SOCKETS_EXPOSED: {
    readonly [key: string]: unknown;
  };
  SANDBOX_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly enabled?: number | null;
    readonly error?: string | null;
    readonly exit?: number | null;
    readonly fix?: string | null;
    readonly harness?: string | null;
    readonly installed?: boolean | null;
    readonly job?: string | null;
    readonly need?: string | null;
    readonly os?: string | null;
    readonly profile?: string | null;
    readonly program?: string | null;
    readonly reason?: string | null;
    readonly sandbox?: string | null;
    readonly sessionId?: string | null;
    readonly status?: string | null;
    readonly stderr?: string | null;
    readonly step?: string | null;
  };
  SAVED_PROMPT_UNKNOWN: {
    readonly name: string;
    readonly prompts: ReadonlyArray<string>;
  };
  SCHEMA_VERSION: {
    readonly actual?: number | null;
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly expected?: number | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly op?: string | null;
    readonly opIndex?: number | null;
    readonly path?: string | null;
    readonly reason?: string | null;
    readonly schemaVersion?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly supported?: number | null;
    readonly txId?: unknown;
  };
  SCOPE_DENIED: {
    readonly allowed?: ReadonlyArray<string> | null;
    readonly principal?: string | null;
    readonly reason?: string | null;
    readonly scopes?: ReadonlyArray<string> | null;
    readonly statusReason?: string | null;
    readonly tag?: string | null;
  };
  SEARCH_QUERY_INVALID: {
    readonly maxChars: number;
    readonly maxTerms: number;
  };
  SECRETS_FILE_STORE: {
    readonly reason: string;
    readonly wrapped: boolean;
  };
  SECRETS_KEYCHAIN_UNAVAILABLE: {
    readonly reason: string;
  };
  SECRETS_KEY_INVALID: {
    readonly reason: string;
  };
  SECRET_CORRUPT: {
    readonly id?: string | null;
    readonly name?: string | null;
    readonly reason?: string | null;
  };
  SECRET_INVALID: {
    readonly field: string;
  };
  SECRET_MISSING: {
    readonly [key: string]: unknown;
  };
  SECRET_NOT_FOUND: {
    readonly id: string;
  };
  SECRET_STORE_BUSY: {
    readonly [key: string]: unknown;
  };
  SECRET_STORE_UNAVAILABLE: {
    readonly kind?: string | null;
    readonly platform?: string | null;
    readonly reason?: string | null;
    readonly what?: string | null;
  };
  SECRET_STORE_UNSAFE: {
    readonly problems?: ReadonlyArray<string> | null;
    readonly what: string;
  };
  SEED_DIFFERS: {
    readonly asset?: string | null;
    readonly compactionWaits: boolean;
    readonly discarded?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly readOnly: ReadonlyArray<string>;
    readonly rebuild?: string | null;
    readonly rebuildFailed?: string | null;
    readonly seqs: unknown;
  };
  SEED_PARTIAL: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly seqs: unknown;
    readonly supersedeWaits: boolean;
  };
  SEED_UNCOMPARED: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly compactionWaits: boolean;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly replayFailed: string;
    readonly seqs: unknown;
  };
  SEGMENTS_MISSING: {
    readonly [key: string]: unknown;
  };
  SEGMENT_COLLISION: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly path: string;
    readonly reason: string;
  };
  SERVER_DATA_NOT_LOCAL: {
    readonly asset?: string | null;
    readonly filesystem: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly override: string;
    readonly path: string;
    readonly resolved: string;
  };
  SERVER_DATA_UNSAFE: {
    readonly cause?: string | null;
    readonly path?: string | null;
    readonly problems?: ReadonlyArray<string> | null;
  };
  SERVER_ID_RENEWED: {
    readonly [key: string]: unknown;
  };
  SERVER_ID_SHARED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly tag: string;
  };
  SERVER_RUNNING: {
    readonly path?: string | null;
  };
  SERVER_SHUTTING_DOWN: {
    readonly [key: string]: unknown;
  };
  SERVER_START_FAILED: {
    readonly cause?: string | null;
    readonly path?: string | null;
    readonly pipe?: string | null;
  };
  SERVER_TIMEOUT: {
    readonly asset?: string | null;
    readonly deadline?: number | null;
    readonly detail?: unknown;
    readonly endpoint?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly key?: string | null;
    readonly tag?: string | null;
    readonly timeoutMs?: number | null;
    readonly txId?: string | null;
    readonly waitedMs?: number | null;
  };
  SERVER_TOO_OLD: {
    readonly clientSchema: number;
    readonly serverSchema: number;
  };
  SERVER_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly detail?: unknown;
    readonly endpoint?: string | null;
    readonly env?: string | null;
    readonly feature?: string | null;
    readonly fix?: string | null;
    readonly infoFile?: string | null;
    readonly job?: string | null;
    readonly mode?: string | null;
    readonly operation?: string | null;
    readonly reason?: string | null;
    readonly serverData?: string | null;
    readonly txId?: string | null;
  };
  SERVER_UNTRUSTED: {
    readonly endpoint?: string | null;
    readonly reason?: string | null;
  };
  SESSION_BUSY: {
    readonly children?: ReadonlyArray<string> | null;
    readonly instance?: string | null;
    readonly reason?: string | null;
    readonly status?: string | null;
  };
  SESSION_ENDED: {
    readonly sessionId?: string | null;
    readonly status?: string | null;
  };
  SESSION_INTERRUPTED: {
    readonly harness?: string | null;
    readonly httpStatus?: number | null;
    readonly instance?: string | null;
    readonly reason?: string | null;
    readonly runId?: string | null;
    readonly sessionId?: string | null;
    readonly status?: string | null;
    readonly subtype?: string | null;
    readonly terminalReason?: string | null;
  };
  SESSION_NOT_FOUND: {
    readonly sessionId?: string | null;
  };
  SETTINGS_INVALID: {
    readonly file?: string | null;
    readonly key?: string | null;
    readonly reason?: string | null;
  };
  SETTINGS_WRITE_FAILED: {
    readonly cause?: string | null;
    readonly file: string;
  };
  SHM_REFUSED: {
    readonly asset?: string | null;
    readonly cap?: number | null;
    readonly cause?: string | null;
    readonly cleanup?: string | null;
    readonly file: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly producer?: string | null;
    readonly reason: string;
    readonly size?: number | null;
  };
  SLIDE_BLOCKED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly delta: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  SLOT_UNKNOWN: {
    readonly asset: string;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly slot: string;
    readonly slots: ReadonlyArray<string>;
    readonly txId?: string | null;
  };
  SOCKET_PATH_TOO_LONG: {
    readonly bytes: number;
    readonly max: number;
    readonly path: string;
  };
  SOURCE_OUT_OF_RANGE: {
    readonly asset?: string | null;
    readonly at: string;
    readonly fix?: string | null;
    readonly item: string;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly time: string;
  };
  SPLIT_BRAIN_SUSPECTED: {
    readonly [key: string]: unknown;
  };
  SRT_EMPTY_CUE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line: number;
  };
  SRT_INVALID: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly path?: string | null;
  };
  SRT_OVERLAP_TRIMMED: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line: number;
  };
  SRT_SHORT_CUE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line: number;
  };
  STAGE_HELD: {
    readonly reason: string;
    readonly stage: string;
  };
  STORAGE_OVERRIDE: {
    readonly [key: string]: unknown;
  };
  STYLE_IN_USE: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly style: string;
    readonly txId?: string | null;
  };
  SVG_INVALID: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly fingerprint?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly reason: string;
  };
  SVG_UNCHECKED: {
    readonly asset?: string | null;
    readonly cause?: string | null;
    readonly fingerprint: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly reason: string;
    readonly retryAfterMs?: number | null;
    readonly retryable?: boolean | null;
  };
  SVG_UNSAFE: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly fingerprint?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly reason: string;
  };
  SYNC_ARRIVING: {
    readonly [key: string]: unknown;
  };
  TEMPLATE_INVALID: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly fingerprint?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly asset?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly item?: string | null;
        readonly kind?: string | null;
        readonly mask?: string | null;
        readonly reason?: string | null;
        readonly source?: string | null;
        readonly track?: string | null;
        readonly transition?: string | null;
        readonly transitionKind?: string | null;
        readonly via?: | ReadonlyArray<{
            readonly mask?: string | null;
            readonly source: string;
            readonly track: string;
          }>
        | null;
      }>
    | null;
    readonly job?: string | null;
    readonly lines?: ReadonlyArray<string> | null;
    readonly picked?: | {
        readonly aspect: string;
        readonly reason: string;
        readonly template: string;
        readonly wanted: string;
        readonly why: string;
      }
    | null;
    readonly reason: string;
    readonly refusals?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly result?: number | null;
    readonly side?: number | null;
    readonly slot?: string | null;
    readonly warnings?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details?: unknown;
        readonly fix?: string | null;
        readonly message: string;
      }>
    | null;
    readonly why?: string | null;
  };
  TEMPLATE_UNCHECKED: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly cause?: string | null;
    readonly fingerprint: string;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly reason: string;
    readonly retryable?: boolean | null;
    readonly side?: number | null;
  };
  TEST_FAIL: {
    readonly [key: string]: unknown;
  };
  TEST_FAULT: {
    readonly [key: string]: unknown;
  };
  THIRD_PARTY_CODE_NOT_ACCEPTED: {
    readonly confined: boolean;
  };
  TICKET_INVALID: {
    readonly [key: string]: unknown;
  };
  TICKET_LIMIT: {
    readonly reason: string;
  };
  TIMELINE_NESTED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly timeline: string;
    readonly txId?: string | null;
  };
  TIMELINE_NOT_EMPTY: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly timeline: string;
    readonly txId?: string | null;
  };
  TIME_OVERFLOW: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly field?: string | null;
    readonly fix?: string | null;
    readonly input?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  TLS_FILES_INVALID: {
    readonly reason: string;
  };
  TLS_PIN_MISMATCH: {
    readonly [key: string]: unknown;
  };
  TOKEN_EXPIRED: {
    readonly [key: string]: unknown;
  };
  TOKEN_RATE_LIMITED: {
    readonly retryAfterS: number;
  };
  TOOL_NAME_COLLISION: {
    readonly names: ReadonlyArray<string>;
    readonly toolName: string;
  };
  TOOL_TIMEOUT: {
    readonly timeoutMs: number;
  };
  TOO_MANY_PLANS: {
    readonly limit: number;
  };
  TOO_MANY_SUGGESTIONS: {
    readonly limit: number;
  };
  TOO_MANY_WATCHES: {
    readonly limit: number;
    readonly waits?: number | null;
  };
  TRACK_KIND_MISMATCH: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly reason?: string | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly trackKind: string;
    readonly txId?: string | null;
  };
  TRACK_LOCKED: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  TRACK_NOT_EMPTY: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly items: ReadonlyArray<string>;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly txId?: string | null;
  };
  TRANSIENT_TOO_LARGE: {
    readonly have: number;
    readonly limit: number;
    readonly what: "ops" | "bytes";
  };
  TRANSITION_EXISTS: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly between: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly transition: string;
    readonly txId?: string | null;
  };
  TRANSITION_INVALID: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly between: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly track: string;
    readonly transition: string;
    readonly txId?: string | null;
  };
  TRANSITION_NO_HANDLES: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly have: string;
    readonly item: string;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly need: string;
    readonly opIndex?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly side: string;
    readonly txId?: string | null;
  };
  TUF_DELEGATION: {
    readonly role: string;
    readonly target?: string | null;
  };
  TUF_EXPIRED: {
    readonly days?: number | null;
    readonly maxStaleDays?: number | null;
    readonly role: string;
  };
  TUF_ROLLBACK: {
    readonly got?: number | null;
    readonly reason?: string | null;
    readonly role: string;
    readonly trusted?: number | null;
  };
  TUF_SIGNATURE: {
    readonly role: string;
  };
  TUF_TARGET_MISMATCH: {
    readonly reason: string;
    readonly role?: string | null;
    readonly target?: string | null;
  };
  TUF_THRESHOLD: {
    readonly role: string;
    readonly threshold: number;
    readonly valid: number;
  };
  TX_SET_ASIDE: {
    readonly asset?: string | null;
    readonly branch: string;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly origin: string;
    readonly reason: string;
    readonly txId: string;
  };
  TX_TOO_LARGE: {
    readonly asset?: string | null;
    readonly bytes: number;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly limit: number;
    readonly line?: number | null;
    readonly txId: string;
  };
  UI_ACTION_REF_INVALID: {
    readonly field?: ("connection" | "command" | "target") | null;
    readonly reason: "missing" | "unknown" | "ended" | "mismatch";
  };
  UI_AGENT_PARITY: {
    readonly command: string;
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly surface: string;
  };
  UI_CONFIRMATION_INVALID: {
    readonly reason: "expired" | "unknown" | "mismatch";
  };
  UI_CONFIRMATION_REQUIRED: {
    readonly args: unknown;
    readonly command: string;
    readonly origin: "person" | "agent";
    readonly plugin: string;
    readonly title: string;
    readonly token: string;
    readonly via: string;
  };
  UI_INPUT_INVALID: {
    readonly name: string;
    readonly problems: ReadonlyArray<{
      readonly message: string;
      readonly path: string;
      readonly reason: string;
    }>;
  };
  UI_LABEL_MISSING: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly surface: string;
  };
  UI_RATE_LIMITED: {
    readonly method: string;
    readonly plugin: string;
    readonly retryAfterMs: number;
  };
  UI_SPACE_UNKNOWN: {
    readonly dir?: string | null;
    readonly errors?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly path?: string | null;
    readonly plugin?: string | null;
    readonly problems?: | ReadonlyArray<{
        readonly class?: string | null;
        readonly code: string;
        readonly details: unknown;
        readonly message: string;
      }>
    | null;
    readonly space: string;
  };
  UI_STATE_INVALID: {
    readonly plugin: string;
    readonly problems: ReadonlyArray<{
      readonly message: string;
      readonly path: string;
      readonly reason: string;
    }>;
    readonly surface: string;
  };
  UI_SURFACE_UNKNOWN: {
    readonly plugin: string;
    readonly reason?: "notRevealable" | null;
    readonly surface: string;
  };
  UI_TOOL_GESTURE_UNSUPPORTED: {
    readonly gesture: string;
    readonly plugin?: string | null;
    readonly tool: string;
  };
  UNAUTHENTICATED: {
    readonly acl?: unknown;
    readonly endpoint?: string | null;
    readonly mode?: string | null;
    readonly path?: string | null;
    readonly problem?: string | null;
    readonly reason?: string | null;
  };
  UNBOUND_PLACEHOLDER: {
    readonly asset?: string | null;
    readonly baseRev?: number | null;
    readonly fix?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly opIndex?: number | null;
    readonly placeholder: string;
    readonly rev?: number | null;
    readonly segment?: string | null;
    readonly seq?: number | null;
    readonly txId?: string | null;
  };
  UNKNOWN_MESSAGE: {
    readonly asset?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
  };
  UNSUPPORTED_CONTAINER: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly container?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly fragmented?: boolean | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly kind?: string | null;
    readonly message?: string | null;
    readonly path?: string | null;
    readonly reason?: string | null;
  };
  UNSUPPORTED_HASH: {
    readonly [key: string]: unknown;
  };
  UNSUPPORTED_PIXEL_FORMAT: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly backend?: string | null;
    readonly bitDepth?: number | null;
    readonly colourSpace?: string | null;
    readonly fix?: string | null;
    readonly format?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly layout?: string | null;
    readonly message?: string | null;
    readonly quad?: number | null;
    readonly reason?: string | null;
  };
  UNSUPPORTED_TRANSFORM: {
    readonly asset?: string | null;
    readonly at?: string | null;
    readonly file?: string | null;
    readonly fix?: string | null;
    readonly frame?: number | null;
    readonly items?: | ReadonlyArray<{
        readonly code: string;
        readonly details: unknown;
        readonly item: string;
        readonly kind: string;
      }>
    | null;
    readonly job?: string | null;
    readonly matrix?: ReadonlyArray<number> | null;
    readonly message?: string | null;
    readonly path?: string | null;
    readonly projectionType?: number | null;
  };
  USAGE: {
    readonly [key: string]: unknown;
  };
  VERIFY_FAILED: {
    readonly asset?: string | null;
    readonly failed: ReadonlyArray<string>;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly report: unknown;
  };
  WAIT_TIMEOUT: {
    readonly asset?: string | null;
    readonly children?: | ReadonlyArray<{
        readonly child: string;
        readonly queued?: boolean | null;
        readonly status: string;
      }>
    | null;
    readonly fix?: string | null;
    readonly ids?: ReadonlyArray<string> | null;
    readonly job?: string | null;
    readonly jobs?: ReadonlyArray<string> | null;
    readonly path?: string | null;
    readonly timeoutMs?: number | null;
  };
  WATCH_DEGRADED: {
    readonly [key: string]: unknown;
  };
  WATCH_ERROR: {
    readonly [key: string]: unknown;
  };
  WATCH_LAGGING: {
    readonly asset?: string | null;
    readonly buffer?: number | null;
    readonly bufferSize?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly lastNode?: string | null;
    readonly lastSeq?: number | null;
    readonly projectId?: string | null;
    readonly sessionId?: string | null;
  };
  WATCH_LIMIT: {
    readonly [key: string]: unknown;
  };
  WATCH_OVERFLOW: {
    readonly [key: string]: unknown;
  };
  WORD_RANGE_INVALID: {
    readonly asset?: string | null;
    readonly candidates?: ReadonlyArray<string> | null;
    readonly clip?: string | null;
    readonly count?: number | null;
    readonly current?: string | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly line?: number | null;
    readonly reason: string;
    readonly remapped?: boolean | null;
    readonly sourceMs?: readonly [number, number] | null;
    readonly transcriptWords?: number | null;
    readonly words: string;
  };
  WORKER_CRASHED: {
    readonly abandoned?: boolean | null;
    readonly asset?: string | null;
    readonly bytes?: number | null;
    readonly checkFailed?: string | null;
    readonly crashRuns?: number | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly foreign?: number | null;
    readonly heldFiles?: ReadonlyArray<string> | null;
    readonly isolation?: string | null;
    readonly item?: string | null;
    readonly job?: string | null;
    readonly killed?: string | null;
    readonly limit?: number | null;
    readonly poisoned?: number | null;
    readonly protocol?: string | null;
    readonly resourceFault?: boolean | null;
    readonly resourceHealthy?: boolean | null;
    readonly sampled?: boolean | null;
    readonly scope?: string | null;
    readonly signal?: string | null;
    readonly stderrTail?: string | null;
    readonly used?: number | null;
  };
  WORKER_HUNG: {
    readonly asset?: string | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly signal?: string | null;
  };
  WORKER_OOM: {
    readonly asset?: string | null;
    readonly exitCode?: number | null;
    readonly fix?: string | null;
    readonly job?: string | null;
    readonly sampled?: boolean | null;
    readonly signal?: string | null;
    readonly used?: number | null;
  };
  WORKER_PROTOCOL: {
    readonly [key: string]: unknown;
  };
  WORKER_PROTOCOL_MISMATCH: {
    readonly asset?: string | null;
    readonly expected?: unknown;
    readonly fix?: string | null;
    readonly got?: unknown;
    readonly host?: string | null;
    readonly job?: string | null;
    readonly plugin?: string | null;
  };
  WORKER_UNAVAILABLE: {
    readonly asset?: string | null;
    readonly count?: number | null;
    readonly error?: string | null;
    readonly family?: string | null;
    readonly fix?: string | null;
    readonly id?: string | null;
    readonly job?: string | null;
    readonly pool?: string | null;
    readonly reason?: string | null;
    readonly what?: string | null;
  };
  WORKFLOW_CHANGED: {
    readonly id: string;
  };
  WORKFLOW_NOT_ENABLED: {
    readonly reason?: string | null;
  };
  WORKFLOW_STEP_FAILED: {
    readonly code: string;
    readonly step: number;
  };
  WORKFLOW_UNKNOWN: {
    readonly id?: string | null;
  };
  WORKSPACE_FULL: {
    readonly limit: number;
    readonly used: number;
  };
}
