// The agent workspace's control-plane shapes (plan 7G Decisions 9, 12–14; Tasks 10–12).
//
// Task 10, linking and placing (OD4): `asset.probe {place: true}` of a file under the project's
// `workspace/` (a session's or `shared/`) copies it into `assets/<stem>-<blake3:16>.<ext>`
// (stored by content, write-once, read-only) and answers `placed`; the probe fields are the
// placed copy's, and the asset's path is `placed.path`. Any other file (the project folder
// outside `workspace/`, a library root) is linked where it lies: no `placed`, nothing copied.
import { Schema } from "effect";
import { AssetLocationSchema, ProbeSchema } from "./generated/schemas.ts";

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
 * neither, and `fin` refuses such an answer.
 */
export const AssetProbeAnswerSchema = Schema.Struct({
  ...ProbeSchema.fields,
  placed: Schema.optional(PlacedSchema),
  path: Schema.optional(Schema.String),
  location: Schema.optional(AssetLocationSchema),
});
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
