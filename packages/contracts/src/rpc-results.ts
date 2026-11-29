// The RPC answers relayed as Rust or the server writes them, typed (#740 review B2; agent spec
// §11.2 rule 5): each by its generated type (`generated/schemas.ts`) or the server's own shape,
// passed through as sent (`kept`: its keys in the writer's order, typing changes no byte),
// checked against its type under `FIN_STRICT_ERRORS=1` only. The media ones are
// `media-results.ts`'.
import { Schema } from "effect";
import * as G from "./generated/schemas.ts";
import { EmptyObject, kept } from "./kept.ts";

const opt = Schema.optionalKey;
const list = (s: Schema.Top) => Schema.Array(s);

/** An answer with no members: `auth.revokeSelf`, `library.remove`. */
export const EmptySuccess = EmptyObject;

/** `diagnostics.status` and `.consent`: the generated `DiagnosticsReport` and `ConsentState`. */
export const DiagnosticsStatusSuccess = kept(G.DiagnosticsReportSchema);
export const DiagnosticsConsentSuccess = kept(G.ConsentStateSchema);
/** `diagnostics.export` (`ExportPage`): untyped, pinned (its lines' `ctx.project` is an id, an object elsewhere; #740 review B2). */
export const DiagnosticsExportSuccess = Schema.Unknown;
/** `diagnostics.purge`: the two stores' totals and each store's `PurgeReport`. */
export const DiagnosticsPurgeSuccess = kept(
  Schema.Struct({ ...G.PurgeReportSchema.fields, stores: Schema.Struct({ agentTraces: G.PurgeReportSchema, journal: G.PurgeReportSchema }) }),
);

/** `eval.frame` and `eval.audio`: fin-core's `FramePlan` and `AudioPlan` (stored, the renderer's and the mixer's model). */
export const FramePlanSchema = G.FramePlanSchema;
export const AudioPlanSchema = G.AudioPlanSchema;

/** `fonts.catalog` (fin-fonts' `FontCatalog`): untyped, pinned (`fallback` and `licence` clash with `fonts ls`'; #740 review B2). */
export const FontCatalogSchema = Schema.Unknown;
/** `fonts.status` and `fonts.fetch`: fin-fonts' `FontsStatus`; `damaged` is `null` while the cache is whole. */
export const FontStatusSchema = kept(Schema.Struct({ ...G.FontsStatusSchema.fields, damaged: Schema.NullOr(G.CoreErrorSchema) }));
/** `fonts.plan`: fin-fonts' `FontsPlan` (the ops, stored, and the notes). */
export const FontsPlanSchema = kept(G.FontsPlanSchema);

/** `jobs.workers` (`WorkersView`): untyped, pinned (`group`, `stuck`, `warm` clash with other outputs' keys; #740 review B2). */
export const JobsWorkersSuccess = Schema.Unknown;

/** `plugin.commands`: the generated `PluginCommandList`. */
export const PluginCommandsSuccess = kept(G.PluginCommandListSchema);
/** `plugin.command.run` (`PluginCommandRunResult`): untyped, pinned (`data` is the plugin's own value, a string elsewhere; #740 review B2). */
export const PluginCommandRunSuccess = Schema.Unknown;
/** `plugin.plan` (`InstallPlan`): untyped, pinned (`plugin`, `source`, `diff`'s `from`/`to`/`removed`, `licence` clash with other outputs' keys, its warnings are no warning shape; #740 review B2). */
export const PluginPlanSuccess = Schema.Unknown;
/**
 * `models.watch`'s element, tagged by `event` (#848): `"state"`, fin-plugin-api's `ModelEvent`
 * without `verified` (the server's own), or `"choice"`, a `ModelChoiceEvent` (8C Task 29: a
 * choice made or taken back, from any client). The tag is the wire's; the Rust types have none.
 */
const { verified: _verified, ...modelEvent } = G.ModelEventSchema.fields;
export const ModelEventWire = kept(
  Schema.Union([
    Schema.Struct({ event: Schema.Literal("state"), ...modelEvent }),
    Schema.Struct({ event: Schema.Literal("choice"), ...G.ModelChoiceEventSchema.fields }),
  ]),
);
