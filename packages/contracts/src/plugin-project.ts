// Per-project enablement over RPC (8I Task 11a; plugins-first-class §4.6, §4.8). A plugin's
// contributions are offered in a project when every term admits it: the server's switch (installed,
// enabled, not revoked), `managed`, the switched-on profiles' `only`/`except`, a trusted
// `finisher.customise.json`'s `disable` (and the profile it names), and the person's own
// `plugin.project.set`. Each term only narrows what is offered: commands, content and analyzers,
// never pins, and never a hook (a person's own per-project hook stop is Task 11b's).
import { Schema } from "effect";
import { AUDIT_ID_PATTERN } from "./audit.ts";
import { ChallengeField } from "./auth.ts";
// The terms, in the order they are checked (fin-errors' `PluginNotEnabledBy`).
import { PluginNotEnabledBySchema } from "./generated/errors.ts";
import { PluginIdSchema } from "./plugin-lifecycle.ts";

/** A project's id as an audit row may name it (26 characters). */
const ProjectId = Schema.String.check(Schema.isPattern(AUDIT_ID_PATTERN));

/**
 * `plugin.project.set` (`plugin.admin`, people only): the person's own switch of plugin `id` for
 * `projectId`, kept in `control.db`; `enabled: false` hides its commands, content and analyzers
 * from the project (`PLUGIN_NOT_ENABLED_FOR_PROJECT {by: person}`), `true` lifts the person's own
 * term (the others still apply). Pins and hooks are untouched. Audited `plugin.disable` or
 * `plugin.enable` with the project.
 */
export const PluginProjectSetPayload = Schema.Struct({ projectId: ProjectId, id: PluginIdSchema, enabled: Schema.Boolean, challenge: ChallengeField });
export type PluginProjectSetRequest = typeof PluginProjectSetPayload.Type;

/** One term that keeps a plugin out of a project; `profileId` names the profile whose list did. */
export const PluginProjectNarrowed = Schema.Struct({ by: PluginNotEnabledBySchema, profileId: Schema.optionalKey(Schema.String) });
export type PluginProjectNarrowed = typeof PluginProjectNarrowed.Type;

/** The person's own record for a plugin in a project. */
export const PluginProjectRecord = Schema.Struct({ enabled: Schema.Boolean, setBy: Schema.String, setAt: Schema.Number });

/** A plugin as one project sees it: whether it is offered, and every term that narrowed it, in order. */
export const PluginProjectEntry = Schema.Struct({
  id: Schema.String,
  offered: Schema.Boolean,
  narrowedBy: Schema.Array(PluginProjectNarrowed),
  person: Schema.optionalKey(PluginProjectRecord),
});
export type PluginProjectEntry = typeof PluginProjectEntry.Type;

export const PluginProjectSetSuccess = Schema.Struct({ projectId: Schema.String, pluginProject: PluginProjectEntry });

/** `plugin.project.list` (`plugin.read`): every installed plugin for `projectId`, with why it is or is not offered. */
export const PluginProjectListPayload = Schema.Struct({ projectId: ProjectId });
export const PluginProjectListSuccess = Schema.Struct({ projectId: Schema.String, plugins: Schema.Array(PluginProjectEntry) });
export type PluginProjectList = typeof PluginProjectListSuccess.Type;
