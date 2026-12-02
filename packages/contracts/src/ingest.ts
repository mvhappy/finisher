// Remote ingest (arch §20, plan 2026-11-28-remote-ingest): a paired device puts a local file into
// a server-side project's `sources/` with a chunked, resumable, integrity-checked upload. The
// `ingest.*` RPCs (`rpc/ingest.ts`) open, resume, inspect, list and cancel an upload session; the
// bytes travel over HTTP (`PUT|HEAD /ingest/<sessionId>`) with a session-bound capability token
// in the `Ingest-Token` header, never in a URL. Nothing here is a job: no job kind takes bytes
// from a client. This module is a leaf (plain schemas and constants), read by the server, by
// `fin` and by a client's reference code.
import { Schema } from "effect";
import type { PLATFORMS } from "./devices.ts";
import { AssetLocationSchema } from "./generated/schemas.ts";

// --- the chunk route -------------------------------------------------------------------------

/** The chunk route's path prefix: `PUT|HEAD /ingest/<sessionId>`. */
export const INGEST_PATH = "/ingest/";
/** The session's capability token (bound to `{session, device}`; lives as long as the session). */
export const INGEST_TOKEN_HEADER = "Ingest-Token";
/** A request's offset, and the offset the session is at on the answer. */
export const INGEST_OFFSET_HEADER = "Ingest-Offset";
/** `blake3:<64 lower hex>` of the chunk's bytes. */
export const INGEST_CHUNK_HASH_HEADER = "Ingest-Chunk-Hash";
/** `placing` on the `202` that answers the last chunk. */
export const INGEST_STATE_HEADER = "Ingest-State";

/** The smallest chunk size a server may offer (`server.ingest.chunkBytes`): 1 MiB. */
export const CHUNK_MIN = 1 << 20;
/** The largest: 64 MiB. A chunk's declared length over the session's `chunkBytes` is refused unread. */
export const CHUNK_MAX = 64 << 20;
/** Chunk requests in flight at once per listener (a 503 with `Retry-After` beyond). */
export const MAX_INGEST_STREAMS = 16;
/** A chunk body that delivers no byte for this long is cut, and its partial chunk discarded. */
export const INGEST_STALL_MS = 30_000;
/** The slowest average body rate, in bytes per second, over any 30 s window after the first. */
export const INGEST_MIN_RATE = 64 * 1024;

/**
 * What the chunk route and the RPCs answer errors with, besides the codes' classes in the
 * catalogue (`crates/fin-errors/src/codes/ingest.rs`): `exit` is `fin`'s exit code (the class)
 * and `status` the HTTP status the chunk route sends, where it sends one. Pinned to the
 * catalogue by `ingest.test.ts`. `ASSET_TYPE_UNSUPPORTED` and `PATH_NOT_ALLOWED` are reused
 * from their own features and not listed.
 */
export const INGEST_ERROR_CODES = {
  INGEST_NOT_FOUND: { status: 404, exit: 3 },
  INGEST_OFFSET: { status: 409, exit: 4 },
  INGEST_BUSY: { status: 409, exit: 5 },
  INGEST_PAUSED: { status: 409, exit: 5 },
  INGEST_CHUNK_HASH: { status: 422, exit: 3 },
  INGEST_HASH_MISMATCH: { exit: 4 },
  INGEST_QUOTA: { status: 507, exit: 5 },
  INGEST_TOO_MANY: { exit: 5 },
  INGEST_PLACE_REFUSED: { exit: 7 },
  INGEST_EXPIRED: { exit: 3 },
} as const satisfies Record<string, { readonly status?: number; readonly exit: 3 | 4 | 5 | 7 }>;
export type IngestErrorCode = keyof typeof INGEST_ERROR_CODES;

// --- payload pieces --------------------------------------------------------------------------

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));
/** Strict integers, 1 to 2^53 − 1 (`Number.MAX_SAFE_INTEGER`: a JSON number is exact up to there). */
const Bytes = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(1), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER));

/**
 * The console's typed code (`auth.ts` `ChallengeField`), declared here too so this module stays a
 * leaf and the payloads keep the shape every human-scoped RPC has. The rules admit only a paired
 * device (`only: "pairedDevices"`), which never sends one, so a console call is refused before
 * any confirmation.
 */
const ChallengeField = Schema.optional(Schema.String);

/** `blake3:` and 64 lower-case hex digits: the whole file's hash (arch D40, mobile decisions §2 "Assets"). */
export const IngestContentHashSchema = Schema.String.check(Schema.isPattern(/^blake3:[0-9a-f]{64}$/));

/**
 * An upload session's id: what goes after `/ingest/` in the chunk route, so URL-safe, and the
 * staging folder's name, so lower-case only (one id is one name on a case-insensitive volume;
 * fin-node's staging refuses any other).
 */
export const IngestSessionIdSchema = Schema.String.check(Schema.isPattern(/^[a-z0-9_-]{1,64}$/));

