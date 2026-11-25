// The agent workspace's control-plane shapes (plan 7G Decisions 9, 12–14; Tasks 10–12).
//
// Task 10, linking and placing (OD4): `asset.probe {place: true}` of a file under the project's
// `workspace/` (a session's or `shared/`) copies it into `assets/<stem>-<blake3:16>.<ext>`
// (stored by content, write-once, read-only) and answers `placed`; the probe fields are the
// placed copy's, and the asset's path is `placed.path`. Any other file (the project folder
// outside `workspace/`, a library root) is linked where it lies: no `placed`, nothing copied.
import { Schema } from "effect";
import { AssetLocationSchema, AudioTrackInfoSchema, ColourTagsSchema, HdrInfoSchema, IgnoredTrackSchema, LottieInfoSchema, MasteringDisplaySchema, MediaInfoSchema, ProbeSchema, VideoInfoSchema, VideoTrackInfoSchema } from "./generated/schemas.ts";

/** The project folder's agent workspace, and the folder placed copies go to. */
export const WORKSPACE_DIR = "workspace";
export const ASSETS_DIR = "assets";

/** What `asset.probe {place: true}` placed: the copy's absolute path, its BLAKE3, and whether this call copied it (`false`: the same bytes were already there). */
export const PlacedSchema = Schema.Struct({
  path: Schema.String,
  blake3: Schema.String,
  copied: Schema.Boolean,
});
export type Placed = typeof PlacedSchema.Type;

/**
 * `asset.probe`'s answer: fin-probe's `Probe`, plus `placed` for a workspace file it placed;
 * arch D40 (schema 9): `location`, the root the server chose for the file and its path below
 * it (what `asset.add` records), and `path`, the file's canonical absolute path, echoed for
 * display only (no record holds it). A server without its roots (no control store) answers
 * neither, and `fin` refuses such an answer. The stored records' names change on the wire (#571:
 * a key has one type across outputs): a font's `font` is `fontFile`, a video's `display` is
 * `displaySize`, a template's `fonts` and `slots` are `fontFamilies` and `slotDefs` (and the
 * answer-only `media` as `MediaWire` says).
 */
/**
 * fin-media's `MediaInfo` on the wire (#571: a key has one type across outputs): a track's
 * `display` is `displaySize`, its colour `range` `signalRange`, the mastering display's
 * `primaries` `displayPrimaries`, the audio's `start` `startSamples` and an ignored track's `id`
 * its `trackId`.
 */
const MediaWire = Schema.Struct({
  ...MediaInfoSchema.fields,
  video: Schema.optionalKey(
    Schema.Struct({
      ...VideoTrackInfoSchema.fields,
      colour: ColourTagsSchema.pipe(Schema.encodeKeys({ range: "signalRange" })),
      hdr: Schema.optionalKey(Schema.Struct({ ...HdrInfoSchema.fields, mastering: Schema.optionalKey(MasteringDisplaySchema.pipe(Schema.encodeKeys({ primaries: "displayPrimaries" }))) })),
    }).pipe(Schema.encodeKeys({ display: "displaySize" })),
  ),
  audio: Schema.optionalKey(AudioTrackInfoSchema.pipe(Schema.encodeKeys({ start: "startSamples" }))),
  ignored: Schema.optionalKey(Schema.mutable(Schema.Array(IgnoredTrackSchema.pipe(Schema.encodeKeys({ id: "trackId" }))))),
});

export const AssetProbeAnswerSchema = Schema.Struct({
  ...ProbeSchema.fields,
  video: Schema.optionalKey(VideoInfoSchema.pipe(Schema.encodeKeys({ display: "displaySize" }))),
  lottie: Schema.optionalKey(LottieInfoSchema.pipe(Schema.encodeKeys({ fonts: "fontFamilies", slots: "slotDefs" }))),
  media: Schema.optionalKey(MediaWire),
  placed: Schema.optional(PlacedSchema),
  path: Schema.optional(Schema.String),
  location: Schema.optional(AssetLocationSchema),
}).pipe(Schema.encodeKeys({ font: "fontFile" }));
export type AssetProbeAnswer = typeof AssetProbeAnswerSchema.Type;

/**
 * Protocol 2: the probe is for `projectId` (reach: in that project's folder for an agent or MCP
 * principal; a device's allowed roots, 5B Decision 32). `as: "matte"` (6D Decision 22) probes a
 * video file as a `matte` asset (its video stream; audio ignored; no video is refused).
 * `branch` (6D Task 14): the branch the asset will be added on (an id, a name or
 * `<name>#<id>`; default `main`), whose font pins an SVG's text families must all be in.
 * `place` (7G Decision 9): a file under `workspace/` is placed into `assets/` (above); any other
 * file is linked, as without it.
 */
export const AssetProbePayload = Schema.Struct({
  projectId: Schema.String,
  path: Schema.String,
  as: Schema.optional(Schema.Literal("matte")),
  branch: Schema.optional(Schema.String),
  place: Schema.optional(Schema.Literal(true)),
});
/**
 * What `asset.probe` answers: fin-probe's `Probe` (generated, as its schema): the asset kind
 * its bytes show and that kind's fields, absent ones omitted; for MP4/MOV `media`, fin-media's
 * `MediaInfo` (display size, rotation, colour, HDR, VFR; never in `asset.add`); `placed` when
 * the file was placed.
 */
export const AssetProbeSuccess = AssetProbeAnswerSchema;

// Task 11, `fin workspace ls|gc` (Decisions 12, 13; OD5).

