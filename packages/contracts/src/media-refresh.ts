// `media.refresh` (6E plan Task 28, OD2a, OD2b): a person refreshes the changed originals of a
// branch: one asset (`asset`) or every changed one (`all`). An RPC, not an op: each refresh is one
// `asset.update` (Task 26's `refreshOp`), by the caller. `dryRun` lists what differs and whether
// the asset would refresh on its own (Task 27's reasons when not); a real call binds what the
// person saw (`expect`: the new file's fingerprint, from the dry run) and refuses a file changed
// again since (`INVALID_REQUEST {field: expect, reason: changed}`), committing nothing.
// `action: keep` keeps the old file (the new fingerprint is declined, so it is never refreshed to
// on its own and not offered again); `action: relink` (import the file as a new asset and repoint
// the clips) is not built: no client op repoints a clip yet (owner, 2026-11-27).
import { Schema } from "effect";

export const MediaRefreshPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  asset: Schema.optional(Schema.String),
  all: Schema.optional(Schema.Boolean),
  /** What the person saw: each asset's new file fingerprint (from the dry run). Required for a real call. */
  expect: Schema.optional(Schema.Array(Schema.Struct({ asset: Schema.String, fingerprint: Schema.String }))),
  dryRun: Schema.optional(Schema.Boolean),
  action: Schema.optional(Schema.Literals(["keep", "relink"])),
  /** The transactions' author (the person). */
  author: Schema.optional(Schema.String),
});

const Change = Schema.Struct({ from: Schema.Unknown, to: Schema.Unknown });

/** What differs between the asset's record and its file now (absent: the same). */
export const MediaRefreshDiffers = Schema.Struct({
  duration: Schema.optional(Change),
  frameRate: Schema.optional(Change),
  size: Schema.optional(Change),
  streams: Schema.optional(Change),
  channels: Schema.optional(Change),
  sampleRate: Schema.optional(Change),
});

/** Why a refresh was not taken on its own, or what `asset.update` refused. */
export const MediaRefreshReason = Schema.Struct({ reason: Schema.String, details: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)) });

export const MediaRefreshAsset = Schema.Struct({
  asset: Schema.String,
  /** The record's fingerprint. */
  fingerprint: Schema.String,
  /** The file's fingerprint now (what `expect` names). */
  to: Schema.optional(Schema.String),
  differs: Schema.optional(MediaRefreshDiffers),
  /** Dry run: whether it would refresh on its own, and if not, why (Task 27). */
  auto: Schema.optional(Schema.Boolean),
  reasons: Schema.optional(Schema.Array(MediaRefreshReason)),
  /** `asset.update` refuses the file (OD2b): nothing committed, and what a person may do. */
  refused: Schema.optional(Schema.Struct({ code: Schema.String, reason: Schema.String, details: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)), notice: Schema.String, actions: Schema.Array(Schema.Literals(["keep", "relink"])) })),
  refreshed: Schema.optional(Schema.Struct({ txId: Schema.String, rev: Schema.Number })),
  unchanged: Schema.optional(Schema.Literal(true)),
  /** `action: keep`: the new fingerprint is declined (`false`: there is no vetted row to keep it on; `reasons` says so). */
  kept: Schema.optional(Schema.Boolean),
  /** The file changed again during the call: nothing committed for it. */
  changed: Schema.optional(Schema.Literal(true)),
  /** This asset could not be refreshed or read (the others are answered on their own). */
  error: Schema.optional(Schema.Struct({ code: Schema.String, message: Schema.String, details: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)) })),
});

export const MediaRefreshSuccess = Schema.Struct({ assets: Schema.Array(MediaRefreshAsset), dryRun: Schema.optional(Schema.Boolean) });
