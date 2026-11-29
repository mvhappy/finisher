// `media.refresh` (6E plan Task 28, OD2a, OD2b): a person refreshes the changed originals of a
// branch: one asset (`asset`) or every changed one (`all`). An RPC, not an op: each refresh is one
// `asset.update` (Task 26's `refreshOp`), by the caller. `dryRun` lists what differs and whether
// the asset would refresh on its own (Task 27's reasons as `holds` when not); a real call binds what the
// person saw (`expect`: the new file's fingerprint, from the dry run) and refuses a file changed
// again since (`INVALID_REQUEST {field: expect, reason: changed}`), committing nothing.
// `action: keep` keeps the old file (the new fingerprint is declined, so it is never refreshed to
// on its own and not offered again); `action: relink` imports the file as a new asset and repoints
// every item that showed the old one (`item.relink`, OD2d). `action: undo` (owner, 2026-11-28)
// reverts one asset's latest automatic refresh still in effect, as the person; with `dryRun` it
// lists what it would undo.
import { Schema } from "effect";

export const MediaRefreshPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  asset: Schema.optional(Schema.String),
  all: Schema.optional(Schema.Boolean),
  /**
   * What the person saw: each asset's new file fingerprint (from the dry run). Required for a real
   * call. An undo's is the record's fingerprint now and `refreshTxId`, the refresh it showed.
   */
  expect: Schema.optional(Schema.Array(Schema.Struct({ asset: Schema.String, fingerprint: Schema.String, refreshTxId: Schema.optional(Schema.String) }))),
  dryRun: Schema.optional(Schema.Boolean),
  action: Schema.optional(Schema.Literals(["keep", "relink", "undo"])),
  /** The transactions' author (the person). */
  author: Schema.optional(Schema.String),
});

/** One thing that differs between the asset's record and its file now, each side as text. */
export const MediaRefreshDiffer = Schema.Struct({
  /** `duration`, `frameRate`, `size` (`WxH`), `streams` (comma-separated), `channels`, `sampleRate`. */
  what: Schema.String,
  from: Schema.String,
  to: Schema.String,
});

/** Why a refresh was not taken on its own (Task 27's reasons), with what each names. */
export const MediaRefreshHold = Schema.Struct({
  reason: Schema.String,
  branch: Schema.optional(Schema.String),
  fingerprint: Schema.optional(Schema.String),
  code: Schema.optional(Schema.String),
  from: Schema.optional(Schema.String),
  to: Schema.optional(Schema.String),
});

/** What `asset.update` refused (OD2b): nothing committed, the notice and what a person may do. */
export const MediaRefreshRefusal = Schema.Struct({
  code: Schema.String,
  reason: Schema.String,
  notice: Schema.String,
  actions: Schema.Array(Schema.Literals(["keep", "relink"])),
  /** `tooShort`: the clips past the new file's end, the length they need and the file's. */
  items: Schema.optional(Schema.Array(Schema.String)),
  needed: Schema.optional(Schema.String),
  got: Schema.optional(Schema.String),
  /** `layoutChanged`: `dimensions`, `rotation` or `channelLayout`. */
  what: Schema.optional(Schema.String),
  from: Schema.optional(Schema.String),
  to: Schema.optional(Schema.String),
});

export const MediaRefreshAsset = Schema.Struct({
  asset: Schema.String,
  /** The record's fingerprint. */
  fingerprint: Schema.String,
  /** The file's fingerprint now (what `expect` names). */
  to: Schema.optional(Schema.String),
  differs: Schema.optional(Schema.Array(MediaRefreshDiffer)),
  /** Dry run: whether it would refresh on its own, and if not, why (Task 27). */
  auto: Schema.optional(Schema.Boolean),
  holds: Schema.optional(Schema.Array(MediaRefreshHold)),
  refusal: Schema.optional(MediaRefreshRefusal),
  refreshed: Schema.optional(Schema.Struct({ txId: Schema.String, rev: Schema.Number })),
  /** `action: relink` (OD2d): the file is a new asset, and these items show it now (their ids kept). */
  relinkedTo: Schema.optional(Schema.Struct({ asset: Schema.String, txId: Schema.String, rev: Schema.Number, items: Schema.Array(Schema.String) })),
  unchanged: Schema.optional(Schema.Literal(true)),
  /** `action: keep`: the new fingerprint is declined, for any asset (it is not offered again). */
  kept: Schema.optional(Schema.Boolean),
  /** `action: undo`: the refresh taken back (`refreshTxId`) and the revert record (absent in a dry run); `to` is the fingerprint the asset went back to. */
  refreshUndone: Schema.optional(Schema.Struct({ refreshTxId: Schema.String, txId: Schema.optional(Schema.String), rev: Schema.optional(Schema.Number) })),
  /** The file changed again during the call: nothing committed for it. */
  changed: Schema.optional(Schema.Literal(true)),
  /** This asset could not be refreshed or read (the others are answered on their own). */
  error: Schema.optional(Schema.Struct({ code: Schema.String, message: Schema.String, details: Schema.optional(Schema.Record(Schema.String, Schema.Unknown)) })),
});

export const MediaRefreshSuccess = Schema.Struct({ assets: Schema.Array(MediaRefreshAsset), dryRun: Schema.optional(Schema.Boolean) });
