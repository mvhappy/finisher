// `media.render` (6E plan Task 14; Decisions 9, 17, 19, 21): an export or a QA render of a range
// of a timeline. Its RPC and rule are `rpc/media.ts`'s.
import type { CoreError } from "@finisher/core-types";
import { Schema } from "effect";
import { CoreErrorSchema } from "./generated/schemas.ts";
import { kept } from "./kept.ts";

/** A refusal: fin-core's `CoreError`, relayed as sent (`kept`: its keys in the writer's order, any other kept; #740: typing changes no byte). */
const Refusal = kept(CoreErrorSchema) as unknown as Schema.Codec<CoreError>;

/**
 * - `timeline`: its id (the project's first timeline when absent); `branch`: `main` when absent;
 * - `from`/`to`: exact rationals of seconds (`[0, end)` when absent);
 * - `template`: a content pack's `@<pub>/<pack>:<name>`, or a bare name the bundled pack that
 *   defines it serves (fc §4.4 step 5: `av1-web` is `@finisher/formats:av1-web`); absent: picked by
 *   the timeline's aspect among the templates this machine supports (owner answer 12);
 * - `purpose`: `export` (the default) or `qaRender`;
 * - `out`: the destination, absolute or relative to the project folder, ending in `.mp4`
 *   (`project.write`); `overwrite` replaces an existing file there;
 * - `dryRun`: the preflight's report only, nothing submitted and no hook fired (`fin render --check`);
 * - `wait`: answer the export report (the default), or `{job}` at once (`false`).
 */
export const MediaRenderPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  timeline: Schema.optional(Schema.String),
  from: Schema.optional(Schema.String),
  to: Schema.optional(Schema.String),
  template: Schema.optional(Schema.String),
  purpose: Schema.optional(Schema.Literals(["export", "qaRender"])),
  out: Schema.optional(Schema.String),
  overwrite: Schema.optional(Schema.Boolean),
  dryRun: Schema.optional(Schema.Boolean),
  wait: Schema.optional(Schema.Boolean),
});

export { MediaRenderSuccess } from "./media-results.ts";

/**
 * `media.templates` (Task 15, `fin render --list-templates`): `purpose` as `media.render`'s
 * (`export` when absent); with `projectId` (8I Task 11a), only the packs that project offers.
 */
export const MediaTemplatesPayload = Schema.Struct({
  purpose: Schema.optional(Schema.Literals(["export", "qaRender"])),
  projectId: Schema.optionalKey(Schema.String),
});

/**
 * Every serving content pack's format templates (`pack`), each named by its qualified id
 * `@pub/pack:name` (P0 Task 8: the kernel lists none of its own), with `alias` the bare name that
 * reaches it (fc §4.4 step 5) when one does, and whether this machine can produce it under the
 * purpose (its encoders only: the size and the H.264 level depend on a timeline); `note` says why
 * not, `unsupported` is the refusal.
 */
export const MediaTemplatesSuccess = Schema.Struct({
  templates: Schema.Array(
    Schema.Struct({
      name: Schema.String,
      alias: Schema.optional(Schema.String),
      title: Schema.String,
      templateVersion: Schema.Number,
      videoCodec: Schema.String,
      audioCodec: Schema.String,
      pack: Schema.optional(Schema.Struct({ id: Schema.String, version: Schema.String })),
      supported: Schema.Boolean,
      note: Schema.optional(Schema.String),
      unsupported: Schema.optional(Refusal),
    }),
  ),
});
