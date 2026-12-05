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

// The one measure of an inline value's size (`inlineValueBytes`): the server's check and the page's
// both call it. It lives in a module that imports nothing, which the page can load; this one cannot
// be the page's (`effect`).
export { inlineValueBytes } from "./inline-value.ts";

/**
 * `customise.set`: `value` is what the key takes; `null` removes the key from the layer.
 *
 * **A personal key** (a row of `KERNEL_KEYS` with `personal`, whose `type` is `inline`) is set at
 * the `user` layer only, and a person's own device sets it without `settings.admin`. Its value is
 * kept as sent, within the row's bounds:
 * - a `document` is a JSON object at the top, nested at most `type.maxDepth` levels (a scalar is
 *   0, `{}` is 1, arrays count), holding finite numbers and no lone surrogate; anything else is
 *   `INVALID_REQUEST {field: value, reason: invalidValue}`. Its size, `inlineValueBytes(value)`,
 *   is at most the row's `type.maxBytes`; over it the answer is `CUSTOMISE_VALUE_TOO_LARGE {key,
 *   max, size}`, with `size` by that same measure;
 * - a `languageTag` is a well-formed BCP 47 tag that begins with a language (`pt-BR`,
 *   `sr-Latn-RS`), at most `type.maxBytes` bytes itself (64); anything else, an over-long tag
 *   included, is `INVALID_REQUEST {field: value, reason: invalidValue}`.
 *
 * The server reads nothing else into the value, so **a client treats what it reads back as
 * untrusted**. The `user` layer is one document a server: every paired device writes these keys
 * and every device reads them, so a value read may be another device's, written by another
 * version of the client. A write replaces the whole value (the last one wins, nothing merges), no
 * event announces it, and a server's managed settings may lock the key (`CUSTOMISE_LOCKED`).
 *
 * Setting a personal key to the value the layer already holds (the same JSON text, key order
 * included) writes nothing and is not audited, once the server's settings file passed the checks
 * made without writing (it reads, it is not full, its folder takes a file): failing one of those,
 * the answer is the refusal any other value gets. A file that fails only when written (no room
 * on the disk, a file that cannot be replaced) refuses every value but the stored one, so there a
 * refusal does say a value is not the stored one. Every other write rewrites the server's settings
 * file and is audited, and nothing limits its rate, so a client saves when an edit settles, not
 * while it is under way. When that file stands in the way of a write, a caller without
 * `settings.admin` gets the refusal's code (`SETTINGS_INVALID`, `SETTINGS_WRITE_FAILED`,
 * `INVALID_REQUEST {reason: fileFull}`, `INTERNAL`) and never the file's path or what it holds:
 * the server's log has those. Such a caller is told whole only the refusals made from the request
 * itself (`INVALID_REQUEST {reason: invalidValue | notForLayer | busy}`,
 * `CUSTOMISE_VALUE_TOO_LARGE`, `CUSTOMISE_LOCKED`); any other failure is `INTERNAL` in fixed words.
 *
 * `ui.arrangements` (a document): check it against the client's own schema before use, and bound
 * how many arrangements, tabs and splits are built from it. Never merge it with `Object.assign`
 * or a recursive merge: it may hold own `__proto__`, `constructor` and `prototype` keys. Never use
 * one of its strings as HTML, a URL, a path or a surface id without checking it against what is
 * installed. A client that hosts plugin panels never sends `customise.set` on a panel's behalf:
 * the server cannot tell such a call from the client's own.
 *
 * `ui.locale` (a language tag): a stored tag is well formed, not known and not canonical. It need
 * not name a language the client ships, nor one `Intl` takes (`zh-cmn-Hans-CN` is well formed and
 * `Intl.Locale` refuses it), and it is stored in the case it was sent in (`EN-us`). Resolve it
 * against the shipped languages without regard to case, and fall back when none matches. Never
 * build a file name, a URL or a header from it (`con`, `nul`, `aux` and `prn` are well-formed
 * tags), and look a catalogue up in a `Map` or with `Object.hasOwn` (so are `toString` and
 * `valueOf`).
 */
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
