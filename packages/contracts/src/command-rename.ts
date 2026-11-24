// Old command names in listed rules and hooks (arch D54, #325).
import { Schema } from "effect";

/**
 * What a listed pattern names among renamed commands' old names (arch D54): `renamed` when it is
 * exactly an alias (its command's name now, and whether the alias still runs), `oldNamesOnly`
 * when it matches old names and no current one. A rule or hook is never refused for it.
 */
export const CommandRenameFields = {
  renamed: Schema.optionalKey(Schema.Struct({ to: Schema.String, state: Schema.Literals(["live", "retired"]) })),
  oldNamesOnly: Schema.optionalKey(Schema.Literal(true)),
};