const MAX_NAME_BYTES = 255;
/**
 * The client's file name, one path component (`fin_core::check_location_path`'s grammar for a
 * component, less the rules sanitising fixes: Windows characters, a trailing dot or space and a
 * reserved device name are made placeable by the server, Decision 2): 1 to 255 bytes of UTF-8,
 * no `/` or `\`, no control character, not `.` or `..`. The server normalises it to NFC.
 */
export const IngestNameSchema = Schema.String.check(
  Schema.makeFilter((name: string) =>
    name === "" || name === "." || name === ".." ? "a file name, not empty, `.` or `..`"
    : new TextEncoder().encode(name).length > MAX_NAME_BYTES ? `at most ${MAX_NAME_BYTES} bytes of UTF-8`
    : /[/\\]/.test(name) ? "one component: no `/` or `\\`"
    // eslint-disable-next-line no-control-regex
    : /[\u0000-\u001f\u007f-\u009f]/.test(name) ? "no control character"
    : undefined,
  ),
);

// --- the RPCs --------------------------------------------------------------------------------

/**
 * `ingest.begin` (`project.ingest`, a paired device): `name` the client's file name (the asset's
 * display name), `bytes` the file's whole size, `contentHash` its full BLAKE3 (required before
 * phone footage uploads) and `mtimeMs` its modification time on the device, kept for display.
 */
export const IngestBeginPayload = Schema.Struct({
  projectId: Schema.String,
  name: IngestNameSchema,
  bytes: Bytes,
  contentHash: IngestContentHashSchema,
  mtimeMs: Schema.optional(Count),
  challenge: ChallengeField,
});
export type IngestBeginRequest = typeof IngestBeginPayload.Type;

/** `ingest.resume|status|cancel`: the caller's own session. */
export const IngestSessionPayload = Schema.Struct({ session: IngestSessionIdSchema, challenge: ChallengeField });
/** `ingest.list`: the caller's own sessions, of one project or all. */
export const IngestListPayload = Schema.Struct({ projectId: Schema.optional(Schema.String), challenge: ChallengeField });

/** A session's state: `open` takes chunks, `placing` is being verified and placed, then `done` or `failed`. */
export const IngestStateSchema = Schema.Literals(["open", "placing", "done", "failed"]);
export type IngestState = typeof IngestStateSchema.Type;

/** `fp2:` and 64 lower-case hex digits: a placed file's sampled fingerprint (arch D40, `fin_core::model::asset`). */
export const IngestFingerprintSchema = Schema.String.check(Schema.isPattern(/^fp2:[0-9a-f]{64}$/));

/**
 * Where an upload is placed: the project root's `sources/` (Decision 2), a path below it whose
 * every component is a name (not empty, `.` or `..`), with no `\` or control character
 * (`fin_core::check_location_path`'s rules, so a Windows server cannot read `sources/..\x` as
 * a climb out). Any other root is refused.
 */
export const IngestLocationSchema = AssetLocationSchema.check(
  Schema.makeFilter((loc: typeof AssetLocationSchema.Type) =>
    loc.root.kind !== "project" ? "the project root"
    // eslint-disable-next-line no-control-regex
    : /[\\\u0000-\u001f\u007f-\u009f]/.test(loc.path) ? "no `\\` or control character"
    : !loc.path.startsWith("sources/") || loc.path.slice("sources/".length).split("/").some((c) => c === "" || c === "." || c === "..") ? "a path below `sources/`"
    : undefined,
  ),
);

/**
 * The placed file's canonical absolute path on the server: `/…`, `C:\…` or `C:/…`, or a UNC or
 * verbatim `\\…`, with no NUL (no file system names a file with one).
 */
// eslint-disable-next-line no-control-regex
export const IngestAbsolutePathSchema = Schema.String.check(Schema.isPattern(/^(\/|[A-Za-z]:[\\/]|\\\\)[^\u0000]*$/));

/**
 * What a finished upload answers: where the file is (`location`, schema 9, and `path` the
 * canonical absolute path `asset.probe` takes), its `fp2:` fingerprint and `blake3:` content
 * hash, its size and the session's NFC client name (`displayName`, which clients show, never the
 * content-named file name).
 */
export const IngestResult = Schema.Struct({
  location: IngestLocationSchema,
  path: IngestAbsolutePathSchema,
  fingerprint: IngestFingerprintSchema,
  contentHash: IngestContentHashSchema,
  bytes: Count,
  displayName: Schema.String,
});
export type IngestResultValue = typeof IngestResult.Type;

/** The placed file a begin found already there: no session is made. */
export const IngestPlaced = Schema.Struct({
  location: IngestLocationSchema,
  path: IngestAbsolutePathSchema,
  fingerprint: IngestFingerprintSchema,
  contentHash: IngestContentHashSchema,
});

/** The folder syncs to a provider: the placed file will upload there (Decision 6). */
export const IngestSyncNotice = Schema.Struct({ kind: Schema.Literal("syncUpload"), provider: Schema.String, bytes: Count });

