// The customisation RPCs' payloads (8I Task 10; plugins-first-class §4.3, §4.8): `customise.get`
// answers resolved values with their provenance, `customise.names` the definitions of one alias
// kind and how each short name resolves, `customise.set` writes one key of one layer. Results
// carry values as JSON text (`valueJson`), as the trust screen's plugin settings are (`rules.ts`
// `projectCustomise`), so a result never holds an untyped value (the output conventions).
import { Schema } from "effect";
import { ChallengeField } from "./auth.ts";
import { ALIAS_KINDS } from "./generated/customise-keys.ts";
// Every customisation layer (the value order and the `managed` ceiling; owner answer 3), from fin-errors.
import { CustomiseLayerSchema } from "./generated/errors.ts";


/**
 * The layers `customise.set` names: the person's (`server`, `user`), this machine's for a project
 * (`local`) and the project file (`project`). `folder` decodes so the handler can answer it
 * `INVALID_REQUEST {field: layer, reason: reserved}` (owner answer 3: in the order, never read).
 */
export const CUSTOMISE_SET_LAYERS = ["server", "user", "local", "project", "folder"] as const;
export const CustomiseSetLayer = Schema.Literals(CUSTOMISE_SET_LAYERS);
export type CustomiseSetLayer = typeof CustomiseSetLayer.Type;

/** The alias kinds `customise.names` lists (fin-plugin-api's table). */
export const CustomiseNameKind = Schema.Literals(ALIAS_KINDS.map((k) => k.kind) as [(typeof ALIAS_KINDS)[number]["kind"], ...(typeof ALIAS_KINDS)[number]["kind"][]]);

/** A key: a kernel key (`defaults.captions.style`), a capability key, a plugin's `@pub/name:<key>`, or an alias `names.<kind>.<short>`. */
const Key = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(256));
/** Most keys one `customise.get` asks for. */
export const CUSTOMISE_GET_KEYS_MAX = 256;
/** A value as JSON text, at most 64 KiB (fc §6.4's bound on what a plugin's settings may hold). */
export const CUSTOMISE_VALUE_JSON_MAX = 65_536;
const ValueJson = Schema.String.check(Schema.isMaxLength(CUSTOMISE_VALUE_JSON_MAX));

export const CustomiseGetPayload = Schema.Struct({
  projectId: Schema.optionalKey(Schema.String),
  keys: Schema.optionalKey(Schema.Array(Key).check(Schema.isMaxLength(CUSTOMISE_GET_KEYS_MAX))),
});

/** A value a stronger layer overrode. */
export const CustomiseOverridden = Schema.Struct({ layer: CustomiseLayerSchema, valueJson: ValueJson });

/**
 * One resolved value. A non-human caller gets `key`, `valueJson` and `layer` only (fc §4.8:
 * no provenance beyond the layer's name).
 */
export const CustomiseValue = Schema.Struct({
  key: Key,
  valueJson: ValueJson,
  layer: CustomiseLayerSchema,
  profileId: Schema.optionalKey(Schema.String),
  plugin: Schema.optionalKey(Schema.String),
  locked: Schema.optionalKey(Schema.Literal(true)),
  overrides: Schema.optionalKey(Schema.Array(CustomiseOverridden)),
});

/** An entry of a layer that did not apply, and why (`customise/types.ts` `IgnoredReason`); people only. */
export const CustomiseIgnored = Schema.Struct({
  layer: CustomiseLayerSchema,
  key: Schema.optionalKey(Schema.String),
  profileId: Schema.optionalKey(Schema.String),
  reason: Schema.String,
});

/** A layer or pack that did not read (`unreadable`, `packInvalid`); people only. */
export const CustomiseProblem = Schema.Struct({
  layer: CustomiseLayerSchema,
  reason: Schema.String,
  code: Schema.optionalKey(Schema.String),
  message: Schema.String,
});

export const CustomiseGetSuccess = Schema.Struct({
  values: Schema.Array(CustomiseValue),
  ignored: Schema.optionalKey(Schema.Array(CustomiseIgnored)),
  problems: Schema.optionalKey(Schema.Array(CustomiseProblem)),
});

export const CustomiseNamesPayload = Schema.Struct({
  projectId: Schema.optionalKey(Schema.String),
  kind: CustomiseNameKind,
});

/** A definition in reach: its qualified id (a kernel or saved prompt keeps its bare name), title key, and (people only) its layer. */
export const CustomiseDefinition = Schema.Struct({
  id: Schema.String,
  title: Schema.optionalKey(Schema.String),
  layer: Schema.optionalKey(CustomiseLayerSchema),
});

/**
 * How a short name resolves (people only): the qualified `id`, the §4.4 step (`nameStep`: 0 a qualified id,
 * 1–5) and where, or `candidates` when nothing defines it (`NAME_UNQUALIFIED`).
 */
export const CustomiseShortName = Schema.Struct({
  name: Schema.String,
  id: Schema.optionalKey(Schema.String),
  nameStep: Schema.optionalKey(Schema.Int.check(Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(5))),
  layer: Schema.optionalKey(CustomiseLayerSchema),
  profileId: Schema.optionalKey(Schema.String),
  candidates: Schema.optionalKey(Schema.Array(Schema.String)),
});

export const CustomiseNamesSuccess = Schema.Struct({
  kind: CustomiseNameKind,
  definitions: Schema.Array(CustomiseDefinition),
  shorts: Schema.optionalKey(Schema.Array(CustomiseShortName)),
});

/** `customise.set`: `value` is what the key takes; `null` removes the key from the layer. */
export const CustomiseSetPayload = Schema.Struct({
  layer: CustomiseSetLayer,
  projectId: Schema.optionalKey(Schema.String),
  key: Key,
  value: Schema.Unknown,
  challenge: ChallengeField,
});

export const CustomiseSetSuccess = Schema.Struct({
  layer: CustomiseSetLayer,
  key: Key,
  projectId: Schema.optionalKey(Schema.String),
  /** The key is no longer set at the layer. */
  removed: Schema.optionalKey(Schema.Literal(true)),
  /** The project file's hash after the write (`project` only). */
  customiseHash: Schema.optionalKey(Schema.String),
  /** The project's trust moved to `customiseHash` (it was trusted with the old file). */
  trustMoved: Schema.optionalKey(Schema.Boolean),
});