/** The most files `workspace.list` answers (`truncated` past it), and `workspace.gc` lists at once (`more` past it). */
export const WORKSPACE_LIST_MAX = 4096;
/** The paths a `workspace.gc` list shows (its card's first 50). */
export const GC_LIST_PATHS = 50;

/**
 * A file under the project's `workspace/`: its path relative to the project folder, the session
 * whose folder holds it (none under `shared/`), its size, modification time (ms) and whether it
 * is `registered` (its BLAKE3 equals a placement an asset on the project's main branch or the
 * caller's branch references).
 */
export const WorkspaceFileSchema = Schema.Struct({
  path: Schema.String,
  session: Schema.optional(Schema.String),
  size: Schema.Number,
  mtime: Schema.Number,
  registered: Schema.Boolean,
  /** In a folder that is no session's of this project on this server, live, ended or removed (#731): gc never lists it. */
  unknown: Schema.optional(Schema.Literal(true)),
});
export type WorkspaceFile = typeof WorkspaceFileSchema.Type;

/**
 * `workspace.list`: an agent session's own folder and `shared/` by default, a person's whole
 * workspace; `session` one session's folder; `all` the project's whole workspace. `registered`
 * keeps the registered files (`true`) or the others (`false`).
 */
export const WorkspaceListPayload = Schema.Struct({
  projectId: Schema.String,
  session: Schema.optional(Schema.String),
  all: Schema.optional(Schema.Boolean),
  registered: Schema.optional(Schema.Boolean),
});
export const WorkspaceListSuccess = Schema.Struct({
  files: Schema.Array(WorkspaceFileSchema),
  truncated: Schema.Boolean,
});
export type WorkspaceListSuccess = typeof WorkspaceListSuccess.Type;

/**
 * A gc list as its card shows it: the server's hash of the exact files listed (each with its
 * identity), how many, their bytes and the first `GC_LIST_PATHS` paths. A dry run answers it; a
 * deletion sends it back whole (an agent's card shows it, and a person's approval deletes exactly
 * that list). A dry run may send `hash` alone to see a list again.
 */
export const GcListSchema = Schema.Struct({
  hash: Schema.String.check(Schema.isMaxLength(80)),
  count: Schema.optional(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  bytes: Schema.optional(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  paths: Schema.optional(Schema.Array(Schema.String.check(Schema.isMaxLength(4096))).check(Schema.isMaxLength(GC_LIST_PATHS))),
});
export type GcList = typeof GcListSchema.Type;

/**
 * Why a listed file was not deleted (Decision 13, "Races"): `changed` (the file, its placement
 * row or a folder on its way changed), `resumed`, `committed`, `busy` (Windows: held open), and
 * `failed` (an I/O error removing it: that file only, the others still go).
 */
export const GcSkipReason = Schema.Literals(["changed", "resumed", "committed", "busy", "failed"]);
export type GcSkipReason = typeof GcSkipReason.Type;

/**
 * `workspace.gc`: `dryRun` lists (and keeps the list for a while); a deletion names the list it
 * deletes (`list`, as a dry run answered it), and only it: the list carries its own scope, so
 * `fin` and the console send `{projectId, list}`. `session`: only that ended session's files and
 * its never-committed placements; `olderMs` raises every rule's age, never lowers it.
 */
export const WorkspaceGcPayload = Schema.Struct({
  projectId: Schema.String,
  session: Schema.optional(Schema.String),
  olderMs: Schema.optional(Schema.Number),
  dryRun: Schema.optional(Schema.Boolean),
  list: Schema.optional(GcListSchema),
});
/**
 * What was deleted (a dry run: what would be), what was skipped and why, the bytes freed (would
 * be), how many folders the deletion emptied and removed (`foldersTotal`) and the list; `more`:
 * candidates past the `WORKSPACE_LIST_MAX` listed, for another run.
 */
export const WorkspaceGcSuccess = Schema.Struct({
  list: GcListSchema,
  /** The files deleted (#571: `deleted` is a yes/no elsewhere). */
  deletedFiles: Schema.Array(Schema.String),
  skipped: Schema.Array(Schema.Struct({ path: Schema.String, reason: GcSkipReason })),
  bytes: Schema.Number,
  /** How many folders the deletion emptied and removed (#668; a dry run: 0). */
  foldersTotal: Schema.Number,
  dryRun: Schema.optional(Schema.Literal(true)),
  more: Schema.optional(Schema.Literal(true)),
});
export type WorkspaceGcSuccess = typeof WorkspaceGcSuccess.Type;

// Task 12, the drafts bin (Decision 14).

/** Events a `workspace.watch` holds for a reader that falls behind; past it the stream ends `WATCH_LAGGING`. */
export const WORKSPACE_WATCH_BUFFER = 256;

export const WorkspaceWatchPayload = Schema.Struct({ projectId: Schema.String });

/**
 * What `workspace.watch` sends: a `snapshot` of the unregistered files under `workspace/` first
 * (at most `WORKSPACE_LIST_MAX`, `truncated` past it), then `added` (a new unregistered file),
 * `changed` (its size or time changed), `removed` (it is gone; `file` as last seen) and
 * `registered` (an asset on the main branch now references a copy of it: it leaves the bin). A
 * later `snapshot` replaces the bin whole: a refresh sends one instead of more changes than the
 * reader's buffer has room for (or than half of it).
 */
export const WorkspaceWatchEventSchema = Schema.Union([
  Schema.Struct({ type: Schema.Literal("snapshot"), files: Schema.Array(WorkspaceFileSchema), truncated: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literals(["added", "changed", "removed", "registered"]), file: WorkspaceFileSchema }),
]);
export type WorkspaceWatchEvent = typeof WorkspaceWatchEventSchema.Type;