/**
 * `ingest.begin`'s answer, tagged by `kind`: `session` (`token` for the chunk route, `chunkBytes`
 * the size to cut the file by, `expiresAt` the idle expiry that each chunk moves,
 * `sessionExpiresAt` the absolute one, both ms since the epoch, and `syncNotice` when the file
 * will upload to a sync provider), or `existing`: the file is already placed (`placed`), and no
 * session is made. (The output conventions refuse an untagged union and a key typed one way here
 * and another elsewhere, hence the tag and `syncNotice`: plan, Protocol item 1.)
 */
export const IngestBeginSuccess = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal("session"),
    session: IngestSessionIdSchema,
    offset: Count,
    chunkBytes: Count,
    token: Schema.String,
    expiresAt: Count,
    sessionExpiresAt: Count,
    syncNotice: Schema.optional(IngestSyncNotice),
  }),
  Schema.Struct({ kind: Schema.Literal("existing"), placed: IngestPlaced }),
]);
/** `ingest.resume`: a fresh token; the old one dies. */
export const IngestResumeSuccess = Schema.Struct({
  session: IngestSessionIdSchema,
  offset: Count,
  chunkBytes: Count,
  token: Schema.String,
  expiresAt: Count,
  sessionExpiresAt: Count,
});

/** A failed session's error: the code and its message, never a file name. */
export const IngestFailure = Schema.Struct({ code: Schema.String, message: Schema.String });
export const IngestStatusSuccess = Schema.Struct({
  state: IngestStateSchema,
  offset: Count,
  bytes: Count,
  result: Schema.optional(IngestResult),
  error: Schema.optional(IngestFailure),
});
export const IngestSessionRow = Schema.Struct({
  session: IngestSessionIdSchema,
  projectId: Schema.String,
  name: Schema.String,
  state: IngestStateSchema,
  offset: Count,
  bytes: Count,
  contentHash: IngestContentHashSchema,
  createdAt: Count,
  expiresAt: Count,
  sessionExpiresAt: Count,
});
export const IngestListSuccess = Schema.Struct({ sessions: Schema.Array(IngestSessionRow) });
export const IngestCancelSuccess = Schema.Struct({ session: IngestSessionIdSchema, cancelled: Schema.Boolean });

// --- the server.ingest setting ---------------------------------------------------------------

/**
 * `server.ingest` in `settings.json` (owner decision 3, Decision 4): the free-disk headroom
 * (the larger of `reserveBytes` and `reservePercent` of the volume, kept free after a session's
 * remaining bytes, on the staging and the destination volume), the idle and absolute expiry of
 * a session, and the chunk size offered. Every field is optional; a device cannot write it.
 */
export const IngestSettingsSchema = Schema.Struct({
  reserveBytes: Schema.optional(Count),
  reservePercent: Schema.optional(Schema.Number.check(Schema.isInt(), Schema.isBetween({ minimum: 0, maximum: 100 }))),
  idleHours: Schema.optional(Count.check(Schema.isGreaterThanOrEqualTo(1))),
  maxAgeDays: Schema.optional(Count.check(Schema.isGreaterThanOrEqualTo(1))),
  chunkBytes: Schema.optional(Count.check(Schema.isBetween({ minimum: CHUNK_MIN, maximum: CHUNK_MAX }))),
});
export type IngestSettings = typeof IngestSettingsSchema.Type;

/** What the setting means when a field is absent: max(10 GiB, 5 %) headroom, 48 h idle, 30 d absolute, 16 MiB chunks. */
export const INGEST_DEFAULTS = {
  reserveBytes: 10 * 2 ** 30,
  reservePercent: 5,
  idleHours: 48,
  maxAgeDays: 30,
  chunkBytes: 16 << 20,
} as const satisfies Required<IngestSettings>;

// --- the capability rule ---------------------------------------------------------------------

/**
 * The RPC tag a server lists in `server.hello`'s `capabilities` once it can take uploads (arch
 * D39, client-contract D-6: capabilities are the RPC tags). The server lists it only when the
 * chunk route is live, so a listed capability means the bytes have somewhere to go.
 */
export const INGEST_CAPABILITY = "ingest.begin";

/**
 * Whether a client may offer import, add-media and "import from camera roll to server": the rule
 * sub-project 9's web client and sub-project 12's phone client call before showing any such
 * command. A desktop shell (`macos | windows | linux`) connected over loopback runs on the server's
 * own machine and imports by path as today. Every other client (`ios | android | web | other`, or
 * a desktop shell connected to a server on another machine) has no path the server can read, so it
 * imports only when `capabilities` lists {@link INGEST_CAPABILITY}.
 */
export function canImportRemotely(
  capabilities: ReadonlyArray<string>,
  platform: (typeof PLATFORMS)[number],
  loopback: boolean,
): boolean {
  const desktop = platform === "macos" || platform === "windows" || platform === "linux";
  if (desktop && loopback) return true;
  return capabilities.includes(INGEST_CAPABILITY);
}
