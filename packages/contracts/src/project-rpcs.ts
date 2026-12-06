// `project.list` (arch D50, control-plane §9; #318): the projects this server knows, from its
// `app.db` index. `dir` is the server's folder, a local-server convenience: a server without
// host folders for its clients may leave it out.
import { Schema } from "effect";

export const ProjectListPayload = Schema.Struct({});

/**
 * One project: `open` on this server now; `available` when its folder still holds it (an open
 * one always is); `name` from its `finisher.project.json`, else the last one recorded;
 * `lastOpenedAt` in ms since the epoch. `duration` (rational seconds, as `fin-core` spells one)
 * and `poster` (#1148) are what the server recorded while the project was last open, never
 * worked out by the list: the extent of the first timeline on `main`, and a capability URL
 * (origin-relative, as `media.url` answers one) to its first frame, drawn once `main` has been
 * quiet for a moment. Both are absent for a project not opened since the server learned to
 * record them; `poster` also for an empty timeline, a server that could not draw the frame, a
 * frame its cache dropped, and the older projects of a list of more than 128 with posters.
 *
 * `poster` lives ten minutes from when it was first handed out and has no `expiresAt`: listing
 * again answers a URL that works (the same one while more than five minutes of it are left, a
 * new one after), so a client lists again when it regains focus and when a poster fails to load.
 * Listing again ends no URL before its ten minutes, in this window or another of the same
 * principal, while the posters are the same ones. A poster drawn anew between lists has a new
 * URL, and in a list of 128 posters that can end the oldest URL early: the client lists again
 * when a poster fails to load. The URLs have a budget of their own: a list never pushes out the
 * caller's other media URLs.
 */
export const ProjectListEntry = Schema.Struct({
  projectId: Schema.String,
  name: Schema.optional(Schema.String),
  open: Schema.Boolean,
  available: Schema.Boolean,
  lastOpenedAt: Schema.Number,
  dir: Schema.optional(Schema.String),
  poster: Schema.optional(Schema.String),
  duration: Schema.optional(Schema.String),
});
export type ProjectListEntry = typeof ProjectListEntry.Type;

/** Newest first; only the projects the caller reaches. */
export const ProjectListSuccess = Schema.Struct({ projects: Schema.Array(ProjectListEntry) });
