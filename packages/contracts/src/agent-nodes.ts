// A `toolCall` node's provider-neutral payload and the open kind lists of the agent's results
// (arch D51 and D39; agent spec §3.2, "Design (2026-11-23, #322)").
//
// - **The payload** names what a call runs in Finisher's own words: its kind (the journal's
//   `AGENT_TOOLS` vocabulary) and the `fin` commands it runs, by registry id (D54), as written and
//   as `fin` parses them. The provider's form is kept beside it in `raw`. The server writes v2
//   only and upcasts a stored v1 `{tool, input}` when it reads one; results carry v2 only.
// - **Open lists:** a result's kind list takes any string (`open`), so a client one version
//   behind reads a value a newer server sends; a request's list stays closed.
import { Schema, SchemaTransformation } from "effect";

/** A known value of a list, or a newer one this build does not know (D39). */
export type Open<K extends string> = K | (string & {});

/** A result's schema of the list `known`: any string, typed `Known | (string & {})`. */
export const open = <const L extends ReadonlyArray<string>>(_known: Schema.Literals<L>): Schema.Codec<Open<L[number]>> =>
  Schema.String as unknown as Schema.Codec<Open<L[number]>>;

/**
 * An object of its producer's own members (a job's params, an error's details, a card's subject):
 * `type: object` on the wire (#571: a key has one JSON type across outputs), `unknown` to code,
 * which narrows it where it reads it.
 */
export const anyObject: Schema.Codec<unknown, { readonly [k: string]: unknown }> = Schema.Record(Schema.String, Schema.Unknown).pipe(Schema.decodeTo(Schema.Unknown, SchemaTransformation.passthrough({ strict: false })));

/**
 * A union's last member in results (D39): an object whose `type` is none of `known`, kept whole.
 * A known `type` is still checked by its own member.
 */
export const otherTyped = (known: ReadonlyArray<string>) => {
  const set = new Set(known);
  return Schema.StructWithRest(
    Schema.Struct({ type: Schema.String.check(Schema.makeFilter((t: string) => !set.has(t), { expected: `a type other than ${known.join(", ")}` })) }),
    [Schema.Record(Schema.String, Schema.Unknown)],
  );
};

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));

/** What a tool call does, in the journal's words (`AGENT_TOOLS`, agent spec §12.2). */
export const KnownToolKind = Schema.Literals(["fin", "shell", "read", "write", "edit", "search", "webFetch", "webSearch", "mcp", "workspace", "other"]);
export type KnownToolKind = typeof KnownToolKind.Type;
export const ToolKind = open(KnownToolKind);
export type ToolKind = typeof ToolKind.Type;

/** The encoded neutral part (everything but `raw`) is at most this many bytes of JSON: half of `INLINE_MAX`. */
export const NEUTRAL_MAX = 2048;
/** `raw.tool` is cut to this many characters. */
export const TOOL_NAME_MAX = 128;
/** A command's `argv` keeps at most this many words and bytes (the rest is counted in `argvMore`). */
export const ARGV_WORDS_MAX = 32;
export const ARGV_BYTES_MAX = 512;

/** `fin`'s parse of a command (what its `fin-args-hash` hashes): the positionals and each long flag's values. */
export const ToolCommandArgs = Schema.Struct({
  args: Schema.Array(Schema.String),
  flags: Schema.Record(Schema.String, Schema.Array(Schema.String)),
});

/** One `fin` command a call runs. */
export const ToolCommand = Schema.Struct({
  /** The registry id (D54): the command an alias names, kept as stored. */
  id: Schema.String,
  /** The name as written (it may be an alias). */
  name: Schema.String,
  /** The words after `fin`, as written, capped. */
  argv: Schema.Array(Schema.String),
  /** `fin`'s parse, when it could be read and fits. */
  args: Schema.optionalKey(ToolCommandArgs),
  /** Words left out past the cap. */
  argvMore: Schema.optionalKey(Count),
  /** Read upcast only: the name is no command this build knows. */
  unknown: Schema.optionalKey(Schema.Literal(true)),
});
export type ToolCommand = typeof ToolCommand.Type;

/** A `toolCall` node's payload (v2). */
export const ToolCallPayload = Schema.Struct({
  v: Schema.Literal(2),
  kind: ToolKind,
  /** The Finisher commands the call runs, in order; none for a call that runs none. */
  commands: Schema.Array(ToolCommand),
  /** A shell line that may run `fin` in a way not read statically. */
  opaque: Schema.optionalKey(Schema.Literal(true)),
  /** Commands left out past the cap. */
  more: Schema.optionalKey(Count),
  /** The provider's announced form. `input` is absent where it is kept in the node's blob. */
  raw: Schema.Struct({ tool: Schema.String, input: Schema.optionalKey(Schema.Unknown) }),
});
export type ToolCallPayload = typeof ToolCallPayload.Type;
