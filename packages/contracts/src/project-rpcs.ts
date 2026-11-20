// `project.list` (arch D50, control-plane §9; #318): the projects this server knows, from its
// `app.db` index. `dir` is the server's folder, a local-server convenience: a server without
// host folders for its clients may leave it out.
import { Schema } from "effect";

export const ProjectListPayload = Schema.Struct({});

/**
 * One project: `open` on this server now; `available` when its folder still holds it (an open
 * one always is); `name` from its `finisher.project.json`, else the last one recorded;
 * `lastOpenedAt` in ms since the epoch.
 */
export const ProjectListEntry = Schema.Struct({
  projectId: Schema.String,
  name: Schema.optional(Schema.String),
  open: Schema.Boolean,
  available: Schema.Boolean,
  lastOpenedAt: Schema.Number,
  dir: Schema.optional(Schema.String),
});
export type ProjectListEntry = typeof ProjectListEntry.Type;

/** Newest first; only the projects the caller reaches. */
export const ProjectListSuccess = Schema.Struct({ projects: Schema.Array(ProjectListEntry) });
