// What installed content packs contribute, over RPC (sub-project 8A Task 12a; spec §4.2). Font
// catalogs join the server's catalog by themselves (`fonts.catalog` lists them); a caption
// style is read here and copied into a project by `fin style add --from @pub/pack:<name>`
// (Task 12c) through the existing `style.add` op; a format template (6E Task 2b, host API 1.3)
// is read here and taken by `fin render --template @pub/pack:<name>`.
import type { CaptionStyle, FormatTemplate } from "@finisher/core-types";
import { Schema } from "effect";
import { PluginIdSchema } from "./plugin-lifecycle.ts";

/** A caption style's name in its pack (`[a-z0-9][a-z0-9-]{0,63}`, 8A Decision 4's manifest rule). */
export const PackStyleNameSchema = Schema.String.check(Schema.isPattern(/^[a-z0-9][a-z0-9-]{0,63}$/));
/** A format template's name: the template file's own `name`, the same rule. */
export const PackTemplateNameSchema = PackStyleNameSchema;

/**
 * `plugin.content.get` (`plugin.read`): the contribution `name` of `kind` from the content
 * pack `id`, which must be installed, enabled and not revoked. Answers, by what is wrong:
 * `PLUGIN_NOT_INSTALLED` (no such plugin), `NOT_FOUND` (a code plugin, or a pack with no style
 * of that name; `details.available` lists the pack's), `PLUGIN_REVOKED` (an advisory revoked
 * it), `PLUGIN_BUNDLED_MISMATCH` (a bundled pack that does not match the app) and
 * `PLUGIN_DISABLED` (the owner switched it off), and `PLUGIN_MANIFEST_INVALID {reason:
 * contentInvalid}` when its files no longer validate. Caption styles and format templates are
 * read this way; font catalogs are merged into `fonts.catalog`. `NOT_FOUND`'s `details.kind`
 * is the kind asked for. With `projectId` (8I Task 11a), a pack the project does not offer
 * (fc §4.6) answers `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, projectId, by}`.
 */
export const PluginContentGetPayload = Schema.Struct({
  id: PluginIdSchema,
  kind: Schema.Literals(["captionStyle", "formatTemplate"]),
  name: PackStyleNameSchema,
  /** For this project (8I Task 11a): a pack not offered there answers `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`. */
  projectId: Schema.optionalKey(Schema.String),
});
export type PluginContentGetRequest = typeof PluginContentGetPayload.Type;

/**
 * The style as the pack ships it, checked as `style.add` checks its values: a `CaptionStyle`
 * without its `id` (the project gives its copy one). `title` is the pack's `en` message for the
 * style, else its key. The server validated `style` with the host's own parser
 * (`parse_style_file`), so the schema checks the envelope and the type below narrows `style` to
 * the generated `CaptionStyle`. On the wire `style` is `captionStyle` (#571: `style` names a
 * style by id).
 */
export const PluginContentStyleSuccess = Schema.Struct({
  id: Schema.String,
  version: Schema.String,
  kind: Schema.Literal("captionStyle"),
  name: PackStyleNameSchema,
  title: Schema.optional(Schema.String),
  style: Schema.Record(Schema.String, Schema.Unknown),
}).pipe(Schema.encodeKeys({ style: "captionStyle" }));
export type PluginContentStyle = Omit<typeof PluginContentStyleSuccess.Type, "style"> & { readonly style: Omit<CaptionStyle, "id"> };

/** `@<publisher>/<pack>:<name>`; the server parses references with fin-node's `Registry.parseContentRef`. */
export const PackContentRefSchema = Schema.String.check(Schema.isPattern(/^@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}:[a-z0-9][a-z0-9-]{0,63}$/));

/**
 * A pack's format template (6E Task 2b): exactly a first-party template file, parsed by the
 * host's own `template::parse` (so the schema checks the envelope and the type narrows
 * `template` to the generated `FormatTemplate`). `ref` is how it is named everywhere else
 * (`@pub/pack:name`); its bare `name` never names it, so a pack cannot shadow a first-party
 * template. On the wire `template` is `formatTemplate` (#571: `template` names one by id).
 */
export const PluginContentTemplateSuccess = Schema.Struct({
  id: Schema.String,
  version: Schema.String,
  kind: Schema.Literal("formatTemplate"),
  name: PackTemplateNameSchema,
  ref: PackContentRefSchema,
  template: Schema.Record(Schema.String, Schema.Unknown),
}).pipe(Schema.encodeKeys({ template: "formatTemplate" }));
// A mapped copy of the generated interface: an interface has no index signature, so it would not
// be assignable to the schema's `Record<string, unknown>` (`Omit<CaptionStyle, "id">` is mapped too).
export type PluginContentTemplate = Omit<typeof PluginContentTemplateSuccess.Type, "template"> & { readonly template: { readonly [K in keyof FormatTemplate]: FormatTemplate[K] } };

export const PluginContentGetSuccess = Schema.Union([PluginContentStyleSuccess, PluginContentTemplateSuccess]);
export type PluginContentResult = PluginContentStyle | PluginContentTemplate;
