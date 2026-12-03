// Saved prompts (sub-project 7B Task 10, Decision 15; spec §6.4): `/make-shorts 5` and similar
// are data a person starts, never an agent. A prompt names a role and a mode, a template whose
// `{{name}}` slots are typed parameters (no expressions, no code), and optionally a budget.
// They come from the bundle, the owner's `agents.savedPrompts` and a trusted project's
// `prompts/*.json`; expansion and validation are the server's (`agent/saved-prompts.ts`).
import { Schema, SchemaTransformation } from "effect";
import { Harness } from "./agent-events.ts";
import { SavedPromptParamSchema, SavedPromptSchema } from "./generated/schemas.ts";
import { AgentSessionStartSuccess, BuiltinPreset } from "./agent.ts";
import { ProjectRulesStatus, RulesHash } from "./rules.ts";

const Id = Schema.String;
const Whole = Schema.Number.check(Schema.isInt());

/**
 * The longest string parameter a run may give, in characters: `fin_plugin_api::definitions`'
 * `PROMPT_STRING_MAX`, which bounds a default at load (finisherd's run-time check uses this).
 */
export const PROMPT_STRING_MAX = 2_000;

/**
 * A typed parameter: `int` (optionally `min`/`max`), `string`, or `enum` (one of `values`).
 * Generated from `fin_plugin_api::definitions::SavedPromptParam` (8J Task 7).
 */
export const SavedPromptParam = SavedPromptParamSchema;
export type SavedPromptParam = typeof SavedPromptParam.Type;

/**
 * A saved prompt as its file writes it, generated from `fin_plugin_api::definitions::SavedPrompt`
 * (8J Task 7): the crate parses and checks a file (finisherd through fin-node's
 * `parseSavedPrompt`); this schema types the lists.
 */
export const SavedPrompt = SavedPromptSchema;
export type SavedPrompt = typeof SavedPrompt.Type;

/**
 * Where a prompt comes from; a clash of short names resolves settings over project over bundle
 * (the bundle being the host's files and the bundled packs' prompts), and a registry or developer
 * pack's prompt (`pack`) never takes a short name at all (8J Task 10, plugins-first-class §4.4).
 */
export const SavedPromptSource = Schema.Literals(["bundle", "settings", "project", "pack"]);
export type SavedPromptSource = typeof SavedPromptSource.Type;

/** Where a pack comes from (a `pack` prompt's `packSource`): only a `bundled` pack's prompts can be named short. */
export const PackSourceWord = Schema.Literals(["bundled", "registry", "dev"]);
export type PackSourceWord = typeof PackSourceWord.Type;

/**
 * A parameter as a list shows it (#571: one type per key): its default is `defaultInt` or
 * `defaultText` by its type, never one key of two types; the prompt file keeps `default`.
 */
const ListedParamWire = Schema.Struct({
  ...Schema.Struct(SavedPromptParam.fields).mapFields(({ default: _d, ...rest }) => rest).fields,
  defaultInt: Schema.optionalKey(Whole),
  defaultText: Schema.optionalKey(Schema.String),
});
type ListedParamWire = typeof ListedParamWire.Type;
const ListedParam = ListedParamWire.pipe(
  Schema.decodeTo(
    SavedPromptParam,
    SchemaTransformation.transform({
      decode: ({ defaultInt, defaultText, ...rest }: ListedParamWire): SavedPromptParam => ({ ...rest, ...(defaultInt !== undefined ? { default: defaultInt } : defaultText !== undefined ? { default: defaultText } : {}) }),
      encode: ({ default: d, ...rest }: SavedPromptParam): ListedParamWire => ({ ...rest, ...(d === undefined ? {} : typeof d === "number" ? { defaultInt: d } : { defaultText: d }) }),
    }),
  ),
);

/**
 * A prompt as a list shows it: its parameters are `parameters` on the wire (#571: `params` is a
 * value map). `id` is what a run and a record name it by: `@publisher/name:<local>` for a pack's
 * prompt and for the host's bundle (which takes the id it will have in its pack, 8J Decision 7),
 * the bare `name` for the owner's and a project's own. `packSource` is set for a `pack` prompt.
 */
export const ListedSavedPrompt = Schema.Struct({ ...SavedPrompt.fields, params: Schema.Array(ListedParam), id: Schema.String, source: SavedPromptSource, packSource: Schema.optionalKey(PackSourceWord) }).pipe(Schema.encodeKeys({ params: "parameters" }));
export type ListedSavedPrompt = typeof ListedSavedPrompt.Type;

/** `agent.savedPrompt.list`: the prompts a project can run (its own only once trusted). */
export const AgentSavedPromptListPayload = Schema.Struct({ projectId: Schema.optionalKey(Schema.String) });
export const AgentSavedPromptListSuccess = Schema.Struct({
  prompts: Schema.Array(ListedSavedPrompt),
  /** A project's prompts that do not apply (untrusted, or changed since trusted), for a person to read before trusting them. */
  ignored: Schema.optionalKey(Schema.Array(ListedSavedPrompt)),
  /** Prompts that did not load (settings or project files), with why: never silently dropped. */
  invalid: Schema.optionalKey(Schema.Array(Schema.Struct({ source: Schema.String, name: Schema.optionalKey(Schema.String), reason: Schema.String }))),
  /** A trusted project's prompts an owner's of the same name hides (never silently dropped). */
  shadowed: Schema.optionalKey(Schema.Array(Schema.Struct({ name: Schema.String, source: SavedPromptSource, by: SavedPromptSource }))),
  /** The project's `prompts/*.json` as a whole: none, trusted, untrusted, or changed since trusted. */
  projectPrompts: Schema.optionalKey(ProjectRulesStatus),
  /** Their combined hash now (what `agent.project.trust` binds as `expectedPromptsHash`). */
  promptsHash: Schema.optionalKey(RulesHash),
});

/**
 * `agent.savedPrompt.run`: expands the prompt with `params` (an int may come as digits) and
 * starts a session of its role and mode with the expansion as its first prompt. The starter's
 * own choices of harness, preset, model and title apply as for `agent.session.start`.
 */
export const AgentSavedPromptRunPayload = Schema.Struct({
  projectId: Id,
  /** A short name, or a pack prompt's qualified id (`@publisher/name:<local>`). */
  name: Schema.String,
  params: Schema.optionalKey(Schema.Record(Schema.String, Schema.Union([Whole, Schema.String]))),
  harness: Schema.optionalKey(Harness),
  provider: Schema.optionalKey(BuiltinPreset),
  model: Schema.optionalKey(Schema.String),
  title: Schema.optionalKey(Schema.String.check(Schema.isMaxLength(200))),
});
export const AgentSavedPromptRunSuccess = AgentSessionStartSuccess;
